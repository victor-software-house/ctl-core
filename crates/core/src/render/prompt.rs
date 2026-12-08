//! Modular, feature-gated interactive terminal prompts and multi-step forms.
//!
//! Prompts share the workspace's [`Theme`](crate::Theme),
//! [`Document`](crate::Document) renderer, [`NoteBox`](ctl_layout::NoteBox)
//! rail cards, and [`LiveRegion`](ctl_term::LiveRegion) redraws without pulling
//! banned terminal dependencies or changing non-prompt binary sizes.
//!
//! Enable only the features a CLI needs:
//!
//! - `prompt-core`: [`PromptSession`], [`PromptTheme`], [`PromptGlyphs`],
//!   [`PromptOptions`], [`PromptError`], and the open [`Widget`] trait.
//! - `prompt-select`: single-choice (`Select`) and multi-choice (`MultiSelect`)
//!   prompts.
//! - `prompt-input`: confirmation (`Confirm`), line editing (`Input`), and
//!   masked secret (`Password`) prompts.
//! - `prompt-form`: declarative multi-step `Form` runner with conditional steps
//!   and `Shift+Tab` back navigation.
//! - `prompt`: enables all of the above.

#[cfg(feature = "prompt-input")]
mod confirm;
mod error;
#[cfg(feature = "prompt-form")]
mod form;
mod glyphs;
#[cfg(feature = "prompt-input")]
mod input;
#[cfg(feature = "prompt-select")]
mod multiselect;
mod options;
#[cfg(feature = "prompt-input")]
mod password;
#[cfg(feature = "prompt-select")]
mod select;
mod session;
mod theme;
mod widget;

#[cfg(feature = "prompt-input")]
pub use confirm::Confirm;
pub use ctl_term::CursorPosition;
pub use error::PromptError;
#[cfg(feature = "prompt-form")]
pub use form::{Form, StepMeta, StepNav};
pub use glyphs::PromptGlyphs;
#[cfg(feature = "prompt-input")]
pub use input::Input;
#[cfg(feature = "prompt-select")]
pub use multiselect::MultiSelect;
pub use options::{DEFAULT_MAX_VISIBLE, HintVisibility, PromptOptions};
#[cfg(feature = "prompt-input")]
pub use password::Password;
#[cfg(feature = "prompt-select")]
pub use select::{Choice, Select};
pub use session::PromptSession;
pub use theme::PromptTheme;
pub use widget::{
    FrameContext, NavigationMode, RailTone, StepOutcome, ValueTone, Widget, WidgetStep,
};
