//! Compile-time declarative catalog of built-in `ctl-core` diagnostic metadata
//! loaded from `src/assets/errors.toml` via `#[derive(bok::Defaults)]`.

use std::num::NonZeroU8;

use bok::{Defaults, Getter};

use super::model::Severity;

/// One built-in diagnostic catalog entry compiled from
/// `src/assets/errors.toml`.
#[derive(Clone, Debug, Eq, PartialEq, Getter, Defaults)]
#[bok(defaults(
    file = "src/assets/errors.toml",
    preset(section = "input_parse"),
    preset(section = "input_validate"),
    preset(section = "input_io"),
    preset(section = "usage_parse"),
    preset(section = "command_failed", default),
))]
pub struct BuiltinError {
    /// Stable dot-namespaced diagnostic code.
    code: String,
    /// Severity string (`error`, `warning`, `note`, `help`).
    severity: String,
    /// Default process exit code.
    #[bok(getter(copy))]
    exit_code: u8,
    /// Default short lowercase summary title.
    title: String,
    /// Default recovery help footer.
    help: String,
    /// Documentation URL for this diagnostic code.
    docs_url: String,
}

impl BuiltinError {
    /// Look up a built-in diagnostic entry by its stable machine `code`.
    #[must_use]
    pub fn by_code(code: &str) -> Option<Self> {
        match code {
            "ctl.input.parse" => Some(Self::input_parse()),
            "ctl.input.validate" => Some(Self::input_validate()),
            "ctl.input.io" => Some(Self::input_io()),
            "ctl.usage.parse" => Some(Self::usage_parse()),
            "ctl.command.failed" => Some(Self::command_failed()),
            _ => None,
        }
    }

    /// Parsed [`Severity`] of this catalog entry, defaulting to
    /// [`Severity::Error`].
    #[must_use]
    pub fn parsed_severity(&self) -> Severity {
        self.severity.parse().unwrap_or(Severity::Error)
    }

    /// Parsed non-zero exit code, defaulting to `1`.
    #[must_use]
    pub fn parsed_exit_code(&self) -> NonZeroU8 {
        NonZeroU8::new(self.exit_code).unwrap_or(NonZeroU8::MIN)
    }
}
