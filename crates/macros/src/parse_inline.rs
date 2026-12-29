//! Error-recovering parser and code generator for `text!` and inline rich text.

use std::mem;

use proc_macro2::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};
use quote::{ToTokens as _, quote, quote_spanned};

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
        let inner = parse_inline_block(braces.stream(), "__ctl_inner", diag);
        stmts.extend(quote! {
            #out_ident = #out_ident.append_role(#role_tokens, #inner);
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

/// Shared `@if` / `@for` / `@match` directive parser used across inline,
/// document, list, table, fields, and examples contexts.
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
        diag.error(at_span, "expected `@if`, `@for`, or `@match`");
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
            if let Some(else_group) = eat_optional_else(cursor, diag) {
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
        "match" => {
            let scrutinee = parse_control_header(cursor, kw.span(), diag);
            match parse_match_arms(cursor, kw.span(), diag, parse_body) {
                Ok(arms) => stmts.extend(quote! { match #scrutinee { #arms } }),
                Err((span, msg)) => diag.error(span, msg),
            }
        }
        other => diag.error(
            kw.span(),
            format!("unknown directive `@{other}`; expected `@if`, `@for`, or `@match`"),
        ),
    }
}

fn parse_match_arms<F>(
    cursor: &mut Cursor,
    kw_span: Span,
    diag: &mut Diagnostics,
    mut parse_body: F,
) -> Result<TokenStream, (Span, &'static str)>
where
    F: FnMut(&mut Cursor, &mut Diagnostics) -> TokenStream,
{
    let arms_group = cursor.eat_group(Delimiter::Brace).ok_or((
        kw_span,
        "expected `{ pat => { ... }, ... }` body after `@match`",
    ))?;
    let mut arms_cursor = Cursor::new(arms_group.stream());
    let mut arms = TokenStream::new();
    while !arms_cursor.is_empty() {
        let (pat, body_group) = parse_match_arm(&mut arms_cursor)?;
        let mut body_cursor = Cursor::new(body_group.stream());
        let body = parse_body(&mut body_cursor, diag);
        arms.extend(quote! { #pat => { #body } });
    }
    Ok(arms)
}

fn parse_match_arm(cursor: &mut Cursor) -> Result<(TokenStream, Group), (Span, &'static str)> {
    let pat_span = cursor.current_span();
    let pat = cursor
        .collect_until_fat_arrow()
        .filter(|tokens| !tokens.is_empty())
        .ok_or((pat_span, "expected `pattern => { ... }` arm in `@match`"))?;
    let body = cursor.eat_group(Delimiter::Brace).ok_or_else(|| {
        (
            cursor.current_span(),
            "expected `{ ... }` arm body after `=>` in `@match`",
        )
    })?;
    let _ = cursor.eat_punct(',');
    Ok((pat, body))
}

/// Consume an optional `else { ... }` branch after `@if`.
pub(crate) fn eat_optional_else(cursor: &mut Cursor, diag: &mut Diagnostics) -> Option<Group> {
    if cursor.peek_ident_str().as_deref() != Some("else") {
        return None;
    }
    let _ = cursor.eat_ident();
    let Some(else_group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(
            cursor.current_span(),
            "expected `{ ... }` body after `else`",
        );
        return None;
    };
    Some(else_group)
}

/// Parse either `(cond)` or unparenthesized `cond` before `{`, keeping tuple
/// expressions like `(a, b)` and parenthesized struct literals like
/// `(Key { id: 1 })` intact.
pub(crate) fn parse_control_header(
    cursor: &mut Cursor,
    kw_span: Span,
    diag: &mut Diagnostics,
) -> TokenStream {
    let raw = cursor.eat_until_brace();
    let out = match single_paren_stream(&raw) {
        Some(inner)
            if !inner.is_empty()
                && !has_top_level_comma(&inner)
                && (!has_top_level_brace(&inner) || has_top_level_let(&inner)) =>
        {
            inner
        }
        _ => raw,
    };
    if out.is_empty() {
        diag.error(kw_span, "expected condition before `{ ... }`");
    }
    out
}

/// Parse either `(pat in iter)` or `pat in iter` before `{`, including tuple
/// destructuring patterns such as `@for (a, b) in pairs`.
pub(crate) fn parse_for_header(
    cursor: &mut Cursor,
    kw_span: Span,
    diag: &mut Diagnostics,
) -> Option<(TokenStream, TokenStream)> {
    let starts_tuple_pat = matches!(
        (cursor.peek(), cursor.peek_n(1)),
        (Some(TokenTree::Group(group)), Some(TokenTree::Ident(ident)))
            if group.delimiter() == Delimiter::Parenthesis && ident == "in"
    );
    let header = if !starts_tuple_pat && let Some(group) = cursor.eat_group(Delimiter::Parenthesis)
    {
        group.stream()
    } else {
        cursor.eat_until_brace()
    };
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

fn single_paren_stream(stream: &TokenStream) -> Option<TokenStream> {
    let mut iter = stream.clone().into_iter();
    match (iter.next(), iter.next()) {
        (Some(TokenTree::Group(group)), None) if group.delimiter() == Delimiter::Parenthesis => {
            Some(group.stream())
        }
        _ => None,
    }
}

fn has_top_level_comma(stream: &TokenStream) -> bool {
    stream
        .clone()
        .into_iter()
        .any(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == ','))
}

fn has_top_level_brace(stream: &TokenStream) -> bool {
    stream
        .clone()
        .into_iter()
        .any(|tt| matches!(tt, TokenTree::Group(group) if group.delimiter() == Delimiter::Brace))
}

fn has_top_level_let(stream: &TokenStream) -> bool {
    stream
        .clone()
        .into_iter()
        .any(|tt| matches!(tt, TokenTree::Ident(ident) if ident == "let"))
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
