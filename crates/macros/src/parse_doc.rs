//! Error-recovering parser and code generator for `doc!` and nested document
//! blocks (`section`, `ul`, `ol`, `table`, `code_block`, `fields`, `notice`,
//! `rule`, `verbatim`, `h`, `p`).

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::quote;
use unindent::unindent;

use crate::cursor::{
    CodeBlockBody, Cursor, Diagnostics, classify_code_block_body, probe_glob, probe_struct_variant,
    probe_symbol,
};
use crate::parse_doc_structured::{parse_fields, parse_table};
use crate::parse_inline::{InlineStop, parse_control, parse_inline_block, parse_inline_stmts};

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

/// Try to consume a shared `@if`/`@for` directive or `(expr)` document splice,
/// returning `true` when consumed.
pub(crate) fn try_parse_doc_prefix(
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) -> bool {
    if cursor.peek_punct('@') {
        parse_control(cursor, diag, stmts, |inner, inner_diag| {
            parse_doc_blocks(inner, doc_ident, inner_diag)
        });
        return true;
    }
    if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
        let expr = group.stream();
        stmts.extend(quote! {
            #doc_ident = #doc_ident.extend(#expr);
        });
        return true;
    }
    false
}

/// Parse zero or more document blocks and emit statements updating `doc_ident`.
pub(crate) fn parse_doc_blocks(
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    while !cursor.is_empty() {
        if try_parse_doc_prefix(cursor, doc_ident, diag, &mut stmts) {
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            if !parse_known_block(&ident, cursor, doc_ident, diag, &mut stmts) {
                stmts.extend(probe_glob(
                    &quote!(::ctl_core::__dsl::completions::DocBlocks),
                    &ident,
                ));
            }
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
    let doc_blocks = quote!(::ctl_core::__dsl::completions::DocBlocks);

    if name == "rule" {
        stmts.extend(probe_symbol(&quote!(#doc_blocks::#ident)));
        if cursor.eat_punct(';').is_some() {
            stmts.extend(quote!(#doc_ident = #doc_ident.rule(::core::option::Option::None);));
        } else if let Some(inline) = eat_inline_braces(cursor, span, "rule", diag) {
            stmts.extend(
                quote!(#doc_ident = #doc_ident.rule(::core::option::Option::Some(#inline));),
            );
        }
        return true;
    }

    match name.as_str() {
        "h" | "p" | "section" | "ul" | "ol" | "table" | "code_block" | "verbatim" | "fields"
        | "notice" => stmts.extend(probe_struct_variant(&doc_blocks, ident)),
        _ => return false,
    }

    match name.as_str() {
        "h" => {
            if let Some(inline) = eat_inline_braces(cursor, span, "h", diag) {
                stmts.extend(quote!(#doc_ident = #doc_ident.heading(#inline);));
            }
        }
        "p" => {
            if let Some(inline) = eat_inline_braces(cursor, span, "p", diag) {
                stmts.extend(quote!(#doc_ident = #doc_ident.paragraph(#inline);));
            }
        }
        "section" => parse_section(span, cursor, doc_ident, diag, stmts),
        "ul" => parse_list(span, cursor, doc_ident, ListStyle::Bullets, diag, stmts),
        "ol" => parse_list(span, cursor, doc_ident, ListStyle::Numbered, diag, stmts),
        "table" => parse_table(span, cursor, doc_ident, diag, stmts),
        "code_block" => parse_code_block(span, cursor, doc_ident, diag, stmts),
        "verbatim" => {
            if let Some(group) = cursor.eat_group(Delimiter::Brace) {
                let expr = group.stream();
                match classify_code_block_body(&expr) {
                    CodeBlockBody::Empty => {
                        diag.error(
                            group.span(),
                            r##"empty `verbatim`: expected a single string literal (`r#"..."#`) or string expression"##,
                        );
                    }
                    CodeBlockBody::MultipleLiterals { second_span } => {
                        diag.error(
                            second_span,
                            r##"`verbatim` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`)"##,
                        );
                    }
                    CodeBlockBody::SingleLiteral(_) | CodeBlockBody::Expr => {
                        stmts.extend(quote! {
                            #doc_ident = #doc_ident.verbatim(#expr);
                        });
                    }
                }
            } else {
                diag.error(span, "expected `verbatim { expr }`");
            }
        }
        "fields" => parse_fields(span, cursor, doc_ident, diag, stmts),
        "notice" => parse_notice(span, cursor, doc_ident, diag, stmts),
        _ => return false,
    }
    true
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
    Some(parse_inline_block(group.stream(), "__ctl_text", diag))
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
        parse_inline_block(title_braces.stream(), "__ctl_sec_title", diag)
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
    let body = classify_code_block_body(&src_expr);
    let code_expr = match body {
        CodeBlockBody::Empty => {
            diag.error(
                body_group.span(),
                r##"empty `code_block`: expected a single multiline string literal (`r#"..."#`) or string expression"##,
            );
            return;
        }
        CodeBlockBody::MultipleLiterals { second_span } => {
            diag.error(
                second_span,
                r##"`code_block` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`), which `code_block` auto-dedents at compile time"##,
            );
            return;
        }
        CodeBlockBody::SingleLiteral(lit) => match (lang, mode) {
            (Some(lang_expr), CodeDedent::Dedent) => {
                let dedented = unindent(&lit.decoded);
                quote!(::ctl_core::document::CodeBlock::new(#lang_expr, #dedented))
            }
            (Some(lang_expr), CodeDedent::Verbatim) => {
                quote!(::ctl_core::document::CodeBlock::new(#lang_expr, #src_expr))
            }
            (None, CodeDedent::Dedent) => {
                let dedented = unindent(&lit.decoded);
                quote!(::ctl_core::document::CodeBlock::plain(#dedented))
            }
            (None, CodeDedent::Verbatim) => {
                quote!(::ctl_core::document::CodeBlock::plain(#src_expr))
            }
        },
        CodeBlockBody::Expr => match (lang, mode) {
            (Some(lang_expr), CodeDedent::Dedent) => {
                quote!(::ctl_core::document::CodeBlock::dedent(#lang_expr, #src_expr))
            }
            (Some(lang_expr), CodeDedent::Verbatim) => {
                quote!(::ctl_core::document::CodeBlock::new(#lang_expr, #src_expr))
            }
            (None, CodeDedent::Dedent) => {
                quote!(::ctl_core::document::CodeBlock::dedent_plain(#src_expr))
            }
            (None, CodeDedent::Verbatim) => {
                quote!(::ctl_core::document::CodeBlock::plain(#src_expr))
            }
        },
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
