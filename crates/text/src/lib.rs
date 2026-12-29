//! Styled text for terminals: spans that are safe to print, widths counted in
//! cells, and lines wrapped or cut to fit.
//!
//! Use it to lay out text before anything is written to a terminal. It has no
//! dependency on a terminal, a colour mode, or an output stream, so the same
//! layout can be tested as plain strings.
//!
//! Layout works on plain data. A [`Span`] is text in a [`Style`].
//! A [`Line`] is a list of spans, and [`Text`] is a list of lines that wraps
//! to a width. No escape sequence exists in any of them. Whatever writes the
//! lines to a terminal adds the styling after layout, so nothing here strips
//! or repairs one.
//!
//! A span can point to a [`Link`], a validated `http`, `https`, or `file` URL.
//! The link is no text and adds no width, and wrapping or cutting a span keeps
//! it on every fragment. The encoder in `ctl-term` writes it as an OSC 8
//! hyperlink where the terminal shows one.
//!
//! The main types are [`Text`] for content and [`Overflow`] for what to do with
//! a line that is too wide. [`Renderable`], [`Context`], and [`Measurement`]
//! let a widget measure itself and draw at a width. The functions
//! [`text_width`], [`cluster_width`], and [`prefix_len`] count cells, and
//! [`overlay`] combines two styles.
//!
//! ## Quick start
//!
//! Put text in a [`Text`], pick an [`Overflow`] policy, and render it at a
//! width. The default policy keeps each word whole, so a long address keeps a
//! line of its own and runs past the width instead of breaking:
//!
//! ```rust
//! use ctl_text::{Context, Renderable, Style, Text, anstyle::AnsiColor};
//!
//! let green = Style::new().fg_color(Some(AnsiColor::Green.into()));
//! let text = Text::styled("see example.test/releases/tag/pkg@1.2.3/notes", green);
//!
//! let lines = text.render(&Context::new(30));
//! assert_eq!(lines[0].to_string(), "see");
//! assert_eq!(
//!     lines[1].to_string(),
//!     "example.test/releases/tag/pkg@1.2.3/notes"
//! );
//! ```
//!
//! ## Safe by construction
//!
//! Text from outside the program, such as a commit subject, can hold an
//! escape sequence that moves the cursor. It can also hold a directional
//! override that reorders the line. [`Span::new`] and [`Text`] remove every
//! character that [`unsafe_chars::is_unsafe`] refuses, so a widget built on
//! them cannot pass one on.
//!
//! A line break, such as a carriage return, becomes a space inside a span,
//! since a span is one line. Inside a text it becomes a newline. Either way
//! the words around it stay apart. [`unsafe_chars::strip_unsafe`] applies the
//! same rule to a string that goes to a terminal as it is.
//!
//! ## Widths
//!
//! [`text_width`] counts terminal cells per extended grapheme cluster, so a
//! family emoji is 2 cells and `日本` is 4. The cluster boundaries and the
//! widths come from two Unicode data sets, whose versions
//! [`UNICODE_VERSIONS`] states.
//!
//! The width of a string is that sum, not the width one data set gives the
//! whole string. So two letters that a font joins into one glyph still count
//! 1 cell each.
//!
//! ## Writing a widget
//!
//! A widget implements [`Renderable`]. It reports how narrow and how wide it
//! can be, then draws itself at the width it is given. A container does the
//! same over its children.
//!
//! ```rust
//! use ctl_text::{Context, Line, Measurement, Renderable, Span, Style, anstyle::Effects};
//!
//! /// A bar of up to 12 cells, filled in proportion to `done / total`.
//! struct Meter {
//!     done: u16,
//!     total: u16,
//! }
//!
//! impl Renderable for Meter {
//!     fn measure(&self, _: &Context) -> Measurement {
//!         Measurement::exact(12)
//!     }
//!
//!     fn render(&self, context: &Context) -> Vec<Line> {
//!         let cells = context.width().min(12);
//!         let share = u32::from(cells) * u32::from(self.done.min(self.total))
//!             / u32::from(self.total.max(1));
//!         let filled = u16::try_from(share).unwrap_or(cells);
//!         let bar = "█".repeat(filled.into());
//!         vec![Line::from(Span::new(
//!             bar,
//!             Style::new().effects(Effects::BOLD),
//!         ))]
//!     }
//! }
//!
//! let meter = Meter { done: 3, total: 4 };
//! assert_eq!(meter.measure(&Context::new(80)), Measurement::exact(12));
//! assert_eq!(meter.render(&Context::new(80))[0].to_string(), "█████████");
//! ```
//!
//! ## Cargo features
//!
//! - `styled` (default): styled spans, terminal cell width measurement,
//!   unsafe-character stripping, and line wrapping. Disable default features
//!   for zero-dependency string and URL utilities such as [`StrExt`],
//!   [`normalize_host`], and [`redact_userinfo`].
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(
    not(feature = "styled"),
    doc = "",
    doc = "[`Span`]: crate#cargo-features",
    doc = "[`Span::new`]: crate#cargo-features",
    doc = "[`Style`]: crate#cargo-features",
    doc = "[`Line`]: crate#cargo-features",
    doc = "[`Text`]: crate#cargo-features",
    doc = "[`Link`]: crate#cargo-features",
    doc = "[`Overflow`]: crate#cargo-features",
    doc = "[`Renderable`]: crate#cargo-features",
    doc = "[`Context`]: crate#cargo-features",
    doc = "[`Measurement`]: crate#cargo-features",
    doc = "[`text_width`]: crate#cargo-features",
    doc = "[`cluster_width`]: crate#cargo-features",
    doc = "[`prefix_len`]: crate#cargo-features",
    doc = "[`overlay`]: crate#cargo-features",
    doc = "[`UNICODE_VERSIONS`]: crate#cargo-features",
    doc = "[`unsafe_chars::is_unsafe`]: crate#cargo-features",
    doc = "[`unsafe_chars::strip_unsafe`]: crate#cargo-features"
)]

#[cfg(feature = "styled")]
mod cells;
pub mod config_line;
#[cfg(feature = "styled")]
mod protocol;
#[cfg(feature = "styled")]
mod sanitize;
mod str_ext;
#[cfg(feature = "styled")]
mod text;
#[cfg(feature = "styled")]
pub mod unsafe_chars;
mod url;
#[cfg(feature = "styled")]
mod wrap;

#[cfg(feature = "styled")]
#[doc(no_inline)]
pub use anstyle;
#[cfg(feature = "styled")]
#[doc(no_inline)]
pub use anstyle::Style;
#[cfg(feature = "styled")]
pub use cells::{
    TAB_WIDTH, UNICODE_VERSIONS, UnicodeVersion, UnicodeVersions, cluster_width, prefix_len,
    text_width,
};
#[cfg(feature = "styled")]
pub use protocol::{BoxChars, Context, Measurement, Renderable};
pub use str_ext::StrExt;
#[cfg(feature = "styled")]
pub use text::Text;
#[cfg(feature = "styled")]
pub use text::line::Line;
#[cfg(feature = "styled")]
pub use text::link::{Link, LinkError, MAX_LINK_LEN};
#[cfg(feature = "styled")]
pub use text::span::Span;
#[cfg(feature = "styled")]
pub use text::style::overlay;
pub use url::{normalize_host, redact_userinfo};
#[cfg(feature = "styled")]
pub use wrap::{
    ELLIPSIS, Overflow,
    profile::{WrapMetrics, WrapProfile},
};

/// The README's examples, compiled and run as doctests.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
#[cfg(feature = "styled")]
pub struct ReadmeDoctests;
