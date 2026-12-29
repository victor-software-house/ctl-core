//! Pure code emission for `#[derive(Diagnostic)]`.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};

use super::parse::{
    ContainerSpec, DiagnosticBody, DiagnosticModel, ExitCodeExpr, FieldBinding, FieldRole,
    FieldShape, RecordSpec, SeverityExpr, SpanRoleOverride, StaticSeverity, StructuredSpec,
    UrlExpr, VariantSpec,
};

/// Emit `IntoDiagnostic`, `From<Self> for Diagnostic`, and `From<Self> for
/// DiagnosticError` for `model`.
pub(crate) fn emit(model: &DiagnosticModel) -> TokenStream {
    let ident = &model.ident;
    let (impl_generics, ty_generics, where_clause) = model.generics.split_for_impl();
    let into_body = match &model.body {
        DiagnosticBody::Struct(record) => emit_struct_body(record),
        DiagnosticBody::Enum(variants) => emit_enum_body(variants),
    };

    quote! {
        impl #impl_generics ::ctl_core::diagnostic::IntoDiagnostic for #ident #ty_generics #where_clause {
            fn into_diagnostic(self) -> ::ctl_core::diagnostic::Diagnostic {
                #into_body
            }
        }

        impl #impl_generics ::core::convert::From<#ident #ty_generics> for ::ctl_core::diagnostic::Diagnostic #where_clause {
            fn from(value: #ident #ty_generics) -> Self {
                ::ctl_core::diagnostic::IntoDiagnostic::into_diagnostic(value)
            }
        }

        impl #impl_generics ::core::convert::From<#ident #ty_generics> for ::ctl_core::diagnostic::DiagnosticError #where_clause {
            fn from(value: #ident #ty_generics) -> Self {
                ::ctl_core::diagnostic::DiagnosticError::from_diagnostic(value)
            }
        }
    }
}

fn emit_struct_body(record: &RecordSpec) -> TokenStream {
    match record {
        RecordSpec::Transparent { shape, member } => {
            let pat = emit_transparent_pattern(quote!(Self), *shape, member.as_ref());
            quote! {
                let #pat = self;
                ::ctl_core::diagnostic::IntoDiagnostic::into_diagnostic(__ctl_inner)
            }
        }
        RecordSpec::Structured(spec) => {
            let fallback = spec.container.title.is_none().then(|| {
                quote! {
                    let __ctl_fallback_title = ::std::string::ToString::to_string(&self);
                }
            });
            let pat = emit_pattern(quote!(Self), spec.shape, &spec.bindings);
            let borrowed_eval = emit_borrowed_eval(spec);
            let assemble = emit_assemble(spec);
            quote! {
                #fallback
                let (__ctl_title, __ctl_notes, __ctl_helps, __ctl_causes, __ctl_span_labels) = {
                    let #pat = &self;
                    #borrowed_eval
                };
                let #pat = self;
                #assemble
            }
        }
    }
}

fn emit_enum_body(variants: &[VariantSpec]) -> TokenStream {
    let needs_fallback = variants.iter().any(|variant| {
        matches!(
            &variant.record,
            RecordSpec::Structured(spec) if spec.container.title.is_none()
        )
    });
    let fallback = needs_fallback.then(|| {
        quote! {
            let __ctl_fallback_title = ::std::string::ToString::to_string(&self);
        }
    });

    let arms: Vec<TokenStream> = variants
        .iter()
        .map(|variant| {
            let var_ident = &variant.ident;
            let path = quote!(Self::#var_ident);
            match &variant.record {
                RecordSpec::Transparent { shape, member } => {
                    let pat = emit_transparent_pattern(path, *shape, member.as_ref());
                    quote! {
                        #pat => ::ctl_core::diagnostic::IntoDiagnostic::into_diagnostic(__ctl_inner),
                    }
                }
                RecordSpec::Structured(spec) => {
                    let move_pat = emit_pattern(path, spec.shape, &spec.bindings);
                    let ref_rebind = emit_ref_rebind(&spec.bindings);
                    let borrowed_eval = emit_borrowed_eval(spec);
                    let assemble = emit_assemble(spec);
                    quote! {
                        #move_pat => {
                            let (__ctl_title, __ctl_notes, __ctl_helps, __ctl_causes, __ctl_span_labels) = {
                                #ref_rebind
                                #borrowed_eval
                            };
                            #assemble
                        }
                    }
                }
            }
        })
        .collect();

    quote! {
        #fallback
        match self {
            #(#arms)*
        }
    }
}

fn emit_pattern(path: TokenStream, shape: FieldShape, bindings: &[FieldBinding]) -> TokenStream {
    match shape {
        FieldShape::Unit => path,
        FieldShape::Tuple => {
            let items = bindings.iter().map(|binding| {
                let local = &binding.local;
                quote!(#local)
            });
            quote!(#path(#(#items),*))
        }
        FieldShape::Named => {
            let items = bindings.iter().map(|binding| {
                let local = &binding.local;
                match &binding.member {
                    Some(member) if member == local => quote!(#local),
                    Some(member) => quote!(#member: #local),
                    None => quote!(#local),
                }
            });
            quote!(#path { #(#items),* })
        }
    }
}

fn emit_ref_rebind(bindings: &[FieldBinding]) -> TokenStream {
    let rebinds = bindings.iter().map(|binding| {
        let local = &binding.local;
        quote!(let #local = &#local;)
    });
    quote!(#(#rebinds)*)
}

fn emit_transparent_pattern(
    path: TokenStream,
    shape: FieldShape,
    member: Option<&syn::Ident>,
) -> TokenStream {
    match shape {
        FieldShape::Tuple => quote!(#path(__ctl_inner)),
        FieldShape::Named => member.map_or_else(
            || quote!(#path { __ctl_inner }),
            |ident| quote!(#path { #ident: __ctl_inner }),
        ),
        FieldShape::Unit => path,
    }
}

fn emit_borrowed_eval(spec: &StructuredSpec) -> TokenStream {
    let suppress_unused = spec.bindings.iter().map(|binding| {
        let local = &binding.local;
        quote!(let _ = &#local;)
    });
    let title = spec.container.title.as_ref().map_or_else(
        || quote!(::ctl_core::document::Text::plain(__ctl_fallback_title)),
        Clone::clone,
    );
    let notes = emit_text_vec(&spec.container.notes);
    let helps = emit_text_vec(&spec.container.helps);
    let causes = emit_text_vec(&spec.container.causes);
    let span_labels: Vec<TokenStream> = spec
        .bindings
        .iter()
        .filter_map(|binding| match &binding.role {
            Some(FieldRole::Span { role: _, label }) => Some(label.as_ref().map_or_else(
                || quote!(::core::option::Option::None),
                |tokens| quote!(::core::option::Option::Some(#tokens)),
            )),
            Some(
                FieldRole::SourceText
                | FieldRole::Note
                | FieldRole::Help
                | FieldRole::Cause
                | FieldRole::ErrorSource
                | FieldRole::Url
                | FieldRole::Code
                | FieldRole::Severity
                | FieldRole::ExitCode,
            )
            | None => None,
        })
        .collect();
    let span_labels = if span_labels.is_empty() {
        quote!(::std::vec::Vec::<
            ::core::option::Option<::ctl_core::document::Text>,
        >::new())
    } else {
        quote!(::std::vec![#(#span_labels),*])
    };

    quote! {
        #(#suppress_unused)*
        (
            #title,
            #notes,
            #helps,
            #causes,
            #span_labels,
        )
    }
}

fn emit_text_vec(items: &[TokenStream]) -> TokenStream {
    if items.is_empty() {
        quote!(::std::vec::Vec::<::ctl_core::document::Text>::new())
    } else {
        quote!(::std::vec![#(#items),*])
    }
}

fn emit_assemble(spec: &StructuredSpec) -> TokenStream {
    let initial_code = spec
        .container
        .code
        .as_ref()
        .map_or_else(|| quote!(""), |expr| quote!(#expr));
    let container_chains = emit_container_chains(&spec.container);
    let field_chains = emit_field_chains(&spec.bindings);
    let suppress_unused = spec
        .bindings
        .iter()
        .filter(|binding| binding.role.is_none())
        .map(|binding| {
            let local = &binding.local;
            quote!(let _ = &#local;)
        });

    quote! {
        #(#suppress_unused)*
        let _ = &__ctl_span_labels;
        ::ctl_core::__dsl::diagnostic::DiagnosticDraft::new(#initial_code, __ctl_title)
            #container_chains
            .notes(__ctl_notes)
            .helps(__ctl_helps)
            .causes(__ctl_causes)
            #(#field_chains)*
            .finish()
    }
}

fn emit_container_chains(container: &ContainerSpec) -> TokenStream {
    let severity_chain = container.severity.as_ref().map(|sev| {
        let expr = match sev {
            SeverityExpr::Static(StaticSeverity::Error) => {
                quote!(::ctl_core::diagnostic::Severity::Error)
            }
            SeverityExpr::Static(StaticSeverity::Warning) => {
                quote!(::ctl_core::diagnostic::Severity::Warning)
            }
            SeverityExpr::Static(StaticSeverity::Note) => {
                quote!(::ctl_core::diagnostic::Severity::Note)
            }
            SeverityExpr::Static(StaticSeverity::Help) => {
                quote!(::ctl_core::diagnostic::Severity::Help)
            }
            SeverityExpr::Dynamic(expr) => quote!(#expr),
        };
        quote!(.severity(#expr))
    });
    let exit_chain = container.exit_code.as_ref().map(|exit| match exit {
        ExitCodeExpr::Literal { raw, span } => {
            quote_spanned!(*span => .exit_code(const { ::ctl_core::__dsl::diagnostic::assert_non_zero_exit(#raw) }))
        }
        ExitCodeExpr::Dynamic(expr) => quote!(.exit_code(#expr)),
    });
    let url_chain = container.url.as_ref().map(|url| match url {
        UrlExpr::Literal(lit) => {
            let span = lit.span();
            quote_spanned!(span => .url({
                const { ::ctl_core::document::Link::assert_valid_url(#lit); }
                #lit
            }))
        }
        UrlExpr::Dynamic(expr) => quote!(.url(#expr)),
    });
    quote!(#severity_chain #exit_chain #url_chain)
}

fn emit_field_chains(bindings: &[FieldBinding]) -> Vec<TokenStream> {
    let mut span_idx = 0usize;
    bindings
        .iter()
        .filter_map(|binding| {
            let local = &binding.local;
            let role = binding.role.as_ref()?;
            let chain = match role {
                FieldRole::SourceText => quote!(.sources(#local)),
                FieldRole::Span { role, label: _ } => {
                    let idx = span_idx;
                    span_idx += 1;
                    let role_tok = match role {
                        Some(SpanRoleOverride::Primary) => {
                            quote!(::core::option::Option::Some(
                                ::ctl_core::diagnostic::SpanRole::Primary
                            ))
                        }
                        Some(SpanRoleOverride::Secondary) => {
                            quote!(::core::option::Option::Some(
                                ::ctl_core::diagnostic::SpanRole::Secondary
                            ))
                        }
                        None => quote!(::core::option::Option::None),
                    };
                    quote!(.spans(
                        #local,
                        #role_tok,
                        __ctl_span_labels
                            .get(#idx)
                            .and_then(::core::option::Option::as_ref),
                    ))
                }
                FieldRole::Note => quote!(.notes(#local)),
                FieldRole::Help => quote!(.helps(#local)),
                FieldRole::Cause => quote!(.causes(#local)),
                FieldRole::ErrorSource => quote!(.error_source(&#local)),
                FieldRole::Url => quote!(.url(#local)),
                FieldRole::Code => quote!(.code(#local)),
                FieldRole::Severity => quote!(.severity(#local)),
                FieldRole::ExitCode => quote!(.exit_code(#local)),
            };
            Some(chain)
        })
        .collect()
}
