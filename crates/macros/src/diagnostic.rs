//! `#[derive(Diagnostic)]` procedural macro backed by `syn 3` and the shared
//! `text!` inline semantic DSL.

mod emit;
mod parse;

use proc_macro2::TokenStream;
use syn::{DeriveInput, Error};

use self::{emit::emit, parse::parse_body};

/// Expand `#[derive(Diagnostic)]` into `IntoDiagnostic`, `From<Self> for
/// Diagnostic`, and `From<Self> for DiagnosticError` implementations.
pub(crate) fn expand(input: TokenStream) -> TokenStream {
    syn::parse2::<DeriveInput>(input)
        .and_then(
            |DeriveInput {
                 attrs,
                 vis: _,
                 ident,
                 generics,
                 data,
             }| {
                let body = parse_body(&attrs, &ident, data)?;
                Ok(emit(&ident, &generics, &body))
            },
        )
        .unwrap_or_else(Error::into_compile_error)
}
