//! Error-recovering parser and code generator for `text!` and inline rich text.

use std::mem;

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::{ToTokens as _, quote};

use crate::cursor::{Cursor, Diagnostics, as_single_string_lit};
use crate::validate::validate_url;

/// Controls whether inline parsing stops upon encountering a block keyword
/// (used inside `li { ... }` to transition cleanly into nested blocks).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InlineStop {
    EndOfStream,
    BlockKeyword,
}

/// Expand `text! { ... }` into a `ctl_core::document::Text` expression.
pub(crate) fn expand_text(input: TokenStream) -> TokenStream {
    let mut cursor = Cursor::new(input);
    let mut diag = Diagnostics::default();
    let out_ident = Ident::new("__ctl_text", Span::mixed_site());
    let body = parse_inline_stmts(&mut cursor, &out_ident, InlineStop::EndOfStream, &mut diag);
    let errors = diag.to_tokens();
    quote! {{
        #errors
        let mut #out_ident = ::ctl_core::document::Text::new();
        #body
        #out_ident
    }}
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

    if name == "br" {
        let _ = cursor.eat_punct(';');
        stmts.extend(quote! {
            let _: fn() = || { let _ = ::ctl_core::__dsl::inline::#ident; };
            #out_ident = #out_ident.hard_break();
        });
        return;
    }

    if name == "link" {
        parse_link(ident, cursor, out_ident, diag, stmts);
        return;
    }

    if let Some(role_tokens) = role_variant_tokens(&name) {
        emit_inline_role(ident, &name, &role_tokens, cursor, out_ident, diag, stmts);
        return;
    }

    // Recovery probe: let rust-analyzer autocomplete inline keywords and rustc
    // suggest the closest valid role name on the exact cursor Span.
    stmts.extend(quote! {
        let _: fn() = || {
            use ::ctl_core::__dsl::inline::*;
            let _ = #ident;
        };
    });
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
    stmts.extend(quote! {
        let _: fn() = || { let _ = ::ctl_core::__dsl::inline::#ident; };
    });
    if let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) {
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
        return;
    }
    if let Some(braces) = cursor.eat_group(Delimiter::Brace) {
        let mut inner_cursor = Cursor::new(braces.stream());
        let inner_ident = Ident::new("__ctl_inner", Span::mixed_site());
        let inner_stmts = parse_inline_stmts(
            &mut inner_cursor,
            &inner_ident,
            InlineStop::EndOfStream,
            diag,
        );
        stmts.extend(quote! {
            #out_ident = #out_ident.append_role(#role_tokens, {
                let mut #inner_ident = ::ctl_core::document::Text::new();
                #inner_stmts
                #inner_ident
            });
        });
        return;
    }
    diag.error(
        span,
        format!("expected `{name}(...)` or `{name} {{ ... }}`"),
    );
}

fn parse_link(
    ident: &Ident,
    cursor: &mut Cursor,
    out_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let span = ident.span();
    stmts.extend(quote! {
        let _: fn() = || { let _ = ::ctl_core::__dsl::inline::#ident; };
    });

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
            let link_val = lower_link_expr(url_expr, diag);
            let Some(braces) = cursor.eat_group(Delimiter::Brace) else {
                diag.error(
                    parens.span(),
                    r#"expected `{ ... }` label body after `link(url)` or a second label argument `link(url, "label")`"#,
                );
                return;
            };
            let mut inner_cursor = Cursor::new(braces.stream());
            let inner_ident = Ident::new("__ctl_link_text", Span::mixed_site());
            let inner_stmts = parse_inline_stmts(
                &mut inner_cursor,
                &inner_ident,
                InlineStop::EndOfStream,
                diag,
            );
            stmts.extend(quote! {
                #out_ident = #out_ident.append_link(#link_val, {
                    let mut #inner_ident = ::ctl_core::document::Text::new();
                    #inner_stmts
                    #inner_ident
                });
            });
        }
        [url_expr, label_expr] => {
            let link_val = lower_link_expr(url_expr, diag);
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

fn lower_link_expr(url_expr: &TokenStream, diag: &mut Diagnostics) -> TokenStream {
    if let Some(lit) = as_single_string_lit(url_expr) {
        if validate_url(lit.span, &lit.decoded, diag) {
            let raw = lit.raw;
            return quote!(::ctl_core::document::Link::from_static(#raw));
        }
        return quote!(::ctl_core::document::Link::from_static(
            "https://invalid.example"
        ));
    }
    url_expr.clone()
}

/// Shared `@if` / `@for` directive parser used across inline, document, list,
/// table, fields, and examples contexts.
pub(crate) fn parse_control<F>(
    cursor: &mut Cursor,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
    mut parse_body: F,
) where
    F: FnMut(&mut Cursor, &mut Diagnostics) -> TokenStream,
{
    let at_span = cursor
        .eat_punct('@')
        .map_or_else(Span::call_site, |p| p.span());
    let Some(kw) = cursor.eat_ident() else {
        diag.error(at_span, "expected `@if` or `@for`");
        return;
    };
    match kw.to_string().as_str() {
        "if" => {
            let cond = parse_control_header(cursor, kw.span(), diag);
            let Some(then_group) = cursor.eat_group(Delimiter::Brace) else {
                diag.error(kw.span(), "expected `{ ... }` body after `@if`");
                return;
            };
            let mut then_cursor = Cursor::new(then_group.stream());
            let then_body = parse_body(&mut then_cursor, diag);
            if cursor.peek_ident_str().as_deref() == Some("else") {
                let _ = cursor.eat_ident();
                let Some(else_group) = cursor.eat_group(Delimiter::Brace) else {
                    diag.error(
                        cursor.current_span(),
                        "expected `{ ... }` body after `else`",
                    );
                    return;
                };
                let mut else_cursor = Cursor::new(else_group.stream());
                let else_body = parse_body(&mut else_cursor, diag);
                stmts.extend(quote! {
                    if #cond { #then_body } else { #else_body }
                });
            } else {
                stmts.extend(quote! {
                    if #cond { #then_body }
                });
            }
        }
        "for" => {
            let Some((pat, iter)) = parse_for_header(cursor, kw.span(), diag) else {
                return;
            };
            let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
                diag.error(kw.span(), "expected `{ ... }` body after `@for`");
                return;
            };
            let mut body_cursor = Cursor::new(body_group.stream());
            let body = parse_body(&mut body_cursor, diag);
            stmts.extend(quote! {
                for #pat in #iter { #body }
            });
        }
        other => diag.error(
            kw.span(),
            format!("unknown directive `@{other}`; expected `@if` or `@for`"),
        ),
    }
}

/// Parse either `(cond)` or unparenthesized `cond` before `{`.
pub(crate) fn parse_control_header(
    cursor: &mut Cursor,
    kw_span: Span,
    diag: &mut Diagnostics,
) -> TokenStream {
    if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
        return group.stream();
    }
    let mut out = TokenStream::new();
    while !cursor.is_empty() && !cursor.peek_group(Delimiter::Brace) {
        if let Some(tt) = cursor.next() {
            tt.to_tokens(&mut out);
        }
    }
    if out.is_empty() {
        diag.error(kw_span, "expected condition before `{ ... }`");
    }
    out
}

/// Parse either `(pat in iter)` or `pat in iter` before `{`.
pub(crate) fn parse_for_header(
    cursor: &mut Cursor,
    kw_span: Span,
    diag: &mut Diagnostics,
) -> Option<(TokenStream, TokenStream)> {
    let header = cursor.eat_group(Delimiter::Parenthesis).map_or_else(
        || {
            let mut out = TokenStream::new();
            while !cursor.is_empty() && !cursor.peek_group(Delimiter::Brace) {
                if let Some(tt) = cursor.next() {
                    tt.to_tokens(&mut out);
                }
            }
            out
        },
        |group| group.stream(),
    );
    let mut pat = TokenStream::new();
    let mut iter = TokenStream::new();
    let mut found_in = false;
    for tt in header {
        if !found_in
            && let TokenTree::Ident(ref ident) = tt
            && ident == "in"
        {
            found_in = true;
            continue;
        }
        if found_in {
            tt.to_tokens(&mut iter);
        } else {
            tt.to_tokens(&mut pat);
        }
    }
    if !found_in || pat.is_empty() || iter.is_empty() {
        diag.error(kw_span, "expected `@for (pattern in iterator) { ... }`");
        return None;
    }
    Some((pat, iter))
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
