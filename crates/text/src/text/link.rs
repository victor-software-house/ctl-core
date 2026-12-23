//! The target of a hyperlink.

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use crate::unsafe_chars::is_unsafe;

/// The longest link, in bytes.
///
/// VTE and iTerm2 refuse a longer URI, and no limit is set by the OSC 8
/// specification itself. A link over the cap would be dropped by those
/// terminals, so [`Link::new`] refuses it instead.
pub const MAX_LINK_LEN: usize = 2083;

/// The digits of a percent-encoded byte, in upper case as RFC 3986 prefers.
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// The schemes a [`Link`] may have.
const SCHEMES: [&str; 3] = ["http", "https", "file"];

/// Why a [`Link`] was refused.
///
/// The enum is `#[non_exhaustive]`: a `match` needs a wildcard arm.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum LinkError {
    /// The link is not `http://`, `https://`, or `file://` followed by
    /// something.
    Scheme,
    /// The link holds a character that
    /// [`is_unsafe`] refuses. Such a
    /// character could end the hyperlink sequence early and write an escape
    /// sequence of its own.
    Unsafe(char),
    /// The link holds a character outside printable ASCII, which a space is
    /// too. The caller percent-encodes it first, as the OSC 8 specification
    /// asks.
    Unencoded(char),
    /// The link is longer than [`MAX_LINK_LEN`] bytes.
    TooLong {
        /// The length of the refused link, in bytes.
        length: usize,
    },
    /// [`Link::file`] was given a path that is not absolute. It would need
    /// the current directory, which this crate never reads.
    RelativePath,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheme => f.write_str("link is not an http, https, or file URL"),
            Self::Unsafe(character) => {
                write!(f, "link holds the unsafe character {character:?}")
            }
            Self::Unencoded(character) => {
                write!(f, "link holds {character:?}, which must be percent-encoded")
            }
            Self::TooLong { length } => write!(
                f,
                "link is {length} bytes, over the {MAX_LINK_LEN} byte limit"
            ),
            Self::RelativePath => f.write_str("file link needs an absolute path"),
        }
    }
}

impl Error for LinkError {}

/// A validated URL that a [`Span`](crate::Span) points to.
///
/// A link is `http`, `https`, or `file`, at most [`MAX_LINK_LEN`] bytes
/// long, and printable ASCII only, so it cannot end the escape sequence that
/// carries it. A link is no text: it adds no width, and wrapping or cutting
/// the span keeps it on every fragment.
///
/// ```
/// use ctl_text::Link;
///
/// let link = Link::new("https://example.test/releases/tag/pkg@1.2.3")?;
/// assert_eq!(link.as_str(), "https://example.test/releases/tag/pkg@1.2.3");
/// assert!(Link::new("javascript:alert(1)").is_err());
///
/// let file = Link::file("/var/log/my report.txt")?;
/// assert_eq!(file.as_str(), "file:///var/log/my%20report.txt");
/// # Ok::<(), ctl_text::LinkError>(())
/// ```
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Link {
    url: Arc<str>,
}

impl Link {
    /// `url` as a link.
    ///
    /// The scheme is compared without regard to case.
    ///
    /// # Errors
    ///
    /// [`LinkError::TooLong`] over [`MAX_LINK_LEN`] bytes,
    /// [`LinkError::Scheme`] for another scheme or an empty rest,
    /// [`LinkError::Unsafe`] for a character
    /// [`is_unsafe`] refuses, and
    /// [`LinkError::Unencoded`] for any other character outside printable
    /// ASCII.
    pub fn new(url: impl AsRef<str>) -> Result<Self, LinkError> {
        let url = url.as_ref();
        if url.len() > MAX_LINK_LEN {
            return Err(LinkError::TooLong { length: url.len() });
        }
        if !has_scheme(url) {
            return Err(LinkError::Scheme);
        }
        if let Some(character) = url.chars().find(|character| is_unsafe(*character)) {
            return Err(LinkError::Unsafe(character));
        }
        if let Some(character) = url.chars().find(|character| !character.is_ascii_graphic()) {
            return Err(LinkError::Unencoded(character));
        }
        Ok(Self { url: url.into() })
    }

    /// A `file://` link to the absolute `path`, with an empty host.
    ///
    /// Every byte of the path except `/` and the unreserved characters of
    /// RFC 3986 (`A-Z a-z 0-9 - . _ ~`) is percent-encoded, so a space or a
    /// non-ASCII name stays one link. The path is read as the bytes the
    /// operating system stores, so a Unix name that is not UTF-8 encodes
    /// byte for byte.
    ///
    /// The link is built from a Unix path, because the workspace supports
    /// Unix only. A Windows form, with its drive letter and separators, comes
    /// with Windows support.
    ///
    /// # Errors
    ///
    /// [`LinkError::RelativePath`] when `path` is not absolute,
    /// [`LinkError::TooLong`] when the link would pass [`MAX_LINK_LEN`].
    pub fn file(path: impl AsRef<Path>) -> Result<Self, LinkError> {
        let path = path.as_ref();
        if !path.is_absolute() {
            return Err(LinkError::RelativePath);
        }
        let mut url = String::from("file://");
        for byte in path.as_os_str().as_encoded_bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') {
                url.push(char::from(*byte));
            } else {
                url.push('%');
                url.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
                url.push(char::from(HEX_DIGITS[usize::from(byte & 0xf)]));
            }
        }
        Self::new(url)
    }

    /// Validate a static URL literal under the same rules as [`Self::new`],
    /// suitable for `const { ... }` evaluation.
    ///
    /// # Panics
    ///
    /// Fails compilation in a `const` context (or panics at run time) when
    /// `url` exceeds [`MAX_LINK_LEN`] bytes, lacks an `http://`, `https://`,
    /// or `file://` scheme followed by content, or contains a non-graphic or
    /// unsafe character.
    pub const fn assert_valid_url(url: &str) {
        let bytes = url.as_bytes();
        assert!(
            bytes.len() <= MAX_LINK_LEN,
            "link exceeds maximum 2083 bytes"
        );
        assert!(
            has_scheme_const(bytes),
            "link must start with http://, https://, or file:// followed by content"
        );
        let mut index = 0;
        while index < bytes.len() {
            assert!(
                bytes[index].is_ascii_graphic(),
                "link must contain printable non-whitespace ASCII only"
            );
            index += 1;
        }
    }

    /// Construct a [`Link`] from a statically validated URL literal.
    ///
    /// # Panics
    ///
    /// Panics if `url` violates [`Self::assert_valid_url`]. Call inside
    /// `ctl-macros` or after `const { Link::assert_valid_url(url) }`.
    #[must_use]
    pub fn from_static(url: &'static str) -> Self {
        Self::assert_valid_url(url);
        Self {
            url: Arc::from(url),
        }
    }

    /// The URL.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.url)
    }
}

/// `const` scheme check matching [`has_scheme`].
const fn has_scheme_const(bytes: &[u8]) -> bool {
    starts_with_scheme_const(bytes, b"http")
        || starts_with_scheme_const(bytes, b"https")
        || starts_with_scheme_const(bytes, b"file")
}

const fn starts_with_scheme_const(bytes: &[u8], scheme: &[u8]) -> bool {
    if bytes.len() <= scheme.len() + 3 {
        return false;
    }
    let mut index = 0;
    while index < scheme.len() {
        if !bytes[index].eq_ignore_ascii_case(&scheme[index]) {
            return false;
        }
        index += 1;
    }
    bytes[scheme.len()] == b':'
        && bytes[scheme.len() + 1] == b'/'
        && bytes[scheme.len() + 2] == b'/'
}

/// Whether `url` starts with an allowed scheme, `://`, and at least one more
/// character, or is `file:///` with the empty host.
fn has_scheme(url: &str) -> bool {
    SCHEMES.iter().any(|scheme| {
        url.split_at_checked(scheme.len())
            .is_some_and(|(head, rest)| {
                head.eq_ignore_ascii_case(scheme)
                    && rest
                        .strip_prefix("://")
                        .is_some_and(|rest| !rest.is_empty())
            })
    })
}
