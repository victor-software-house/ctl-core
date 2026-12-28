//! Error-recovering parser and code generator for `skill!`.

use proc_macro2::{Delimiter, Ident, Span, TokenStream};
use quote::{quote, quote_spanned};
use unindent::unindent;

use crate::{
    cursor::{
        CodeBlockBody, Cursor, Diagnostics, as_single_string_lit, classify_code_block_body,
        emit_const_static_setter, probe_glob, probe_symbol,
    },
    parse_doc::{is_ident, parse_known_block},
    parse_inline::{
        eat_optional_else, parse_control, parse_control_header, parse_for_header,
        parse_inline_block,
    },
    parse_topic::{expect_colon, parse_string_map, parse_topic_body},
    validate::{validate_non_empty, validate_unique_topic_names},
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
    non_conditional: Vec<(Span, String)>,
}

impl SkillState {
    fn reject_non_conditional(fields: Vec<(Span, String)>, diag: &mut Diagnostics) {
        for (span, field) in fields {
            diag.error(
                span,
                format!("`{field}` cannot appear inside `@if` or `@for` in `skill!`"),
            );
        }
    }

    fn merge_wrapped(
        &mut self,
        inner: Self,
        diag: &mut Diagnostics,
        wrap: impl Fn(TokenStream) -> TokenStream,
    ) {
        Self::reject_non_conditional(inner.non_conditional, diag);
        for (dst, src) in [
            (&mut self.parts_stmts, inner.parts_stmts),
            (&mut self.examples_stmts, inner.examples_stmts),
            (&mut self.topics_stmts, inner.topics_stmts),
            (&mut self.metadata_stmts, inner.metadata_stmts),
        ] {
            if !src.is_empty() {
                dst.extend(wrap(src));
            }
        }
        self.probes.extend(inner.probes);
        self.static_topic_names.extend(inner.static_topic_names);
    }

    fn merge_if_else(
        &mut self,
        cond: &TokenStream,
        then_state: Self,
        else_state: Self,
        diag: &mut Diagnostics,
    ) {
        Self::reject_non_conditional(then_state.non_conditional, diag);
        Self::reject_non_conditional(else_state.non_conditional, diag);
        for (dst, then_src, else_src) in [
            (
                &mut self.parts_stmts,
                then_state.parts_stmts,
                else_state.parts_stmts,
            ),
            (
                &mut self.examples_stmts,
                then_state.examples_stmts,
                else_state.examples_stmts,
            ),
            (
                &mut self.topics_stmts,
                then_state.topics_stmts,
                else_state.topics_stmts,
            ),
            (
                &mut self.metadata_stmts,
                then_state.metadata_stmts,
                else_state.metadata_stmts,
            ),
        ] {
            if !then_src.is_empty() || !else_src.is_empty() {
                dst.extend(quote!(if #cond { #then_src } else { #else_src }));
            }
        }
        self.probes.extend(then_state.probes);
        self.probes.extend(else_state.probes);

        // Mutually exclusive branches may define the same topic slug/alias
        // independently; validate each branch internally, then merge one
        // case-insensitive union so conflicts with surrounding topics still
        // fail.
        validate_unique_topic_names(&then_state.static_topic_names, diag);
        validate_unique_topic_names(&else_state.static_topic_names, diag);
        let mut branch_union: Vec<(Span, String)> = Vec::new();
        for entry in then_state
            .static_topic_names
            .into_iter()
            .chain(else_state.static_topic_names)
        {
            if !branch_union
                .iter()
                .any(|(_, seen)| seen.eq_ignore_ascii_case(&entry.1))
            {
                branch_union.push(entry);
            }
        }
        self.static_topic_names.extend(branch_union);
    }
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
        "omit_commands" | "omit_examples" | "omit_environment" | "omit_errors" | "omit_topics"
        | "align_tables" => {
            let _ = cursor.eat_punct(';');
            state.non_conditional.push((span, name));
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
            return true;
        }
        "references" => {
            state.non_conditional.push((span, name.to_owned()));
            let mut ref_stmts = TokenStream::new();
            parse_string_map(
                span,
                cursor,
                "references",
                diag,
                &mut ref_stmts,
                |path, title| quote! { .reference(#path, #title) },
            );
            state.post_chain.extend(ref_stmts);
            return true;
        }
        "description" | "name" | "license" | "compatibility" | "allowed_tools" | "stub"
        | "budget" | "sentinel" | "stub_intro" | "examples_layout" | "markdown" => {}
        _ => return false,
    }

    state.non_conditional.push((span, name.to_owned()));
    expect_colon(cursor, span, name, diag);
    let expr = cursor.collect_until_sep();

    match name {
        "description" => {
            let mut check = Cursor::new(expr.clone());
            if is_ident(check.peek(), "from_catalog") {
                let _ = check.eat_ident();
                if check.is_empty() {
                    state
                        .builder_chain
                        .extend(quote!(.description_from_catalog()));
                    return true;
                }
            }
            let _ = emit_const_static_setter(
                ident,
                &expr,
                &quote!(::ctl_core::catalog::skill::SkillDescription),
                &mut state.builder_chain,
            );
        }
        "name" => {
            let _ = emit_const_static_setter(
                ident,
                &expr,
                &quote!(::ctl_core::catalog::skill::SkillName),
                &mut state.builder_chain,
            );
        }
        "license" => {
            if let Some(lit) = as_single_string_lit(&expr) {
                let _ = validate_non_empty(lit.span, &lit.decoded, "skill license", diag);
            }
            state.builder_chain.extend(quote!(.#ident(#expr)));
        }
        "compatibility" => {
            if let Some(lit) = as_single_string_lit(&expr) {
                let raw = lit.raw;
                let checked = quote_spanned!(lit.span => {
                    const { ::ctl_core::catalog::skill::assert_valid_compatibility(#raw); }
                    #raw
                });
                state.builder_chain.extend(quote!(.#ident(#checked)));
            } else {
                state.builder_chain.extend(quote!(.#ident(#expr)));
            }
        }
        "stub_intro" => state.post_chain.extend(quote!(.stub_intro(#expr))),
        _ => state.builder_chain.extend(quote!(.#ident(#expr))),
    }
    true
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
    state.probes.extend(probe_glob(
        &quote!(::ctl_core::__dsl::completions::SkillDirectives),
        ident,
    ));
}

fn push_slot(ident: &Ident, variant: &str, cursor: &mut Cursor, state: &mut SkillState) {
    let _ = cursor.eat_punct(';');
    let var_ident = Ident::new(variant, Span::call_site());
    let parts_ident = Ident::new("__ctl_parts", Span::mixed_site());
    state.probes.extend(probe_symbol(
        &quote!(::ctl_core::__dsl::completions::SkillDirectives::#ident),
    ));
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
        let Some(raw_summary) = cursor.collect_until_fat_arrow() else {
            diag.error(
                cursor.current_span(),
                r#"expected `"summary" => "invocation"` inside `examples`"#,
            );
            let _ = cursor.rest();
            break;
        };
        let summary = parse_example_summary(&raw_summary, diag);
        let invocation = parse_example_invocation(cursor, diag);
        out.extend(quote! {
            #examples_ident.push(::ctl_core::catalog::CommandExample::new(#summary, #invocation));
        });
    }
    out
}

fn parse_example_summary(raw_summary: &TokenStream, diag: &mut Diagnostics) -> TokenStream {
    let mut c = Cursor::new(raw_summary.clone());
    if let Some(braces) = c.eat_group(Delimiter::Brace)
        && c.is_empty()
    {
        return parse_inline_block(braces.stream(), "__ctl_example_summary", diag);
    }
    if let Some(lit) = as_single_string_lit(raw_summary) {
        let _ = validate_non_empty(lit.span, &lit.decoded, "example summary", diag);
    }
    raw_summary.clone()
}

fn parse_example_invocation(cursor: &mut Cursor, diag: &mut Diagnostics) -> TokenStream {
    if cursor.peek_ident_str().as_deref() == Some("code_block") {
        let span = cursor
            .eat_ident()
            .map_or_else(Span::call_site, |id| id.span());
        let mut verbatim = false;
        if let Some(parens) = cursor.eat_group(Delimiter::Parenthesis) {
            let mut p = Cursor::new(parens.stream());
            if p.peek_ident_str().as_deref() == Some("verbatim") {
                let _ = p.eat_ident();
                verbatim = true;
            }
        }
        let Some(body_group) = cursor.eat_group(Delimiter::Brace) else {
            diag.error(
                span,
                r#"expected `code_block { "..." }` or `code_block("sh") { "..." }`"#,
            );
            return quote!("");
        };
        let _ = cursor.eat_punct(',');
        let src_expr = body_group.stream();
        return match classify_code_block_body(&src_expr) {
            CodeBlockBody::Empty => {
                diag.error(
                    body_group.span(),
                    r##"empty `code_block`: expected a single multiline string literal (`r#"..."#`) or string expression"##,
                );
                quote!("")
            }
            CodeBlockBody::MultipleLiterals { second_span } => {
                diag.error(
                    second_span,
                    r##"`code_block` takes a single string literal or expression, not multiple string literals; use one multiline raw string literal (`r#"..."#`), which `code_block` auto-dedents at compile time"##,
                );
                quote!("")
            }
            CodeBlockBody::SingleLiteral(lit) => {
                let _ = validate_non_empty(lit.span, &lit.decoded, "example invocation", diag);
                if verbatim {
                    src_expr
                } else {
                    let dedented = unindent(&lit.decoded);
                    quote!(#dedented)
                }
            }
            CodeBlockBody::Expr if verbatim => src_expr,
            CodeBlockBody::Expr => {
                quote!(::ctl_core::document::CodeBlock::dedent_plain(#src_expr).source().to_owned())
            }
        };
    }
    let invocation = cursor.collect_until_sep();
    if let Some(lit) = as_single_string_lit(&invocation) {
        let _ = validate_non_empty(lit.span, &lit.decoded, "example invocation", diag);
        if lit.decoded.starts_with('\n') || lit.decoded.starts_with("\r\n") {
            let dedented = unindent(&lit.decoded);
            return quote!(#dedented);
        }
    }
    invocation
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
            let mut then_state = SkillState::default();
            let mut then_c = Cursor::new(then_group.stream());
            parse_skill_entries(&mut then_c, &mut then_state, diag);
            if let Some(else_group) = eat_optional_else(cursor, diag) {
                let mut else_state = SkillState::default();
                let mut else_c = Cursor::new(else_group.stream());
                parse_skill_entries(&mut else_c, &mut else_state, diag);
                state.merge_if_else(&cond, then_state, else_state, diag);
            } else {
                state.merge_wrapped(then_state, diag, |stmts| quote!(if #cond { #stmts }));
            }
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
            state.merge_wrapped(inner, diag, |stmts| quote!(for #pat in #iter { #stmts }));
        }
        other => diag.error(kw.span(), format!("unknown directive `@{other}`")),
    }
}
