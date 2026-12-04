//! Declared-input hooks on [`App`].

use super::App;
use crate::input::{self, Limits};

impl<C> App<C> {
    /// Set the process-wide default input limits as soon as it is called, not
    /// when the `App` runs. The limits of a single call win over them, and so
    /// does a repository's `.config/input.<ext>`.
    #[must_use]
    pub fn input_limits(self, limits: Limits) -> Self {
        input::set_default_limits(limits);
        self
    }

    /// Set the process-wide input formats as soon as it is called, not when
    /// the `App` runs, so `Input::open` in a handler reads the extensions
    /// `formats` names and no others. A CLI adds its own format with
    /// `Formats::builtin().add(&FORMAT)`.
    #[must_use]
    pub fn input_formats(self, formats: input::Formats) -> Self {
        input::set_default_formats(formats);
        self
    }
}
