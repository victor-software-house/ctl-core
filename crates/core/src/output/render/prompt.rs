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

#[cfg(any(
    feature = "prompt-input",
    feature = "prompt-select",
    feature = "prompt-form"
))]
mod controls;
mod error;
mod glyphs;
mod options;
mod session;
mod theme;
mod widget;

#[cfg(feature = "prompt-input")]
pub use controls::confirm::Confirm;
#[cfg(feature = "prompt-form")]
pub use controls::form::{Form, StepMeta, StepNav};
#[cfg(feature = "prompt-input")]
pub use controls::input::Input;
#[cfg(feature = "prompt-select")]
pub use controls::multiselect::MultiSelect;
#[cfg(feature = "prompt-input")]
pub use controls::password::Password;
#[cfg(feature = "prompt-select")]
pub use controls::select::{Choice, Select};
pub use ctl_term::CursorPosition;
pub use error::PromptError;
pub use glyphs::PromptGlyphs;
pub use options::{DEFAULT_MAX_VISIBLE, HintVisibility, PromptOptions};
pub use session::PromptSession;
pub use theme::PromptTheme;
pub use widget::{
    FrameContext, NavigationMode, RailTone, StepOutcome, ValueTone, Widget, WidgetStep,
};
