//! Error-recovering parser and code generator for standalone `topic!` and
//! inline `topic("slug") { ... }` blocks inside `skill!`.

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::quote;

use crate::cursor::{Cursor, Diagnostics, as_single_string_lit};
use crate::parse_doc::{parse_doc_blocks, parse_known_block};
use crate::parse_inline::parse_control;
use crate::validate::{validate_non_empty, validate_slug, validate_unique_topic_names};

/// Expand `topic! { slug: "...", summary: "...", ... }` into a `SkillTopic`.
pub(crate) fn expand_topic(input: TokenStream) -> TokenStream {
    let mut cursor = Cursor::new(input);
    let mut diag = Diagnostics::default();
    let mut static_names = Vec::new();
    let expr = parse_topic_body(None, &mut cursor, &mut static_names, &mut diag);
    validate_unique_topic_names(&static_names, &mut diag);
    let errors = diag.to_tokens();
    quote! {{
        #errors
        #expr
    }}
}

/// Parse frontmatter keys and semantic body blocks for one topic.
pub(crate) fn parse_topic_body(
    preset_slug: Option<TokenStream>,
    cursor: &mut Cursor,
    static_names: &mut Vec<(Span, String)>,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut builder_chain = TokenStream::new();
    let mut probes = TokenStream::new();
    let doc_ident = Ident::new("__ctl_topic_doc", Span::mixed_site());
    let mut doc_stmts = TokenStream::new();

    if let Some(slug_expr) = preset_slug {
        let slug_ident = Ident::new("slug", Span::call_site());
        append_slug_setter(
            &slug_ident,
            &slug_expr,
            static_names,
            diag,
            &mut builder_chain,
        );
    }

    while !cursor.is_empty() {
        if cursor.eat_punct(',').is_some() || cursor.eat_punct(';').is_some() {
            continue;
        }
        if is_topic_frontmatter_key(cursor)
            && let Some(ident) = cursor.eat_ident()
        {
            parse_topic_frontmatter(&ident, cursor, static_names, diag, &mut builder_chain);
            continue;
        }
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut doc_stmts, |inner, inner_diag| {
                parse_doc_blocks(inner, &doc_ident, inner_diag)
            });
            continue;
        }
        if let Some(group) = cursor.eat_group(Delimiter::Parenthesis) {
            let expr = group.stream();
            doc_stmts.extend(quote! {
                #doc_ident = #doc_ident.extend(#expr);
            });
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            if parse_known_block(&ident, cursor, &doc_ident, diag, &mut doc_stmts) {
                continue;
            }
            probes.extend(quote! {
                let _: fn() = || {
                    use ::ctl_core::__dsl::completions::TopicDirectives::*;
                    let _ = #ident;
                };
            });
            continue;
        }
        if let Some(tt) = cursor.next() {
            diag.error(tt.span(), format!("unexpected token `{tt}` in topic"));
        }
    }

    quote! {{
        #probes
        let mut #doc_ident = ::ctl_core::document::Document::new();
        #doc_stmts
        ::ctl_core::catalog::skill::SkillTopic::builder()
            #builder_chain
            .body(#doc_ident)
            .build()
    }}
}

fn parse_topic_frontmatter(
    ident: &Ident,
    cursor: &mut Cursor,
    static_names: &mut Vec<(Span, String)>,
    diag: &mut Diagnostics,
    builder_chain: &mut TokenStream,
) {
    let name = ident.to_string();
    let span = ident.span();
    expect_colon(cursor, span, &name, diag);
    let expr = cursor.collect_until_sep();
    match name.as_str() {
        "slug" => append_slug_setter(ident, &expr, static_names, diag, builder_chain),
        "summary" => {
            if let Some(lit) = as_single_string_lit(&expr) {
                let _ = validate_non_empty(lit.span, &lit.decoded, "topic summary", diag);
            }
            builder_chain.extend(quote!(.#ident(#expr)));
        }
        "aliases" => {
            collect_static_string_array(&expr, static_names);
            builder_chain.extend(quote!(.#ident(#expr)));
        }
        "keywords" => {
            builder_chain.extend(quote!(.#ident(#expr)));
        }
        _ => {}
    }
}

fn append_slug_setter(
    ident: &Ident,
    expr: &TokenStream,
    static_names: &mut Vec<(Span, String)>,
    diag: &mut Diagnostics,
    builder_chain: &mut TokenStream,
) {
    if let Some(lit) = as_single_string_lit(expr) {
        let setter = if validate_slug(lit.span, &lit.decoded, "topic", diag) {
            static_names.push((lit.span, lit.decoded));
            let raw = lit.raw;
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::TopicSlug::from_static(#raw) })
            )
        } else {
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::TopicSlug::from_static("invalid") })
            )
        };
        builder_chain.extend(setter);
    } else {
        builder_chain.extend(quote!(.#ident(#expr)));
    }
}

fn collect_static_string_array(expr: &TokenStream, out: &mut Vec<(Span, String)>) {
    let mut c = Cursor::new(expr.clone());
    if let Some(bracket) = c.eat_group(Delimiter::Bracket)
        && c.is_empty()
    {
        for item in Cursor::split_comma_exprs(bracket.stream()) {
            if let Some(lit) = as_single_string_lit(&item) {
                out.push((lit.span, lit.decoded));
            }
        }
    }
}

fn is_topic_frontmatter_key(cursor: &Cursor) -> bool {
    let Some(TokenTree::Ident(ident)) = cursor.peek() else {
        return false;
    };
    matches!(
        ident.to_string().as_str(),
        "slug" | "summary" | "aliases" | "keywords"
    ) && matches!(cursor.peek_n(1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
}

/// Expect a `:` after a frontmatter field name.
pub(crate) fn expect_colon(cursor: &mut Cursor, span: Span, field: &str, diag: &mut Diagnostics) {
    if cursor.eat_punct(':').is_none() {
        diag.error(span, format!("expected `:` after `{field}`"));
    }
}

/// Parse a `{ "key" => "value", }` map block with static non-empty validation.
pub(crate) fn parse_string_map(
    span: Span,
    cursor: &mut Cursor,
    kw: &str,
    diag: &mut Diagnostics,
    out: &mut TokenStream,
    emit: impl Fn(TokenStream, TokenStream) -> TokenStream,
) {
    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, format!(r#"expected `{kw} {{ "key" => "value", }}`"#));
        return;
    };
    let mut c = Cursor::new(group.stream());
    while !c.is_empty() {
        if c.eat_punct(',').is_some() {
            continue;
        }
        let Some(k) = c.collect_until_fat_arrow() else {
            diag.error(
                c.current_span(),
                format!("expected `key => value` inside `{kw}`"),
            );
            let _ = c.rest();
            break;
        };
        let v = c.collect_until_sep();
        if let Some(lit) = as_single_string_lit(&k) {
            let _ = validate_non_empty(lit.span, &lit.decoded, kw, diag);
        }
        if let Some(lit) = as_single_string_lit(&v) {
            let _ = validate_non_empty(lit.span, &lit.decoded, kw, diag);
        }
        out.extend(emit(k, v));
    }
}
