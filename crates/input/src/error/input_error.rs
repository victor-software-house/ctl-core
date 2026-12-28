//! The error an input is refused with, its problems, and optional bounded
//! source context for snippet diagnostics.

use std::{
    error::Error,
    fmt, fs,
    io::{self, ErrorKind},
    ops::Range,
    path::Path,
};

use bok::With;

#[cfg(feature = "source-context")]
use super::leading_context::{self, LeadingContext};
#[cfg(doc)]
use crate::Input;
use crate::Place;

/// Default maximum byte budget for a retained [`SourceExcerpt`] when source
/// context is enabled on [`Input`].
#[cfg(feature = "source-context")]
pub const DEFAULT_SOURCE_CONTEXT_BYTES: usize = 4096;

/// Lines of surrounding context kept above and below failing spans when slicing
/// a bounded [`SourceExcerpt`].
#[cfg(feature = "source-context")]
const CONTEXT_LINES: usize = 2;

/// Bounded excerpt of a refused input's source text covering its failing spans.
///
/// Built only when source context retention is enabled on [`Input`], so callers
/// that leave source context disabled retain zero extra buffer bytes.
#[cfg(feature = "source-context")]
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceExcerpt {
    text: String,
    line_start: usize,
    byte_offset: usize,
    leading_context: LeadingContext,
}

#[cfg(feature = "source-context")]
impl SourceExcerpt {
    /// Construct a source excerpt directly from its text, 1-based starting
    /// line number, and starting byte offset in the original input.
    #[must_use]
    pub fn new(text: impl Into<String>, line_start: usize, byte_offset: usize) -> Self {
        Self {
            text: text.into(),
            line_start: line_start.max(1),
            byte_offset,
            leading_context: LeadingContext::Clean,
        }
    }

    /// Extract a bounded, UTF-8-safe source excerpt from `source` covering
    /// `spans` within `max_bytes`.
    ///
    /// Returns `None` when `max_bytes == 0` or `source` is empty.
    #[must_use]
    pub fn extract(
        source: &str,
        lines_before: usize,
        spans: &[Range<usize>],
        max_bytes: usize,
    ) -> Option<Self> {
        if max_bytes == 0 || source.is_empty() {
            return None;
        }
        let line_starts = line_offsets(source);
        let (first_line, last_line) = target_line_window(&line_starts, source.len(), spans);
        let first_idx = first_line.saturating_sub(CONTEXT_LINES);
        let last_idx = (last_line + CONTEXT_LINES).min(line_starts.len().saturating_sub(1));

        let raw_start = line_starts.get(first_idx).copied().unwrap_or(0);
        let raw_end = line_starts
            .get(last_idx + 1)
            .copied()
            .unwrap_or(source.len());

        let (start, end) = if raw_end.saturating_sub(raw_start) <= max_bytes {
            (raw_start, raw_end)
        } else {
            fit_window_within_budget(source, &line_starts, first_line, spans, max_bytes)
        };
        let slice = source.get(start..end)?;
        let start_line_index = line_index_for_offset(&line_starts, start);
        let leading_context = leading_context::detect(source, start);
        Some(Self {
            text: slice.to_owned(),
            line_start: start_line_index + 1 + lines_before,
            byte_offset: start,
            leading_context,
        })
    }

    /// Excerpt source text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 1-based line number of the first line in [`Self::text`] within the whole
    /// file (including frontmatter lines).
    #[must_use]
    pub const fn line_start(&self) -> usize {
        self.line_start
    }

    /// Starting byte offset of [`Self::text`] within the parsed input text.
    #[must_use]
    pub const fn byte_offset(&self) -> usize {
        self.byte_offset
    }

    /// Whether [`Self::text`] begins partway through a line rather than at a
    /// line boundary (for example when slicing an oversized single-line file).
    #[must_use]
    pub const fn starts_mid_line(&self) -> bool {
        matches!(self.leading_context, LeadingContext::MidLine)
    }

    /// Enclosing structural context at the first byte of [`Self::text`],
    /// computed from the full input before slicing.
    #[must_use]
    pub const fn leading_context(&self) -> &LeadingContext {
        &self.leading_context
    }

    /// Rebase an original-input byte `span` relative to [`Self::text`],
    /// clamping to valid UTF-8 char boundaries inside the excerpt.
    ///
    /// Returns `None` when `span` lies entirely outside the excerpt.
    #[must_use]
    pub fn rebase_span(&self, span: Range<usize>) -> Option<Range<usize>> {
        let excerpt_end = self.byte_offset.saturating_add(self.text.len());
        if span.end < self.byte_offset || span.start > excerpt_end {
            return None;
        }
        let rel_start = span.start.saturating_sub(self.byte_offset);
        let rel_end = span.end.saturating_sub(self.byte_offset);
        let start = self
            .text
            .floor_char_boundary(rel_start.min(self.text.len()));
        let end = self.text.ceil_char_boundary(rel_end.min(self.text.len()));
        Some(start..end.max(start))
    }
}

#[cfg(feature = "source-context")]
fn line_offsets(source: &str) -> Vec<usize> {
    let mut offsets = vec![0];
    for (idx, byte) in source.bytes().enumerate() {
        if byte == b'\n' && idx + 1 < source.len() {
            offsets.push(idx + 1);
        }
    }
    offsets
}

#[cfg(feature = "source-context")]
fn line_index_for_offset(line_starts: &[usize], offset: usize) -> usize {
    match line_starts.binary_search(&offset) {
        Ok(idx) => idx,
        Err(next) => next.saturating_sub(1),
    }
}

#[cfg(feature = "source-context")]
fn target_line_window(
    line_starts: &[usize],
    source_len: usize,
    spans: &[Range<usize>],
) -> (usize, usize) {
    let mut first: Option<usize> = None;
    let mut last: Option<usize> = None;
    for span in spans {
        let start = span.start.min(source_len);
        let end = span.end.min(source_len).saturating_sub(1).max(start);
        let start_line = line_index_for_offset(line_starts, start);
        let end_line = line_index_for_offset(line_starts, end);
        first = Some(first.map_or(start_line, |cur| cur.min(start_line)));
        last = Some(last.map_or(end_line, |cur| cur.max(end_line)));
    }
    match (first, last) {
        (Some(f), Some(l)) => (f, l),
        _ => (0, 0),
    }
}

#[cfg(feature = "source-context")]
fn fit_window_within_budget(
    source: &str,
    line_starts: &[usize],
    anchor_line: usize,
    spans: &[Range<usize>],
    max_bytes: usize,
) -> (usize, usize) {
    let anchor_start = line_starts.get(anchor_line).copied().unwrap_or(0);
    let anchor_end = line_starts
        .get(anchor_line + 1)
        .copied()
        .unwrap_or(source.len());

    // Prefer whole lines around the earliest failing span when the anchor line
    // itself fits inside the byte budget.
    if anchor_end.saturating_sub(anchor_start) <= max_bytes {
        let mut start = anchor_start;
        let mut end = anchor_end;
        let mut before = anchor_line;
        let mut after = anchor_line + 1;
        loop {
            let mut grew = false;
            if before > 0 {
                let candidate = line_starts.get(before - 1).copied().unwrap_or(0);
                if end.saturating_sub(candidate) <= max_bytes {
                    start = candidate;
                    before -= 1;
                    grew = true;
                }
            }
            if after < line_starts.len() {
                let candidate = line_starts.get(after + 1).copied().unwrap_or(source.len());
                if candidate.saturating_sub(start) <= max_bytes {
                    end = candidate;
                    after += 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        return (start, end);
    }

    // Single oversized line: slice strictly within `max_bytes` around the
    // earliest failing byte on valid UTF-8 boundaries, shifting left near the
    // end of the line so the full budget stays usable.
    let focus = spans
        .iter()
        .map(|span| span.start.min(source.len()))
        .min()
        .unwrap_or(anchor_start);
    let half = max_bytes / 2;
    let max_start = anchor_end.saturating_sub(max_bytes).max(anchor_start);
    let raw_start = focus.saturating_sub(half).max(anchor_start).min(max_start);
    let start = source.ceil_char_boundary(raw_start.min(source.len()));
    let raw_end = start.saturating_add(max_bytes).min(anchor_end);
    let end = source.floor_char_boundary(raw_end.min(source.len()));
    (start, end.max(start))
}

/// Why an input was refused: every problem found, each placed on a line when
/// the text allows it.
///
/// `Display` prints one problem per line as `name:line:column: field: message`,
/// leaving out what is not known.
///
/// A file that could not be read keeps its [`io::ErrorKind`], which
/// [`Self::io_failure`] returns. So a caller can treat a missing file apart
/// from a refused one. A field can join this type in a minor release.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct InputError {
    /// The input's name, usually its path.
    pub name: String,
    /// What is wrong, in the order found.
    pub problems: Vec<Problem>,
    /// The I/O failure, for an input that could not be read.
    io_failure: Option<ErrorKind>,
    /// Optional bounded source excerpt retained for snippet diagnostics.
    #[cfg(feature = "source-context")]
    source_excerpt: Option<Box<SourceExcerpt>>,
}

/// One thing wrong with an input.
///
/// Construct one with [`Problem::new`] or [`Problem::at_place`] and refine
/// fields through its `bok::With` builders (`.line(...)`, `.column(...)`,
/// `.span(...)`, `.field(...)`).
#[derive(Clone, Debug, PartialEq, Eq, With)]
#[bok(with(no_prefix, except(message)))]
#[non_exhaustive]
pub struct Problem {
    /// 1-based line, when known.
    pub line: Option<usize>,
    /// 1-based column, when known.
    pub column: Option<usize>,
    /// Byte span in the parsed input text, when known.
    pub span: Option<Range<usize>>,
    /// The field it concerns, as garde names it (`packages[1].name`); empty
    /// for a problem with the whole text.
    pub field: String,
    /// What a person changes to fix it.
    pub message: String,
}

impl Problem {
    /// Create a problem with `message` and no position or field yet.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            column: None,
            span: None,
            field: String::new(),
            message: message.into(),
        }
    }

    /// Create a problem positioned at an optional [`Place`] for `field`.
    #[must_use]
    pub fn at_place(
        place: Option<Place>,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            line: place.map(|at| at.line),
            column: place.map(|at| at.column),
            span: place.map(Place::span),
            field: field.into(),
            message: message.into(),
        }
    }
}

/// The file at `path`, named by its path, or the I/O failure.
pub(crate) fn read_text(path: &Path) -> Result<(String, String), InputError> {
    let name = path.display().to_string();
    match fs::read_to_string(path) {
        Ok(text) => Ok((name, text)),
        Err(error) => Err(InputError::unread(name, &error)),
    }
}

impl InputError {
    /// The problems a CLI found in the input `name`, in the order given, so
    /// it reports its own refusals as ctl-core reports garde's. Each
    /// [`Problem`] is placed with [`Input::place`] or [`Input::problem_at`],
    /// or carries no line.
    ///
    /// Returns `None` when `problems` is empty, since an error with no problem
    /// would print nothing. So a CLI hands it every check's findings and
    /// refuses the input only when one turned up.
    ///
    /// # Examples
    ///
    /// ```
    /// use ctl_input::{InputError, Problem};
    ///
    /// let refused = InputError::try_new(
    ///     "compose.yaml",
    ///     [Problem::new("this host runs no privileged service")
    ///         .line(4)
    ///         .column(5)
    ///         .field("services.dev.privileged")],
    /// );
    /// assert_eq!(
    ///     refused.map(|error| error.to_string()).as_deref(),
    ///     Some("compose.yaml:4:5: services.dev.privileged: this host runs no privileged service")
    /// );
    /// assert_eq!(InputError::try_new("compose.yaml", []), None);
    /// ```
    #[must_use]
    pub fn try_new(
        name: impl Into<String>,
        problems: impl IntoIterator<Item = Problem>,
    ) -> Option<Self> {
        let problems = problems.into_iter().collect::<Vec<_>>();
        (!problems.is_empty()).then(|| Self {
            name: name.into(),
            problems,
            io_failure: None,
            #[cfg(feature = "source-context")]
            source_excerpt: None,
        })
    }

    /// A refusal of the whole input `name`, on no line and no field, such as
    /// a value that only makes sense once the file is read whole.
    ///
    /// # Examples
    ///
    /// ```
    /// use ctl_input::InputError;
    ///
    /// let error = InputError::whole("compose.yaml", "the file names no service");
    /// assert_eq!(error.to_string(), "compose.yaml: the file names no service");
    /// ```
    #[must_use]
    pub fn whole(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self::one(name.into(), Problem::new(message))
    }

    /// The one problem ctl-core found in the input `name`, with no I/O
    /// failure.
    pub(crate) fn one(name: String, problem: Problem) -> Self {
        Self {
            name,
            problems: vec![problem],
            io_failure: None,
            #[cfg(feature = "source-context")]
            source_excerpt: None,
        }
    }

    /// The input `name` could not be read: the failure's text is the one
    /// problem, and its `io::ErrorKind` is kept.
    pub(crate) fn unread(name: String, error: &io::Error) -> Self {
        Self {
            io_failure: Some(error.kind()),
            ..Self::whole(name, error.to_string())
        }
    }

    /// No config file matched for `name`: records [`io::ErrorKind::NotFound`]
    /// alongside the actionable message naming accepted extensions.
    pub(crate) fn not_found(name: String, message: String) -> Self {
        Self {
            io_failure: Some(ErrorKind::NotFound),
            ..Self::whole(name, message)
        }
    }

    /// The I/O failure when the file could not be read, such as
    /// [`io::ErrorKind::NotFound`]. `None` when the text was read and refused.
    #[must_use]
    pub const fn io_failure(&self) -> Option<ErrorKind> {
        self.io_failure
    }

    /// Bounded source excerpt retained when source context was enabled on the
    /// [`Input`], or `None` when disabled or unavailable.
    #[cfg(feature = "source-context")]
    #[must_use]
    pub fn source_excerpt(&self) -> Option<&SourceExcerpt> {
        self.source_excerpt.as_deref()
    }

    /// Attach a bounded [`SourceExcerpt`] to this error for snippet rendering.
    #[cfg(feature = "source-context")]
    #[must_use]
    pub fn with_source_excerpt(mut self, excerpt: SourceExcerpt) -> Self {
        self.source_excerpt = Some(Box::new(excerpt));
        self
    }

    #[cfg(feature = "source-context")]
    pub(crate) fn attach_excerpt(mut self, excerpt: Option<SourceExcerpt>) -> Self {
        self.source_excerpt = excerpt.map(Box::new);
        self
    }
}

/// One problem per line: `name:line:column: field: message`, leaving out
/// what is not known.
impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, problem) in self.problems.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{}", self.name)?;
            if let Some(line) = problem.line {
                write!(f, ":{line}")?;
                if let Some(column) = problem.column {
                    write!(f, ":{column}")?;
                }
            }
            if problem.field.is_empty() {
                write!(f, ": {}", problem.message)?;
            } else {
                write!(f, ": {}: {}", problem.field, problem.message)?;
            }
        }
        Ok(())
    }
}

impl Error for InputError {}
