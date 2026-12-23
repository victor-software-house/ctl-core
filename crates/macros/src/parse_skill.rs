//! Error-recovering parser and code generator for `skill!`.

use proc_macro2::{Delimiter, Ident, Span, TokenStream};
use quote::quote;

use crate::cursor::{Cursor, Diagnostics, as_single_string_lit};
use crate::parse_doc::{is_ident, parse_known_block};
use crate::parse_inline::{parse_control, parse_control_header, parse_for_header};
use crate::parse_topic::{expect_colon, parse_topic_body};
use crate::validate::{
    validate_compatibility, validate_description, validate_non_empty, validate_slug,
    validate_unique_topic_names,
};

/// Expand `skill! { description: "...", ... }` into a `SkillDoc`.
pub(crate) fn expand_skill(input: TokenStream) -> TokenStream {
    let mut cursor = Cursor::new(input);
    let mut diag = Diagnostics::default();
    let mut state = SkillState::default();

    parse_skill_entries(&mut cursor, &mut state, &mut diag);
    validate_unique_topic_names(&state.static_topic_names, &mut diag);

    let builder_chain = state.builder_chain;
    let parts_stmts = state.parts_stmts;
    let examples_stmts = state.examples_stmts;
    let topics_stmts = state.topics_stmts;
    let metadata_stmts = state.metadata_stmts;
    let post_chain = state.post_chain;
    let probes = state.probes;
    let errors = diag.to_tokens();

    let parts_ident = Ident::new("__ctl_parts", Span::mixed_site());
    let examples_ident = Ident::new("__ctl_examples", Span::mixed_site());
    let topics_ident = Ident::new("__ctl_topics", Span::mixed_site());
    let meta_ident = Ident::new("__ctl_meta", Span::mixed_site());

    quote! {{
        #errors
        #probes
        let mut #parts_ident: ::std::vec::Vec<::ctl_core::catalog::skill::SkillPart> = ::std::vec::Vec::new();
        #parts_stmts
        let mut #examples_ident: ::std::vec::Vec<::ctl_core::catalog::CommandExample> = ::std::vec::Vec::new();
        #examples_stmts
        let mut #topics_ident: ::std::vec::Vec<::ctl_core::catalog::skill::SkillTopic> = ::std::vec::Vec::new();
        #topics_stmts
        let mut #meta_ident: ::std::collections::BTreeMap<::std::string::String, ::std::string::String> = ::std::collections::BTreeMap::new();
        #metadata_stmts
        ::ctl_core::catalog::skill::SkillDoc::builder()
            #builder_chain
            .metadata(#meta_ident)
            .parts(#parts_ident)
            .examples(#examples_ident)
            .topics(#topics_ident)
            .build()
            #post_chain
    }}
}

#[derive(Default)]
struct SkillState {
    builder_chain: TokenStream,
    post_chain: TokenStream,
    parts_stmts: TokenStream,
    examples_stmts: TokenStream,
    topics_stmts: TokenStream,
    metadata_stmts: TokenStream,
    probes: TokenStream,
    static_topic_names: Vec<(Span, String)>,
}

fn parse_skill_entries(cursor: &mut Cursor, state: &mut SkillState, diag: &mut Diagnostics) {
    while !cursor.is_empty() {
        if cursor.eat_punct(',').is_some() || cursor.eat_punct(';').is_some() {
            continue;
        }
        if cursor.peek_punct('@') {
            parse_skill_control(cursor, state, diag);
            continue;
        }
        let Some(ident) = cursor.eat_ident() else {
            if let Some(tt) = cursor.next() {
                diag.error(tt.span(), format!("unexpected token `{tt}` in `skill!`"));
            }
            continue;
        };
        parse_skill_ident(&ident, cursor, state, diag);
    }
}

fn parse_skill_ident(
    ident: &Ident,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let name = ident.to_string();
    let span = ident.span();

    if parse_skill_frontmatter(ident, &name, cursor, state, diag) {
        return;
    }

    match name.as_str() {
        "commands_slot" => push_slot(ident, "Commands", cursor, state),
        "examples_slot" => push_slot(ident, "Examples", cursor, state),
        "environment_slot" => push_slot(ident, "Environment", cursor, state),
        "errors_slot" => push_slot(ident, "Errors", cursor, state),
        "topics_slot" => push_slot(ident, "Topics", cursor, state),
        "omit_commands" | "omit_examples" | "omit_environment" | "omit_errors" | "omit_topics" => {
            let _ = cursor.eat_punct(';');
            state.post_chain.extend(quote!(.#ident()));
        }
        "examples" => parse_examples_block(span, cursor, diag, &mut state.examples_stmts),
        "topic" => parse_inline_topic(span, cursor, state, diag),
        "topics" => parse_external_topics(span, cursor, state, diag),
        _ => parse_skill_block_or_probe(ident, cursor, state, diag),
    }
}

fn parse_skill_frontmatter(
    ident: &Ident,
    name: &str,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) -> bool {
    let span = ident.span();
    match name {
        "description" => {
            parse_description_field(ident, cursor, state, diag);
            true
        }
        "name" => {
            parse_name_field(ident, cursor, state, diag);
            true
        }
        "license" => {
            expect_colon(cursor, span, "license", diag);
            let expr = cursor.collect_until_sep();
            if let Some(lit) = as_single_string_lit(&expr) {
                let _ = validate_non_empty(lit.span, &lit.decoded, "skill license", diag);
            }
            state.builder_chain.extend(quote!(.#ident(#expr)));
            true
        }
        "compatibility" => {
            expect_colon(cursor, span, "compatibility", diag);
            let expr = cursor.collect_until_sep();
            if let Some(lit) = as_single_string_lit(&expr) {
                let _ = validate_compatibility(lit.span, &lit.decoded, diag);
            }
            state.builder_chain.extend(quote!(.#ident(#expr)));
            true
        }
        "allowed_tools" | "stub" | "budget" | "sentinel" => {
            expect_colon(cursor, span, name, diag);
            let expr = cursor.collect_until_sep();
            state.builder_chain.extend(quote!(.#ident(#expr)));
            true
        }
        "stub_intro" => {
            expect_colon(cursor, span, "stub_intro", diag);
            let expr = cursor.collect_until_sep();
            state.post_chain.extend(quote!(.stub_intro(#expr)));
            true
        }
        "metadata" => {
            let meta_ident = Ident::new("__ctl_meta", Span::mixed_site());
            parse_string_map(
                span,
                cursor,
                "metadata",
                diag,
                &mut state.metadata_stmts,
                |k, v| {
                    quote! { #meta_ident.insert(::std::string::String::from(#k), ::std::string::String::from(#v)); }
                },
            );
            true
        }
        "references" => {
            let mut ref_stmts = TokenStream::new();
            parse_string_map(
                span,
                cursor,
                "references",
                diag,
                &mut ref_stmts,
                |path, title| {
                    quote! { .reference(#path, #title) }
                },
            );
            state.post_chain.extend(ref_stmts);
            true
        }
        _ => false,
    }
}

fn parse_description_field(
    ident: &Ident,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let span = ident.span();
    expect_colon(cursor, span, "description", diag);
    let expr = cursor.collect_until_sep();
    let mut check = Cursor::new(expr.clone());
    if is_ident(check.peek(), "from_catalog") {
        let _ = check.eat_ident();
        if check.is_empty() {
            state
                .builder_chain
                .extend(quote!(.description_from_catalog()));
            return;
        }
    }
    if let Some(lit) = as_single_string_lit(&expr) {
        let setter = if validate_description(lit.span, &lit.decoded, diag) {
            let raw = lit.raw;
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::SkillDescription::from_static(#raw) })
            )
        } else {
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::SkillDescription::from_static("invalid") })
            )
        };
        state.builder_chain.extend(setter);
    } else {
        state.builder_chain.extend(quote!(.#ident(#expr)));
    }
}

fn parse_name_field(
    ident: &Ident,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let span = ident.span();
    expect_colon(cursor, span, "name", diag);
    let expr = cursor.collect_until_sep();
    if let Some(lit) = as_single_string_lit(&expr) {
        let setter = if validate_slug(lit.span, &lit.decoded, "name", diag) {
            let raw = lit.raw;
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::SkillName::from_static(#raw) })
            )
        } else {
            quote!(
                .#ident(const { ::ctl_core::catalog::skill::SkillName::from_static("invalid") })
            )
        };
        state.builder_chain.extend(setter);
    } else {
        state.builder_chain.extend(quote!(.#ident(#expr)));
    }
}

fn parse_skill_block_or_probe(
    ident: &Ident,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let doc_ident = Ident::new("__ctl_part_doc", Span::mixed_site());
    let mut block_stmts = TokenStream::new();
    if parse_known_block(ident, cursor, &doc_ident, diag, &mut block_stmts) {
        let parts_ident = Ident::new("__ctl_parts", Span::mixed_site());
        state.parts_stmts.extend(quote! {{
            let mut #doc_ident = ::ctl_core::document::Document::new();
            #block_stmts
            for __ctl_blk in #doc_ident.blocks().iter().cloned() {
                match __ctl_blk {
                    ::ctl_core::document::Block::Section(__sec) => {
                        #parts_ident.push(::ctl_core::catalog::skill::SkillPart::Section(__sec));
                    }
                    __other => {
                        #parts_ident.push(::ctl_core::catalog::skill::SkillPart::Block(__other));
                    }
                }
            }
        }});
        return;
    }
    state.probes.extend(quote! {
        let _: fn() = || {
            use ::ctl_core::__dsl::completions::SkillDirectives::*;
            let _ = #ident;
        };
    });
}

fn push_slot(ident: &Ident, variant: &str, cursor: &mut Cursor, state: &mut SkillState) {
    let _ = cursor.eat_punct(';');
    let var_ident = Ident::new(variant, Span::call_site());
    let parts_ident = Ident::new("__ctl_parts", Span::mixed_site());
    state.probes.extend(quote! {
        let _: fn() = || { let _ = ::ctl_core::__dsl::completions::SkillDirectives::#ident; };
    });
    state.parts_stmts.extend(quote! {
        #parts_ident.push(::ctl_core::catalog::skill::SkillPart::#var_ident);
    });
}

fn parse_inline_topic(
    span: Span,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let preset_slug = cursor.eat_group(Delimiter::Parenthesis).map(|g| g.stream());
    let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, r#"expected `topic("slug") { summary: "...", ... }`"#);
        return;
    };
    let mut body_cursor = Cursor::new(body_group.stream());
    let topic_expr = parse_topic_body(
        preset_slug,
        &mut body_cursor,
        &mut state.static_topic_names,
        diag,
    );
    let topics_ident = Ident::new("__ctl_topics", Span::mixed_site());
    state.topics_stmts.extend(quote! {
        #topics_ident.push(#topic_expr);
    });
}

fn parse_external_topics(
    span: Span,
    cursor: &mut Cursor,
    state: &mut SkillState,
    diag: &mut Diagnostics,
) {
    let _ = cursor.eat_punct(':');
    let topics_ident = Ident::new("__ctl_topics", Span::mixed_site());
    if let Some(bracket) = cursor.eat_group(Delimiter::Bracket) {
        let _ = cursor.eat_punct(',');
        let items = Cursor::split_comma_exprs(bracket.stream());
        state.topics_stmts.extend(quote! {
            #topics_ident.extend([#(#items),*]);
        });
        return;
    }
    let expr = cursor.collect_until_sep();
    if expr.is_empty() {
        diag.error(
            span,
            "expected `topics [topic_a(), topic_b()]` or `topics: iter`",
        );
        return;
    }
    state.topics_stmts.extend(quote! {
        #topics_ident.extend(#expr);
    });
}

fn parse_examples_block(
    span: Span,
    cursor: &mut Cursor,
    diag: &mut Diagnostics,
    out: &mut TokenStream,
) {
    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(
            span,
            r#"expected `examples { "Summary" => "invocation", }`"#,
        );
        return;
    };
    let mut c = Cursor::new(group.stream());
    out.extend(parse_examples_entries(&mut c, diag));
}

fn parse_examples_entries(cursor: &mut Cursor, diag: &mut Diagnostics) -> TokenStream {
    let examples_ident = Ident::new("__ctl_examples", Span::mixed_site());
    let mut out = TokenStream::new();
    while !cursor.is_empty() {
        if cursor.eat_punct(',').is_some() {
            continue;
        }
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut out, parse_examples_entries);
            continue;
        }
        let Some(summary) = cursor.collect_until_fat_arrow() else {
            diag.error(
                cursor.current_span(),
                r#"expected `"summary" => "invocation"` inside `examples`"#,
            );
            let _ = cursor.rest();
            break;
        };
        let invocation = cursor.collect_until_sep();
        if let Some(lit) = as_single_string_lit(&summary) {
            let _ = validate_non_empty(lit.span, &lit.decoded, "example summary", diag);
        }
        if let Some(lit) = as_single_string_lit(&invocation) {
            let _ = validate_non_empty(lit.span, &lit.decoded, "example invocation", diag);
        }
        out.extend(quote! {
            #examples_ident.push(::ctl_core::catalog::CommandExample::new(#summary, #invocation));
        });
    }
    out
}

fn parse_string_map(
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

fn parse_skill_control(cursor: &mut Cursor, state: &mut SkillState, diag: &mut Diagnostics) {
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
                diag.error(kw.span(), "expected `{ ... }` after `@if`");
                return;
            };
            let mut inner = SkillState::default();
            let mut then_c = Cursor::new(then_group.stream());
            parse_skill_entries(&mut then_c, &mut inner, diag);
            emit_wrapped_skill(inner, state, |stmts| quote!(if #cond { #stmts }));
        }
        "for" => {
            let Some((pat, iter)) = parse_for_header(cursor, kw.span(), diag) else {
                return;
            };
            let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
                diag.error(kw.span(), "expected `{ ... }` after `@for`");
                return;
            };
            let mut inner = SkillState::default();
            let mut body_c = Cursor::new(body_group.stream());
            parse_skill_entries(&mut body_c, &mut inner, diag);
            emit_wrapped_skill(inner, state, |stmts| quote!(for #pat in #iter { #stmts }));
        }
        other => diag.error(kw.span(), format!("unknown directive `@{other}`")),
    }
}

fn emit_wrapped_skill(
    inner: SkillState,
    state: &mut SkillState,
    wrap: impl Fn(TokenStream) -> TokenStream,
) {
    if !inner.parts_stmts.is_empty() {
        state.parts_stmts.extend(wrap(inner.parts_stmts));
    }
    if !inner.examples_stmts.is_empty() {
        state.examples_stmts.extend(wrap(inner.examples_stmts));
    }
    if !inner.topics_stmts.is_empty() {
        state.topics_stmts.extend(wrap(inner.topics_stmts));
    }
}
