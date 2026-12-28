//! The argument a Clap error is about, read from the error's context.

use clap::{
    Arg,
    error::{ContextKind, ContextValue, ErrorKind},
};

/// The argument a Clap error names, and whether the fault is its value.
#[derive(Debug)]
pub(super) struct Blamed<'a> {
    /// The document's argument that the error names.
    pub(super) arg: &'a Arg,
    /// The error is about the argument's value (`InvalidValue` or
    /// `ValueValidation`), not about the argument being there.
    pub(super) on_input: bool,
}

/// The arguments among `supplied` that `error` names under `kind`, matched
/// by the display form of the argument, which Clap writes into the context.
///
/// `supplied` must hold the arguments of a built command: Clap writes the
/// display form of a built argument, and a declared one can read differently.
fn named<'a>(error: &clap::Error, kind: ContextKind, supplied: &[&'a Arg]) -> Vec<&'a Arg> {
    let shown: Vec<&str> = match error.get(kind) {
        Some(ContextValue::String(shown)) => vec![shown.as_str()],
        Some(ContextValue::Strings(shown)) => shown.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    supplied
        .iter()
        .copied()
        .filter(|arg| shown.contains(&arg.to_string().as_str()))
        .collect()
}

/// Clap's message for `error`: its first paragraph, which names the argument
/// and what is wrong, without the `error: ` prefix, the usage and the hints
/// that follow.
pub(super) fn message(error: &clap::Error) -> String {
    let rendered = error.to_string();
    let trimmed = rendered.trim();
    let first = trimmed
        .as_bytes()
        .windows(2)
        .position(|pair| matches!(pair, [b'\n', b'\n']))
        .and_then(|end| trimmed.get(..end))
        .unwrap_or(trimmed);
    first.trim_start_matches("error: ").to_owned()
}

/// The first of `supplied` that `error` names as its invalid argument, or
/// else as the prior argument it conflicts with.
pub(super) fn blamed<'a>(error: &clap::Error, supplied: &[&'a Arg]) -> Option<Blamed<'a>> {
    let on_input = matches!(
        error.kind(),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation
    );
    [ContextKind::InvalidArg, ContextKind::PriorArg]
        .into_iter()
        .find_map(|kind| named(error, kind, supplied).into_iter().next())
        .map(|arg| Blamed { arg, on_input })
}

#[cfg(test)]
mod tests;
