//! GitHub Actions `$GITHUB_OUTPUT` writing and workflow error annotations.
//!
//! Commands that run in GitHub Actions workflows use [`OutputWriter`] to
//! append typed key-value and multiline delimiter entries to `$GITHUB_OUTPUT`
//! without hand-rolling delimiter escaping or newline guards.
//!
//! When `GITHUB_ACTIONS=true` is set, `App` also emits a `::error::`
//! workflow command on stderr for top-level command failures whenever the
//! resolved output format is not machine-readable (`!view.is_machine()`),
//! leaving stdout untouched and machine error envelopes valid.

use std::error::Error as StdError;
use std::fs::OpenOptions;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::{env, fmt};

#[cfg(feature = "app")]
use crate::model::ErrorBody;
#[cfg(feature = "app")]
use crate::view::View;

/// Base heredoc delimiter prefix for multiline `$GITHUB_OUTPUT` entries.
const DELIMITER_PREFIX: &str = "CTL_CORE_EOF";

/// Whether the process is running inside GitHub Actions (`GITHUB_ACTIONS=true`,
/// matched ASCII case-insensitively after trimming).
#[must_use]
pub fn is_github_actions() -> bool {
    is_github_actions_flag(env::var("GITHUB_ACTIONS").ok().as_deref())
}

/// Pure helper matching [`is_github_actions`] against an explicit value.
#[must_use]
pub fn is_github_actions_flag(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("true"))
}

/// An invalid `$GITHUB_OUTPUT` entry key.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct OutputNameError {
    name: String,
    reason: &'static str,
}

impl OutputNameError {
    /// The rejected output name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Why the name was rejected.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        self.reason
    }
}

impl fmt::Display for OutputNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid GITHUB_OUTPUT name {:?}: {}",
            self.name, self.reason
        )
    }
}

impl StdError for OutputNameError {}

/// Validate a `$GITHUB_OUTPUT` output key.
fn validate_name(name: &str) -> Result<(), OutputNameError> {
    if name.is_empty() {
        return Err(OutputNameError {
            name: String::new(),
            reason: "name must not be empty",
        });
    }
    if name.trim() != name {
        return Err(OutputNameError {
            name: name.to_owned(),
            reason: "name must not have leading or trailing whitespace",
        });
    }
    if name.contains('=') {
        return Err(OutputNameError {
            name: name.to_owned(),
            reason: "name must not contain '='",
        });
    }
    if name.contains("<<") {
        return Err(OutputNameError {
            name: name.to_owned(),
            reason: "name must not contain '<<'",
        });
    }
    if name
        .chars()
        .any(|ch| matches!(ch, '\r' | '\n' | '\0') || ch.is_control())
    {
        return Err(OutputNameError {
            name: name.to_owned(),
            reason: "name must not contain control characters or line breaks",
        });
    }
    Ok(())
}

/// Pick a deterministic delimiter that does not appear anywhere inside `value`.
fn pick_delimiter(value: &str) -> String {
    if !value.contains(DELIMITER_PREFIX) {
        return DELIMITER_PREFIX.to_owned();
    }
    let mut index = 1usize;
    loop {
        let candidate = format!("{DELIMITER_PREFIX}_{index}");
        if !value.contains(&candidate) {
            return candidate;
        }
        index = index.saturating_add(1);
    }
}

/// Format one validated `$GITHUB_OUTPUT` entry into `out`.
fn push_entry(out: &mut String, name: &str, value: &str) {
    if value.contains(['\n', '\r']) {
        let delimiter = pick_delimiter(value);
        out.push_str(name);
        out.push_str("<<");
        out.push_str(&delimiter);
        out.push('\n');
        out.push_str(value);
        out.push('\n');
        out.push_str(&delimiter);
    } else {
        out.push_str(name);
        out.push('=');
        out.push_str(value);
    }
    out.push('\n');
}

/// A typed builder and writer for GitHub Actions `$GITHUB_OUTPUT` entries.
///
/// Single-line values serialize as `name=value`; values containing `\n` or `\r`
/// serialize with a collision-free `name<<DELIMITER` heredoc block.
///
/// ```
/// use ctl_core::github_actions::OutputWriter;
///
/// let mut outputs = OutputWriter::new();
/// outputs.set("tag", "v1.2.3")?.set_bool("pending", true)?;
/// assert_eq!(outputs.render(), "tag=v1.2.3\npending=true\n");
/// # Ok::<(), ctl_core::github_actions::OutputNameError>(())
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OutputWriter {
    entries: Vec<(String, String)>,
}

impl OutputWriter {
    /// An empty writer holding no entries.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Whether no entries have been added yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of queued entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Add one string entry.
    ///
    /// # Errors
    ///
    /// Returns [`OutputNameError`] when `name` is empty, has leading or
    /// trailing whitespace, or contains `=`, `<<`, or control characters.
    pub fn set(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<&mut Self, OutputNameError> {
        let name = name.into();
        validate_name(&name)?;
        self.entries.push((name, value.into()));
        Ok(self)
    }

    /// Add one boolean entry rendered as `"true"` or `"false"`.
    ///
    /// # Errors
    ///
    /// Returns [`OutputNameError`] when `name` is invalid.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "writes a GitHub Actions boolean output as 'true' or 'false'"
    )]
    pub fn set_bool(
        &mut self,
        name: impl Into<String>,
        value: bool,
    ) -> Result<&mut Self, OutputNameError> {
        self.set(name, if value { "true" } else { "false" })
    }

    /// Render every queued entry in insertion order.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (name, value) in &self.entries {
            push_entry(&mut out, name, value);
        }
        out
    }

    /// Write every queued entry to `writer`.
    ///
    /// # Errors
    ///
    /// Propagates any write failure from `writer`.
    pub fn write_to(&self, writer: &mut impl Write) -> io::Result<()> {
        if self.entries.is_empty() {
            return Ok(());
        }
        writer.write_all(self.render().as_bytes())
    }

    /// Append every queued entry to `path`, creating it when absent.
    ///
    /// If `path` already holds data that does not end with a newline, a single
    /// newline separator is written before the new entries so an existing
    /// output line is never corrupted.
    ///
    /// # Errors
    ///
    /// Propagates any filesystem open, seek, read, or write failure.
    pub fn append_to(&self, path: &Path) -> io::Result<()> {
        if self.entries.is_empty() {
            return Ok(());
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        let len = file.metadata()?.len();
        if let Some(last_pos) = len.checked_sub(1) {
            let mut last = [0u8];
            file.seek(SeekFrom::Start(last_pos))?;
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                file.write_all(b"\n")?;
            }
        }
        self.write_to(&mut file)
    }

    /// Append every queued entry to the path in `GITHUB_OUTPUT`, when set and
    /// non-empty.
    ///
    /// Returns `Ok(true)` when entries were appended to the file named by
    /// `GITHUB_OUTPUT`, and `Ok(false)` when `GITHUB_OUTPUT` is unset or empty.
    ///
    /// # Errors
    ///
    /// Propagates any filesystem open, seek, read, or write failure.
    pub fn append_env(&self) -> io::Result<bool> {
        let Some(path) = env::var_os("GITHUB_OUTPUT") else {
            return Ok(false);
        };
        if path.is_empty() {
            return Ok(false);
        }
        self.append_to(Path::new(&path))?;
        Ok(true)
    }
}

/// Escape message data for a GitHub Actions workflow command (`%`, `\r`, `\n`).
fn escape_command_body(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            other => out.push(other),
        }
    }
    out
}

/// Escape a workflow command property value (`%`, `\r`, `\n`, `:`, `,`).
fn escape_command_property(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            ':' => out.push_str("%3A"),
            ',' => out.push_str("%2C"),
            other => out.push(other),
        }
    }
    out
}

/// Format a GitHub Actions `::error::` workflow command with proper escaping
/// and a trailing newline.
#[must_use]
pub fn format_error_annotation(title: Option<&str>, message: &str) -> String {
    let data = escape_command_body(message);
    let mut line = String::new();
    match title.filter(|value| !value.is_empty()) {
        Some(title) => {
            line.push_str("::error title=");
            line.push_str(&escape_command_property(title));
            line.push_str("::");
        }
        None => line.push_str("::error::"),
    }
    line.push_str(&data);
    line.push('\n');
    line
}

/// Emit a `::error::` workflow command on stderr when `GITHUB_ACTIONS=true`
/// and stderr is not reserved for a machine error format (JSON or an
/// explicitly requested machine format such as `--format csv`/`yaml`/`ndjson`).
///
/// Piped invocations that fall back to the default format without an explicit
/// machine flag still receive annotations, because GitHub Actions steps run
/// without a TTY and plain errors stay human-readable on stderr.
#[cfg(feature = "app")]
pub(crate) fn maybe_emit_error_annotation(body: &ErrorBody, view: &View) {
    if !is_github_actions() || view.is_machine_error() {
        return;
    }
    let summary = if body.causes.is_empty() {
        body.message.clone()
    } else {
        format!("{}: {}", body.message, body.causes.join(": "))
    };
    let annotation = format_error_annotation(Some(body.bin.as_str()), &summary);
    let _ = io::stderr().lock().write_all(annotation.as_bytes());
}
