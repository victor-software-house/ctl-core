//! Interactive prompt widgets and multi-step form runner.

#[cfg(feature = "prompt-input")]
pub(super) mod confirm;
#[cfg(feature = "prompt-form")]
pub(super) mod form;
#[cfg(feature = "prompt-input")]
pub(super) mod input;
#[cfg(feature = "prompt-select")]
pub(super) mod multiselect;
#[cfg(feature = "prompt-input")]
pub(super) mod password;
#[cfg(feature = "prompt-select")]
pub(super) mod select;
