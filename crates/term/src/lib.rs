//! Terminal output for CLIs. It decides whether to write colour and at what
//! depth, how wide the output is, and where an escape sequence is written.
//!
//! The crate works on the plain lines [`ctl_text`] produces, which it
//! re-exports. A [`Terminal`] states what is known about one output stream. An
//! [`Encoder`] turns lines into bytes, adding the styling after layout. A
//! [`Console`] puts the two together: it renders any
//! [`Renderable`](ctl_text::Renderable) at the width of its stream and writes
//! it.
//!
//! ## Quick start
//!
//! Decide once for a stream, then print. `from_probe` takes the stream's
//! facts and an environment lookup, so this example needs no terminal; a
//! program calls `Console::from_process` instead and passes
//! [`ColorMode::Auto`].
//!
//! ```
//! use std::collections::HashMap;
//!
//! use ctl_term::ctl_text::anstyle::AnsiColor;
//! use ctl_term::ctl_text::{Style, Text};
//! use ctl_term::{ColorMode, Console, DetectOptions, Probe, Stream, Terminal};
//!
//! let variables = HashMap::from([("FORCE_COLOR", "3")]);
//! let env = |name: &str| variables.get(name).map(|value| (*value).to_owned());
//! let terminal = Terminal::from_probe(
//!     Probe::Redirected,
//!     ColorMode::Auto,
//!     DetectOptions::new(),
//!     &env,
//! );
//! let console = Console::new(Stream::Stdout, terminal);
//!
//! let red = Style::new().fg_color(Some(AnsiColor::Red.into()));
//! let text = Text::styled("failed", red);
//! assert_eq!(console.render(&text), "\u{1b}[31mfailed\u{1b}[0m\n");
//! ```
//!
//! ## Colour
//!
//! [`ColorMode::Always`] writes colour and [`ColorMode::Never`] writes none,
//! whatever `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, `FORCE_COLOR`, and
//! `TERM=dumb` hold. They still read the variables that set the depth and the
//! width, `COLORTERM`, `TERM`, `FORCE_COLOR`, and `COLUMNS`. Under
//! [`ColorMode::Auto`] these rules apply in order, and the first that matches
//! wins:
//!
//! 1. `NO_COLOR` set and non-empty: no colour.
//! 2. `CLICOLOR_FORCE` set, non-empty, and not `0`: colour.
//! 3. `FORCE_COLOR` set, non-empty, and not `0` or `false`: colour.
//! 4. `CLICOLOR=0`: no colour.
//! 5. `TERM=dumb`: no colour.
//! 6. Otherwise colour only when the stream is a terminal.
//!
//! `FORCE_COLOR=0` and `FORCE_COLOR=false` are neutral: they neither force
//! colour nor turn it off, so rules 4 to 6 still apply. When the crate reads
//! the process environment, a value that is not valid UTF-8 counts as set, so
//! such a `NO_COLOR` still turns colour off.
//!
//! When colour is on, the depth is 24-bit when `COLORTERM` is `truecolor` or
//! `24bit` or `FORCE_COLOR=3`. It is 256 colours when `TERM` contains
//! `256color` or `FORCE_COLOR=2`, and 16 colours otherwise.
//! [`Terminal::at_depth`] overrides it.
//!
//! The [`Encoder`] converts every colour to the nearest colour at that depth.
//! A 24-bit colour on a 16-colour terminal prints as the nearest named
//! colour, and an underline colour is dropped at 16 colours.
//!
//! ## Hyperlinks
//!
//! A span that points to a [`Link`](ctl_text::Link) is written as an OSC 8
//! hyperlink, but only where the stream shows one. [`Terminal::hyperlinks`]
//! decides per stream, and these rules apply in order:
//!
//! 1. Colour off: no links. A pipe with no colour, or `--color never`, never
//!    carries an OSC 8 sequence, so captured output stays clean.
//! 2. `FORCE_HYPERLINK` set, non-empty, and not `0` or `false`: links.
//! 3. `FORCE_HYPERLINK` `0` or `false`: no links.
//! 4. Otherwise links when the terminal is on the allow-list below.
//!
//! The allow-list lists terminals that show OSC 8 links, from
//! [the adoption list][adoption] and [the specification][osc8], and names each
//! by the variable it sets. A terminal that is not on it shows links through
//! `FORCE_HYPERLINK=1`.
//!
//! | Variable | Value | Terminal |
//! |:--|:--|:--|
//! | `TERM_PROGRAM` | `iTerm.app` | iTerm2 3.1 and later |
//! | `TERM_PROGRAM` | `WezTerm` | `WezTerm` |
//! | `TERM_PROGRAM` | `vscode` | the terminal of VS Code 1.72 and later |
//! | `TERM_PROGRAM` | `ghostty` | Ghostty |
//! | `TERM_PROGRAM` | `rex` | Rex |
//! | `TERM` | `xterm-kitty` | kitty 0.19 and later |
//! | `TERM` | `xterm-ghostty` | Ghostty |
//! | `TERM` | `xterm-rex` | Rex |
//! | `VTE_VERSION` | 5000 or more | VTE 0.50 and later, which GNOME Terminal uses |
//! | `WT_SESSION` | set and non-empty | Windows Terminal |
//!
//! The variable names come from [`supports-hyperlinks`][supports] 3.2.0, and
//! the versions from the adoption list. The `rex` and `xterm-rex` values name
//! Rex, whose [settings reference][rex] describes its OSC 8 links under
//! Settings > Terminal > Links. The `ghostty` and `xterm-ghostty` values name
//! Ghostty, whose [OSC 8 page][ghostty] describes them. `tmux` and `screen`
//! swallow OSC 8 unless set up for it, and neither is on the list.
//!
//! The encoder writes `ESC ] 8 ; ; URL ESC \` before a linked span and
//! `ESC ] 8 ; ; ESC \` after it, and closes an open link at the end of every
//! line. The URL holds only printable ASCII, as the specification asks, and a
//! link is at most 2083 bytes, the limit of VTE and iTerm2.
//!
//! [adoption]: https://github.com/Alhadis/OSC8-Adoption/blob/fc83301fa58fd68b922d7b294cbc89f6195f4dc4/README.md
//! [osc8]: https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda/5965d6de1b609d8be0ff57b5ad9d4fe172500cf7
//! [supports]: https://docs.rs/crate/supports-hyperlinks/3.2.0/source/src/lib.rs
//! [rex]: https://www.superlogical.com/rex/docs/reference/mac-settings#links
//! [ghostty]: https://ghostty.org/docs/vt/osc/8
//!
//! ## Width
//!
//! Widths count terminal cells: a column is one terminal cell. A width takes
//! the first of these that applies:
//!
//! 1. An explicit width, which is exact.
//! 2. The window of the stream being written.
//! 3. `COLUMNS`, when it holds a number from 1 to 65535.
//! 4. The fallback of [`DEFAULT_FALLBACK_WIDTH`], 80.
//!
//! A detected width loses a column buffer of [`DEFAULT_COLUMN_BUFFER`], 2
//! cells, and never drops below [`DEFAULT_MINIMUM_WIDTH`], 20, unless the
//! window itself is narrower. A width is at least 1.
//!
//! The buffer reads no variable until [`DetectOptions::column_buffer_envs`]
//! names some. [`DetectOptions`] overrides each of these and can turn each
//! off.
//!
//! ## A closed pipe
//!
//! When the reader closes the stream, as `head` does, a write fails with
//! [`Error::BrokenPipe`], which is a variant of its own. This crate reports
//! it and leaves the exit code to the caller. A caller that returns
//! [`std::io::Result`] converts [`Error`] with `From`, and a closed pipe stays
//! [`std::io::ErrorKind::BrokenPipe`].
//!
//! ## Platforms
//!
//! The crate supports and tests Unix only. Windows is not supported: the crate
//! does not turn on virtual-terminal mode. On other targets the crate builds
//! but reports no window width.
//!
//! ## Cargo features
//!
//! - `detect`, on by default, asks the operating system about a stream. It adds
//!   `Probe::of`, `Terminal::detect`, the `from_process` constructors, and
//!   `Console::print`, and brings in `terminal_size`. Without it the crate
//!   holds the [`Encoder`], the colour conversion, and
//!   [`Terminal::from_probe`], which need no terminal.
//! - `live`, off by default, adds `LiveRegion` and `RedrawMode` for
//!   cursor-managed redraws built on [`Encoder`] with no extra dependencies.
//! - `raw-input`, off by default, adds `RawGuard`, `RawStdin`, `Key`,
//!   `KeyReader`, and `EscapeProbe` for safe Unix raw terminal input via
//!   `rustix`.
#![cfg_attr(docsrs, feature(doc_cfg))]

mod color;
mod console;
mod encode;
#[cfg(feature = "raw-input")]
mod input;
#[cfg(feature = "live")]
mod live;
mod stream;
mod terminal;

pub use color::{ColorDepth, ColorMode};
pub use console::{Console, Error};
#[doc(no_inline)]
pub use ctl_text;
pub use encode::hyperlink::Hyperlinks;
pub use encode::palette::{ansi256_to_ansi16, rgb_to_ansi16, rgb_to_ansi256};
pub use encode::{Encoder, RESET};
#[cfg(feature = "raw-input")]
pub use input::{DEFAULT_ESCAPE_TIMEOUT, EscapeProbe, Key, KeyReader, RawGuard, RawStdin};
#[cfg(feature = "live")]
pub use live::{CursorPosition, LiveRegion, RedrawMode, TerminalGuard};
#[cfg(all(feature = "detect", feature = "live"))]
pub use stream::window_size;
pub use stream::{Probe, Stream};
pub use terminal::{
    DEFAULT_COLUMN_BUFFER, DEFAULT_FALLBACK_WIDTH, DEFAULT_MINIMUM_WIDTH, DetectOptions, Terminal,
};

/// The README's examples, compiled and run as doctests.
#[doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]
#[cfg(doctest)]
pub struct ReadmeDoctests;
