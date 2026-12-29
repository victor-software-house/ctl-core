//! Shared `@if`, `@for`, and `@match` control-directive parsing for inline,
//! document, and `skill!` DSL macros.

use proc_macro2::{Delimiter, Group, Span, TokenStream, TokenTree};
use quote::{ToTokens as _, quote};

use crate::cursor::{Cursor, Diagnostics};

/// Parsed `@if`, `@for`, or `@match` control directive shared by inline,
/// document, and `skill!` parsers.
pub(crate) enum ControlDirective {
    If {
        cond: TokenStream,
        then_group: Group,
        else_group: Option<Group>,
    },
    For {
        pat: TokenStream,
        iter: TokenStream,
        body_group: Group,
    },
    Match {
        kw_span: Span,
        scrutinee: TokenStream,
        arms: Vec<(TokenStream, Group)>,
    },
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
    let Some(directive) = parse_control_directive(cursor, diag, "`@if`, `@for`, or `@match`")
    else {
        return;
    };
    let emitted = match directive {
        ControlDirective::If {
            cond,
            then_group,
            else_group,
        } => {
            let then_body = parse_body(&mut Cursor::new(then_group.stream()), diag);
            else_group.map_or_else(
                || quote! { if #cond { #then_body } },
                |group| {
                    let else_body = parse_body(&mut Cursor::new(group.stream()), diag);
                    quote! { if #cond { #then_body } else { #else_body } }
                },
            )
        }
        ControlDirective::For {
            pat,
            iter,
            body_group,
        } => {
            let body = parse_body(&mut Cursor::new(body_group.stream()), diag);
            quote! { for #pat in #iter { #body } }
        }
        ControlDirective::Match {
            kw_span: _,
            scrutinee,
            arms,
        } => {
            let arm_tokens = arms.into_iter().map(|(pat, body_group)| {
                let body = parse_body(&mut Cursor::new(body_group.stream()), diag);
                quote! { #pat => { #body } }
            });
            quote! { match #scrutinee { #(#arm_tokens)* } }
        }
    };
    stmts.extend(emitted);
}

/// Parse an `@if`, `@for`, or `@match` directive into a typed
/// [`ControlDirective`], recording any syntax error in `diag`.
pub(crate) fn parse_control_directive(
    cursor: &mut Cursor,
    diag: &mut Diagnostics,
    expected: &str,
) -> Option<ControlDirective> {
    match try_parse_control_directive(cursor, diag, expected) {
        Ok(directive) => Some(directive),
        Err((span, msg)) => {
            diag.error(span, msg);
            None
        }
    }
}

fn try_parse_control_directive(
    cursor: &mut Cursor,
    diag: &mut Diagnostics,
    expected: &str,
) -> Result<ControlDirective, (Span, String)> {
    let at_span = cursor
        .eat_punct('@')
        .map_or_else(Span::call_site, |p| p.span());
    let kw = cursor
        .eat_ident()
        .ok_or_else(|| (at_span, format!("expected {expected}")))?;
    let kw_span = kw.span();
    match kw.to_string().as_str() {
        "if" => {
            let cond = parse_control_header(cursor, kw_span, diag);
            let then_group = cursor
                .eat_group(Delimiter::Brace)
                .ok_or_else(|| (kw_span, "expected `{ ... }` body after `@if`".to_owned()))?;
            let else_group = eat_optional_else(cursor, diag);
            Ok(ControlDirective::If {
                cond,
                then_group,
                else_group,
            })
        }
        "for" => {
            let (pat, iter) = parse_for_header(cursor, kw_span)?;
            let body_group = cursor
                .eat_group(Delimiter::Brace)
                .ok_or_else(|| (kw_span, "expected `{ ... }` body after `@for`".to_owned()))?;
            Ok(ControlDirective::For {
                pat,
                iter,
                body_group,
            })
        }
        "match" => {
            let scrutinee = parse_control_header(cursor, kw_span, diag);
            let arms = parse_match_arms(cursor, kw_span)?;
            Ok(ControlDirective::Match {
                kw_span,
                scrutinee,
                arms,
            })
        }
        other => Err((
            kw_span,
            format!("unknown directive `@{other}`; expected {expected}"),
        )),
    }
}

fn parse_match_arms(
    cursor: &mut Cursor,
    kw_span: Span,
) -> Result<Vec<(TokenStream, Group)>, (Span, String)> {
    let arms_group = cursor.eat_group(Delimiter::Brace).ok_or_else(|| {
        (
            kw_span,
            "expected `{ pat => { ... }, ... }` body after `@match`".to_owned(),
        )
    })?;
    let mut arms_cursor = Cursor::new(arms_group.stream());
    let mut arms = Vec::new();
    while !arms_cursor.is_empty() {
        arms.push(parse_match_arm(&mut arms_cursor)?);
    }
    Ok(arms)
}

fn parse_match_arm(cursor: &mut Cursor) -> Result<(TokenStream, Group), (Span, String)> {
    let pat_span = cursor.current_span();
    let pat = cursor
        .collect_until_fat_arrow()
        .filter(|tokens| !tokens.is_empty())
        .ok_or_else(|| {
            (
                pat_span,
                "expected `pattern => { ... }` arm in `@match`".to_owned(),
            )
        })?;
    let body = cursor.eat_group(Delimiter::Brace).ok_or_else(|| {
        (
            cursor.current_span(),
            "expected `{ ... }` arm body after `=>` in `@match`".to_owned(),
        )
    })?;
    let _ = cursor.eat_punct(',');
    Ok((pat, body))
}

/// Consume an optional `else { ... }` branch after `@if`.
fn eat_optional_else(cursor: &mut Cursor, diag: &mut Diagnostics) -> Option<Group> {
    (cursor.peek_ident_str().as_deref() == Some("else"))
        .then(|| {
            let _ = cursor.eat_ident();
            cursor.eat_group(Delimiter::Brace).or_else(|| {
                diag.error(
                    cursor.current_span(),
                    "expected `{ ... }` body after `else`",
                );
                None
            })
        })
        .flatten()
}

/// Parse either `(cond)` or unparenthesized `cond` before `{`, keeping tuple
/// expressions like `(a, b)` and parenthesized struct literals like
/// `(Key { id: 1 })` intact.
fn parse_control_header(cursor: &mut Cursor, kw_span: Span, diag: &mut Diagnostics) -> TokenStream {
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
fn parse_for_header(
    cursor: &mut Cursor,
    kw_span: Span,
) -> Result<(TokenStream, TokenStream), (Span, String)> {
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
        return Err((
            kw_span,
            "expected `@for (pattern in iterator) { ... }`".to_owned(),
        ));
    }
    Ok((pat, iter))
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
