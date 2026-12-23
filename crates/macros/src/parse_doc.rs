//! Error-recovering parser and code generator for `doc!` and nested document
//! blocks (`section`, `ul`, `ol`, `table`, `code_block`, `fields`, `notice`,
//! `rule`, `verbatim`, `h`, `p`).

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::quote;

use crate::cursor::{Cursor, Diagnostics, as_single_string_lit};
use crate::dedent::dedent_source;
use crate::parse_doc_structured::{parse_fields, parse_table};
use crate::parse_inline::{InlineStop, parse_control, parse_inline_stmts};

/// Expand `doc! { ... }` into a `ctl_core::document::Document` expression.
pub(crate) fn expand_doc(input: TokenStream) -> TokenStream {
    let mut cursor = Cursor::new(input);
    let mut diag = Diagnostics::default();
    let doc_ident = Ident::new("__ctl_doc", Span::mixed_site());
    let body = parse_doc_blocks(&mut cursor, &doc_ident, &mut diag);
    let errors = diag.to_tokens();
    quote! {{
        #errors
        let mut #doc_ident = ::ctl_core::document::Document::new();
        #body
        #doc_ident
    }}
}

/// Parse zero or more document blocks and emit statements updating `doc_ident`.
pub(crate) fn parse_doc_blocks(
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    while !cursor.is_empty() {
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut stmts, |inner, inner_diag| {
                parse_doc_blocks(inner, doc_ident, inner_diag)
            });
            continue;
        }
        if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
            let expr = group.stream();
            stmts.extend(quote! {
                #doc_ident = #doc_ident.extend(#expr);
            });
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            parse_doc_block_ident(&ident, cursor, doc_ident, diag, &mut stmts);
            continue;
        }
        if let Some(tt) = cursor.next() {
            diag.error(tt.span(), format!("unexpected token `{tt}` in document"));
        }
    }
    stmts
}

/// Parse one block starting with `ident`; returns `true` when `ident` was a
/// recognized `Document` block keyword.
pub(crate) fn parse_known_block(
    ident: &Ident,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) -> bool {
    let name = ident.to_string();
    let span = ident.span();
    match name.as_str() {
        "h" => {
            emit_struct_block_probe(ident, stmts);
            if let Some(inline) = eat_inline_braces(cursor, span, "h", diag) {
                stmts.extend(quote!(#doc_ident = #doc_ident.heading(#inline);));
            }
            true
        }
        "p" => {
            emit_struct_block_probe(ident, stmts);
            if let Some(inline) = eat_inline_braces(cursor, span, "p", diag) {
                stmts.extend(quote!(#doc_ident = #doc_ident.paragraph(#inline);));
            }
            true
        }
        "section" => {
            emit_struct_block_probe(ident, stmts);
            parse_section(span, cursor, doc_ident, diag, stmts);
            true
        }
        "ul" => {
            emit_struct_block_probe(ident, stmts);
            parse_list(span, cursor, doc_ident, ListStyle::Bullets, diag, stmts);
            true
        }
        "ol" => {
            emit_struct_block_probe(ident, stmts);
            parse_list(span, cursor, doc_ident, ListStyle::Numbered, diag, stmts);
            true
        }
        "table" => {
            emit_struct_block_probe(ident, stmts);
            parse_table(span, cursor, doc_ident, diag, stmts);
            true
        }
        "code_block" => {
            emit_struct_block_probe(ident, stmts);
            parse_code_block(span, cursor, doc_ident, diag, stmts);
            true
        }
        "verbatim" => {
            emit_struct_block_probe(ident, stmts);
            if let Some(group) = cursor.eat_group(Delimiter::Brace) {
                let expr = group.stream();
                stmts.extend(quote! {
                    #doc_ident = #doc_ident.verbatim(#expr);
                });
            } else {
                diag.error(span, "expected `verbatim { expr }`");
            }
            true
        }
        "fields" => {
            emit_struct_block_probe(ident, stmts);
            parse_fields(span, cursor, doc_ident, diag, stmts);
            true
        }
        "notice" => {
            emit_struct_block_probe(ident, stmts);
            parse_notice(span, cursor, doc_ident, diag, stmts);
            true
        }
        "rule" => {
            stmts.extend(quote! {
                let _: fn() = || { let _ = ::ctl_core::__dsl::completions::DocBlocks::#ident; };
            });
            if cursor.eat_punct(';').is_some() {
                stmts.extend(quote!(#doc_ident = #doc_ident.rule(::core::option::Option::None);));
            } else if let Some(inline) = eat_inline_braces(cursor, span, "rule", diag) {
                stmts.extend(
                    quote!(#doc_ident = #doc_ident.rule(::core::option::Option::Some(#inline));),
                );
            }
            true
        }
        _ => false,
    }
}

fn parse_doc_block_ident(
    ident: &Ident,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    if parse_known_block(ident, cursor, doc_ident, diag, stmts) {
        return;
    }
    stmts.extend(quote! {
        let _: fn() = || {
            use ::ctl_core::__dsl::completions::DocBlocks::*;
            let _ = #ident;
        };
    });
}

fn emit_struct_block_probe(ident: &Ident, stmts: &mut TokenStream) {
    stmts.extend(quote! {
        let _: fn(::ctl_core::__dsl::completions::DocBlocks) = |__v| {
            if let ::ctl_core::__dsl::completions::DocBlocks::#ident {} = __v {}
        };
    });
}

fn eat_inline_braces(
    cursor: &mut Cursor,
    kw_span: Span,
    kw: &str,
    diag: &mut Diagnostics,
) -> Option<TokenStream> {
    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(kw_span, format!("expected `{kw} {{ ... }}`"));
        return None;
    };
    let mut inner_cursor = Cursor::new(group.stream());
    let text_ident = Ident::new("__ctl_text", Span::mixed_site());
    let body = parse_inline_stmts(
        &mut inner_cursor,
        &text_ident,
        InlineStop::EndOfStream,
        diag,
    );
    Some(quote! {{
        let mut #text_ident = ::ctl_core::document::Text::new();
        #body
        #text_ident
    }})
}

fn parse_section(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let title = if let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) {
        parens.stream()
    } else if let Some(title_braces) = cursor.eat_group(Delimiter::Brace) {
        let mut inner = Cursor::new(title_braces.stream());
        let text_ident = Ident::new("__ctl_sec_title", Span::mixed_site());
        let body = parse_inline_stmts(&mut inner, &text_ident, InlineStop::EndOfStream, diag);
        quote! {{
            let mut #text_ident = ::ctl_core::document::Text::new();
            #body
            #text_ident
        }}
    } else {
        diag.error(
            span,
            r#"expected `section("Title") { ... }` or `section { ... } { ... }`"#,
        );
        return;
    };
    let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, "expected `{ ... }` body for `section`");
        return;
    };
    let mut body_cursor = Cursor::new(body_group.stream());
    let nested_doc = Ident::new("__ctl_sec_doc", Span::mixed_site());
    let nested_stmts = parse_doc_blocks(&mut body_cursor, &nested_doc, diag);
    stmts.extend(quote! {
        #doc_ident = #doc_ident.section(::ctl_core::document::Section::new(#title, {
            let mut #nested_doc = ::ctl_core::document::Document::new();
            #nested_stmts
            #nested_doc
        }));
    });
}

#[derive(Clone, Copy)]
enum ListStyle {
    Bullets,
    Numbered,
}

fn parse_list(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    style: ListStyle,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, "expected `{ li { ... } }` list body");
        return;
    };
    let list_ident = Ident::new("__ctl_list", Span::mixed_site());
    let ctor = match style {
        ListStyle::Bullets => quote!(::ctl_core::document::List::bullets()),
        ListStyle::Numbered => quote!(::ctl_core::document::List::numbered()),
    };
    let mut entries_cursor = Cursor::new(group.stream());
    let entries_stmts = parse_list_entries(&mut entries_cursor, &list_ident, diag);
    stmts.extend(quote! {
        #doc_ident = #doc_ident.list({
            let mut #list_ident = #ctor;
            #entries_stmts
            #list_ident
        });
    });
}

fn parse_list_entries(
    cursor: &mut Cursor,
    list_ident: &Ident,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    while !cursor.is_empty() {
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut stmts, |inner, inner_diag| {
                parse_list_entries(inner, list_ident, inner_diag)
            });
            continue;
        }
        if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
            let expr = group.stream();
            stmts.extend(quote! {
                #list_ident = #list_ident.entry(#expr);
            });
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            if ident == "li" {
                let Some(group) = cursor.eat_group(Delimiter::Brace) else {
                    diag.error(ident.span(), "expected `li { ... }`");
                    continue;
                };
                let mut li_cursor = Cursor::new(group.stream());
                let text_ident = Ident::new("__ctl_li_text", Span::mixed_site());
                let body_ident = Ident::new("__ctl_li_body", Span::mixed_site());
                let inline_stmts =
                    parse_inline_stmts(&mut li_cursor, &text_ident, InlineStop::BlockKeyword, diag);
                let nested_stmts = parse_doc_blocks(&mut li_cursor, &body_ident, diag);
                stmts.extend(quote! {{
                    let mut #text_ident = ::ctl_core::document::Text::new();
                    #inline_stmts
                    let mut #body_ident = ::ctl_core::document::Document::new();
                    #nested_stmts
                    let mut __ctl_li = ::ctl_core::document::ListEntry::new(#text_ident);
                    if !#body_ident.is_empty() {
                        __ctl_li = __ctl_li.nested(#body_ident);
                    }
                    #list_ident = #list_ident.entry(__ctl_li);
                }});
            } else {
                diag.error(
                    ident.span(),
                    format!("expected `li`, `@if`, or `@for`, found `{ident}`"),
                );
            }
            continue;
        }
        if let Some(tt) = cursor.next() {
            diag.error(tt.span(), format!("unexpected token `{tt}` in list"));
        }
    }
    stmts
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum CodeDedent {
    Dedent,
    Verbatim,
}

fn parse_code_block(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let mut mode = CodeDedent::Dedent;
    let mut lang: Option<TokenStream> = None;

    if let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) {
        let mut p = Cursor::new(parens.stream());
        if p.peek_ident_str().as_deref() == Some("verbatim") {
            let _ = p.eat_ident();
            mode = CodeDedent::Verbatim;
        }
        let rest = p.rest();
        if !rest.is_empty() {
            lang = Some(rest);
        }
    }

    let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(
            span,
            r#"expected `code_block("lang") { ... }` or `code_block { ... }`"#,
        );
        return;
    };
    let src_expr = body_group.stream();
    let code_expr = match (lang, mode) {
        (Some(lang_expr), CodeDedent::Dedent) => {
            if let Some(lit) = as_single_string_lit(&src_expr) {
                let dedented = dedent_source(&lit.decoded);
                quote!(::ctl_core::document::CodeBlock::new(#lang_expr, #dedented))
            } else {
                quote!(::ctl_core::document::CodeBlock::dedent(#lang_expr, #src_expr))
            }
        }
        (Some(lang_expr), CodeDedent::Verbatim) => {
            quote!(::ctl_core::document::CodeBlock::new(#lang_expr, #src_expr))
        }
        (None, CodeDedent::Dedent) => {
            if let Some(lit) = as_single_string_lit(&src_expr) {
                let dedented = dedent_source(&lit.decoded);
                quote!(::ctl_core::document::CodeBlock::plain(#dedented))
            } else {
                quote!(::ctl_core::document::CodeBlock::dedent_plain(#src_expr))
            }
        }
        (None, CodeDedent::Verbatim) => {
            quote!(::ctl_core::document::CodeBlock::plain(#src_expr))
        }
    };
    stmts.extend(quote!(#doc_ident = #doc_ident.code(#code_expr);));
}

fn parse_notice(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) else {
        diag.error(
            span,
            r#"expected `notice(warning) { ... }` or `notice(error, "code") { ... }`"#,
        );
        return;
    };
    let args = Cursor::split_comma_exprs(parens.stream());
    let Some(level_tokens) = args.first() else {
        diag.error(
            parens.span(),
            "expected notice level: `success`, `warning`, or `error`",
        );
        return;
    };
    let mut lc = Cursor::new(level_tokens.clone());
    let level_ident = lc.eat_ident();
    let level_path = match level_ident.as_ref().map(ToString::to_string).as_deref() {
        Some("success") => quote!(::ctl_core::document::NoticeLevel::Success),
        Some("warning") => quote!(::ctl_core::document::NoticeLevel::Warning),
        Some("error") => quote!(::ctl_core::document::NoticeLevel::Error),
        _ => {
            diag.error(
                parens.span(),
                "expected notice level: `success`, `warning`, or `error`",
            );
            return;
        }
    };
    let Some(inline) = eat_inline_braces(cursor, span, "notice", diag) else {
        return;
    };
    let code_chain = args.get(1).map(|code_expr| quote!(.code(#code_expr)));
    stmts.extend(quote! {
        #doc_ident = #doc_ident.notice(
            ::ctl_core::document::Notice::new(#level_path, #inline)#code_chain
        );
    });
}

/// True when `token` is a plain `Ident` matching `expected`.
pub(crate) fn is_ident(token: Option<&TokenTree>, expected: &str) -> bool {
    matches!(token, Some(TokenTree::Ident(ident)) if ident == expected)
}
