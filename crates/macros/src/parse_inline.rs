//! Error-recovering parser and code generator for `text!` and inline rich text.

mod control;

use std::mem;

use proc_macro2::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};
use quote::{quote, quote_spanned};

pub(crate) use self::control::{ControlDirective, parse_control, parse_control_directive};
use crate::cursor::{Cursor, Diagnostics, as_single_string_lit, probe_glob, probe_symbol};

/// Controls whether inline parsing stops upon encountering a block keyword
/// (used inside `li { ... }` to transition cleanly into nested blocks).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InlineStop {
    EndOfStream,
    BlockKeyword,
}

/// Expand `text! { ... }` into a `ctl_core::document::Text` expression.
pub(crate) fn expand_text(input: TokenStream) -> TokenStream {
    let mut diag = Diagnostics::default();
    let block = parse_inline_block_inner(input, "__ctl_text", &mut diag);
    let errors = diag.to_tokens();
    quote! {{
        #errors
        #block
    }}
}

/// Parse an inline token stream into a self-contained `{ let mut ... =
/// Text::new(); ... }` expression.
pub(crate) fn parse_inline_block(
    stream: TokenStream,
    var_name: &str,
    diag: &mut Diagnostics,
) -> TokenStream {
    let body = parse_inline_block_inner(stream, var_name, diag);
    quote!({ #body })
}

fn parse_inline_block_inner(
    stream: TokenStream,
    var_name: &str,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut cursor = Cursor::new(stream);
    let out_ident = Ident::new(var_name, Span::mixed_site());
    let body = parse_inline_stmts(&mut cursor, &out_ident, InlineStop::EndOfStream, diag);
    quote! {
        let mut #out_ident = ::ctl_core::document::Text::new();
        #body
        #out_ident
    }
}

/// Parse inline runs from `cursor` and emit statements updating `out_ident`.
pub(crate) fn parse_inline_stmts(
    cursor: &mut Cursor,
    out_ident: &Ident,
    stop: InlineStop,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    let mut pending_plain = String::new();

    while !cursor.is_empty() {
        if stop == InlineStop::BlockKeyword && is_block_start(cursor) {
            break;
        }
        if let Some(lit) = cursor.eat_string_lit() {
            pending_plain.push_str(&lit.decoded);
            continue;
        }
        flush_plain(&mut pending_plain, out_ident, &mut stmts);

        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut stmts, |inner, inner_diag| {
                parse_inline_stmts(inner, out_ident, InlineStop::EndOfStream, inner_diag)
            });
            continue;
        }
        if cursor.peek_punct('#')
            && matches!(
                cursor.peek_n(1),
                Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis
            )
        {
            let _ = cursor.eat_punct('#');
            if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
                let expr = group.stream();
                stmts.extend(quote! {
                    #out_ident = #out_ident.append_display(&(#expr));
                });
                continue;
            }
        }
        if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
            let expr = group.stream();
            stmts.extend(quote! {
                #out_ident = #out_ident.append(#expr);
            });
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            parse_inline_ident(&ident, cursor, out_ident, diag, &mut stmts);
            continue;
        }
        if let Some(tt) = cursor.next() {
            diag.error(tt.span(), format!("unexpected token `{tt}` in inline text"));
        }
    }

    flush_plain(&mut pending_plain, out_ident, &mut stmts);
    stmts
}

fn flush_plain(pending: &mut String, out_ident: &Ident, stmts: &mut TokenStream) {
    if pending.is_empty() {
        return;
    }
    let text = mem::take(pending);
    stmts.extend(quote! {
        #out_ident = #out_ident.text(#text);
    });
}

fn parse_inline_ident(
    ident: &Ident,
    cursor: &mut Cursor,
    out_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let name = ident.to_string();
    match name.as_str() {
        "br" => {
            let _ = cursor.eat_punct(';');
            stmts.extend(probe_symbol(&quote!(::ctl_core::__dsl::inline::#ident)));
            stmts.extend(quote! {
                #out_ident = #out_ident.hard_break();
            });
        }
        "link" => parse_link(ident, cursor, out_ident, diag, stmts),
        _ => {
            if let Some(role_tokens) = role_variant_tokens(&name) {
                emit_inline_role(ident, &name, &role_tokens, cursor, out_ident, diag, stmts);
            } else {
                stmts.extend(probe_glob(&quote!(::ctl_core::__dsl::inline), ident));
            }
        }
    }
}

enum RoleBody {
    Args(Group),
    Block(Group),
}

fn eat_role_body(cursor: &mut Cursor) -> Option<RoleBody> {
    cursor
        .eat_group(Delimiter::Parenthesis)
        .map(RoleBody::Args)
        .or_else(|| cursor.eat_group(Delimiter::Brace).map(RoleBody::Block))
}

fn emit_inline_role(
    ident: &Ident,
    name: &str,
    role_tokens: &TokenStream,
    cursor: &mut Cursor,
    out_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let span = ident.span();
    stmts.extend(probe_symbol(&quote!(::ctl_core::__dsl::inline::#ident)));
    match eat_role_body(cursor) {
        Some(RoleBody::Args(parens)) => {
            let args = Cursor::split_comma_exprs(parens.stream());
            match args.as_slice() {
                [expr] => stmts.extend(quote! {
                    #out_ident = #out_ident.append_spans(#role_tokens, #expr);
                }),
                [expr, sep] => stmts.extend(quote! {
                    #out_ident = #out_ident.append_spans_with(#role_tokens, #expr, #sep);
                }),
                [] => diag.error(
                    parens.span(),
                    format!("`{name}(...)` expects one value or `(collection, separator)`"),
                ),
                _ => diag.error(
                    parens.span(),
                    format!(
                        "`{name}(...)` accepts at most two arguments: `(value)` or `(collection, separator)`"
                    ),
                ),
            }
        }
        Some(RoleBody::Block(braces)) => {
            let inner = parse_inline_block(braces.stream(), "__ctl_inner", diag);
            stmts.extend(quote! {
                #out_ident = #out_ident.append_role(#role_tokens, #inner);
            });
        }
        None => diag.error(
            span,
            format!("expected `{name}(...)` or `{name} {{ ... }}`"),
        ),
    }
}

fn parse_link(
    ident: &Ident,
    cursor: &mut Cursor,
    out_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let span = ident.span();
    stmts.extend(probe_symbol(&quote!(::ctl_core::__dsl::inline::#ident)));

    let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) else {
        diag.error(
            span,
            r#"expected `link(url, "label")` or `link(url) { ... }`"#,
        );
        return;
    };
    let args = Cursor::split_comma_exprs(parens.stream());
    match args.as_slice() {
        [url_expr] => {
            let link_val = lower_link_expr(url_expr);
            let Some(braces) = cursor.eat_group(Delimiter::Brace) else {
                diag.error(
                    parens.span(),
                    r#"expected `{ ... }` label body after `link(url)` or a second label argument `link(url, "label")`"#,
                );
                return;
            };
            let label = parse_inline_block(braces.stream(), "__ctl_link_text", diag);
            stmts.extend(quote! {
                #out_ident = #out_ident.append_link(#link_val, #label);
            });
        }
        [url_expr, label_expr] => {
            let link_val = lower_link_expr(url_expr);
            stmts.extend(quote! {
                #out_ident = #out_ident.append_link(#link_val, ::ctl_core::document::Text::from(#label_expr));
            });
        }
        _ => diag.error(
            parens.span(),
            "`link(...)` expects `(url, label)` or `(url) { ... }`",
        ),
    }
}

fn lower_link_expr(url_expr: &TokenStream) -> TokenStream {
    if let Some(lit) = as_single_string_lit(url_expr) {
        let raw = lit.raw;
        return quote_spanned!(lit.span => {
            const { ::ctl_core::document::Link::assert_valid_url(#raw); }
            ::ctl_core::document::Link::from_static(#raw)
        });
    }
    url_expr.clone()
}

/// Resolve a DSL role identifier to its `::ctl_core::document::Role` path.
pub(crate) fn role_variant_tokens(name: &str) -> Option<TokenStream> {
    let variant = match name {
        "plain" => "Plain",
        "heading" => "Heading",
        "success" => "Success",
        "warning" => "Warning",
        "error" => "Error",
        "metavar" => "Metavar",
        "muted" => "Muted",
        "code" => "Code",
        "id" => "Id",
        "strong" => "Strong",
        "em" => "Emphasis",
        _ => return None,
    };
    let variant_ident = Ident::new(variant, Span::call_site());
    Some(quote!(::ctl_core::document::Role::#variant_ident))
}

/// True when `cursor` starts a block-level keyword inside `li { ... }`.
fn is_block_start(cursor: &Cursor) -> bool {
    let Some(TokenTree::Ident(ident)) = cursor.peek() else {
        return false;
    };
    matches!(
        ident.to_string().as_str(),
        "h" | "p"
            | "section"
            | "ul"
            | "ol"
            | "table"
            | "code_block"
            | "verbatim"
            | "fields"
            | "notice"
            | "rule"
    )
}
