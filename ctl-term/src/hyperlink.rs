//! Whether a stream shows OSC 8 hyperlinks, and the sequence that writes one.

use crate::terminal::Lookup;

/// The start of the OSC 8 sequence that opens a hyperlink: `ESC ] 8 ; ;`. The
/// URL follows, then [`STRING_TERMINATOR`].
pub(crate) const LINK_OPEN: &str = "\u{1b}]8;;";

/// ST, which ends an OSC sequence: `ESC \`.
pub(crate) const STRING_TERMINATOR: &str = "\u{1b}\\";

/// The OSC 8 sequence that closes a hyperlink: no parameters and no URI,
/// ended by ST.
pub(crate) const LINK_CLOSE: &str = "\u{1b}]8;;\u{1b}\\";

/// Whether the [`Encoder`](crate::Encoder) writes the links of the spans it
/// encodes.
///
/// Links are escape sequences, so the encoder writes them only where it
/// writes colour. [`Terminal::hyperlinks`](crate::Terminal::hyperlinks) says
/// whether a stream shows them.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Hyperlinks {
    /// Write the text of a linked span and no link.
    #[default]
    Off,
    /// Write the link of a linked span around its text, as OSC 8 sequences.
    On,
}

impl From<bool> for Hyperlinks {
    /// `true` is [`On`](Self::On), as [`Terminal::hyperlinks`] reports it.
    ///
    /// [`Terminal::hyperlinks`]: crate::Terminal::hyperlinks
    fn from(shown: bool) -> Self {
        if shown { Self::On } else { Self::Off }
    }
}

/// The `TERM_PROGRAM` values of terminals that show OSC 8 links.
const TERM_PROGRAMS: [&str; 5] = ["iTerm.app", "WezTerm", "vscode", "ghostty", "rex"];

/// The `TERM` values of terminals that show OSC 8 links.
const TERMS: [&str; 3] = ["xterm-kitty", "xterm-ghostty", "xterm-rex"];

/// The first `VTE_VERSION` that shows OSC 8 links: VTE 0.50.0, which the
/// variable writes as 5000.
const FIRST_VTE_VERSION: u32 = 5000;

/// The decision for one stream: links are on only where `color` is on, and then
/// `FORCE_HYPERLINK` decides when it is set, and the allow-list otherwise.
pub(crate) fn shown(color: bool, env: &Lookup<'_>) -> bool {
    if !color {
        return false;
    }
    match env.get("FORCE_HYPERLINK") {
        Some(value) => value != "0" && value != "false",
        None => allow_listed(env),
    }
}

fn allow_listed(env: &Lookup<'_>) -> bool {
    env.get("TERM_PROGRAM")
        .is_some_and(|program| TERM_PROGRAMS.contains(&program.as_str()))
        || env
            .get("TERM")
            .is_some_and(|term| TERMS.contains(&term.as_str()))
        || env
            .get("VTE_VERSION")
            .and_then(|version| version.parse::<u32>().ok())
            .is_some_and(|version| version >= FIRST_VTE_VERSION)
        || env.get("WT_SESSION").is_some()
}
