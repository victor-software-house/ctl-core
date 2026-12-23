//! Type-safe `agentskills.io` frontmatter types and compile-time `const fn`
//! validators.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Write as _};

/// Maximum length of a valid `agentskills.io` skill name or topic slug.
pub const MAX_SKILL_NAME_LEN: usize = 64;

/// Maximum length of a valid `agentskills.io` skill description.
pub const MAX_SKILL_DESCRIPTION_LEN: usize = 1024;

/// Maximum length of a valid `agentskills.io` compatibility note.
pub const MAX_COMPATIBILITY_LEN: usize = 500;

/// Validation error returned when constructing [`SkillName`], [`TopicSlug`],
/// [`SkillDescription`], or checking [`SkillFrontmatter`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontmatterError {
    field: &'static str,
    reason: String,
}

impl FrontmatterError {
    pub(crate) fn new(field: &'static str, reason: impl Into<String>) -> Self {
        Self {
            field,
            reason: reason.into(),
        }
    }

    /// Frontmatter field that failed validation.
    #[must_use]
    pub const fn field(&self) -> &'static str {
        self.field
    }

    /// Plain explanation of the violation.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for FrontmatterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid skill {}: {}", self.field, self.reason)
    }
}

impl Error for FrontmatterError {}

#[derive(Clone, Copy)]
enum SlugIssue {
    Empty,
    TooLong,
    BoundaryHyphen,
    ConsecutiveHyphens,
    InvalidByte,
}

#[derive(Clone, Copy)]
enum TextIssue {
    Empty,
    Untrimmed,
    TooLong,
}

/// Single-source slug validator shared by compile-time `const` checks and
/// runtime parsing.
const fn check_slug(raw: &str) -> Result<(), SlugIssue> {
    let bytes = raw.as_bytes();
    let ([first, ..], [.., last]) = (bytes, bytes) else {
        return Err(SlugIssue::Empty);
    };
    if bytes.len() > MAX_SKILL_NAME_LEN {
        return Err(SlugIssue::TooLong);
    }
    if *first == b'-' || *last == b'-' {
        return Err(SlugIssue::BoundaryHyphen);
    }
    let mut rest = bytes;
    let mut prev_dash = false;
    while let [byte, tail @ ..] = rest {
        if !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-') {
            return Err(SlugIssue::InvalidByte);
        }
        if prev_dash && *byte == b'-' {
            return Err(SlugIssue::ConsecutiveHyphens);
        }
        prev_dash = *byte == b'-';
        rest = tail;
    }
    Ok(())
}

/// Compile-time slug validation backing [`SkillName::from_static`] and
/// [`TopicSlug::from_static`].
const fn assert_valid_slug(raw: &str) {
    let Err(issue) = check_slug(raw) else {
        return;
    };
    assert!(
        !matches!(issue, SlugIssue::Empty),
        "skill slug must not be empty"
    );
    assert!(
        !matches!(issue, SlugIssue::TooLong),
        "skill slug exceeds maximum 64 bytes"
    );
    assert!(
        !matches!(issue, SlugIssue::BoundaryHyphen),
        "skill slug must not start or end with `-`"
    );
    assert!(
        !matches!(issue, SlugIssue::ConsecutiveHyphens),
        "skill slug must not contain consecutive `--`"
    );
    assert!(
        !matches!(issue, SlugIssue::InvalidByte),
        "skill slug must contain only lowercase ASCII letters, digits, and `-`"
    );
    match issue {
        SlugIssue::Empty
        | SlugIssue::TooLong
        | SlugIssue::BoundaryHyphen
        | SlugIssue::ConsecutiveHyphens
        | SlugIssue::InvalidByte => {}
    }
}

/// Count Unicode scalar values in UTF-8 `raw` inside a `const fn`.
const fn count_utf8_chars(raw: &str) -> usize {
    let mut rest = raw.as_bytes();
    let mut count = 0usize;
    while let [byte, tail @ ..] = rest {
        if (*byte & 0xc0) != 0x80 {
            count = count.saturating_add(1);
        }
        rest = tail;
    }
    count
}

/// Single-source non-empty, trimmed, length-bounded text validator shared by
/// compile-time `const` checks and runtime parsing.
const fn check_trimmed_text(raw: &str, max_chars: usize) -> Result<(), TextIssue> {
    let bytes = raw.as_bytes();
    let ([first, ..], [.., last]) = (bytes, bytes) else {
        return Err(TextIssue::Empty);
    };
    if first.is_ascii_whitespace() || last.is_ascii_whitespace() {
        return Err(TextIssue::Untrimmed);
    }
    if count_utf8_chars(raw) > max_chars {
        return Err(TextIssue::TooLong);
    }
    Ok(())
}

/// Compile-time check for a static `compatibility` note (non-empty, trimmed,
/// at most [`MAX_COMPATIBILITY_LEN`] Unicode scalar values).
///
/// # Panics
///
/// Fails compilation in `const` evaluation when `raw` is empty, has leading or
/// trailing ASCII whitespace, or exceeds [`MAX_COMPATIBILITY_LEN`] characters.
pub const fn assert_valid_compatibility(raw: &str) {
    let Err(issue) = check_trimmed_text(raw, MAX_COMPATIBILITY_LEN) else {
        return;
    };
    assert!(
        !matches!(issue, TextIssue::Empty),
        "skill compatibility must not be empty"
    );
    assert!(
        !matches!(issue, TextIssue::Untrimmed),
        "static skill compatibility must not have leading or trailing whitespace"
    );
    assert!(
        !matches!(issue, TextIssue::TooLong),
        "skill compatibility exceeds maximum 500 characters"
    );
    match issue {
        TextIssue::Empty | TextIssue::Untrimmed | TextIssue::TooLong => {}
    }
}

/// Compile-time check that every slug or alias in `names` is unique under
/// ASCII case-insensitive comparison.
///
/// # Panics
///
/// Fails compilation in `const` evaluation when two entries match
/// case-insensitively.
pub const fn assert_unique_topic_names(names: &[&str]) {
    let mut remaining = names;
    while let [first, rest @ ..] = remaining {
        let mut cursor = rest;
        while let [second, tail @ ..] = cursor {
            assert!(
                !first.eq_ignore_ascii_case(second),
                "duplicate topic slug or alias (case-insensitive)"
            );
            cursor = tail;
        }
        remaining = rest;
    }
}

/// Validated `agentskills.io` skill name: 1 to 64 lowercase ASCII alphanumeric
/// characters or single internal hyphens.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SkillName(Cow<'static, str>);

impl SkillName {
    /// Construct a [`SkillName`] from a static literal, checking slug rules at
    /// compile time when called in a `const` context.
    ///
    /// # Panics
    ///
    /// Fails compilation (or panics if called at run time with invalid input)
    /// when `raw` violates `agentskills.io` slug rules.
    #[must_use]
    pub const fn from_static(raw: &'static str) -> Self {
        assert_valid_slug(raw);
        Self(Cow::Borrowed(raw))
    }

    /// Validate and construct a [`SkillName`].
    ///
    /// # Errors
    ///
    /// Returns [`FrontmatterError`] when `raw` is empty, longer than 64
    /// characters, starts or ends with `-`, contains `--`, or contains
    /// characters outside `a..=z`, `0..=9`, and `-`.
    pub fn parse(raw: impl Into<String>) -> Result<Self, FrontmatterError> {
        let candidate = raw.into();
        validate_slug("name", &candidate)?;
        Ok(Self(Cow::Owned(candidate)))
    }

    /// Borrow the validated name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    pub(crate) fn into_string(self) -> String {
        self.0.into_owned()
    }
}

impl fmt::Display for SkillName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<str> for SkillName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Validated Tier 3 deep-dive topic slug: 1 to 64 lowercase ASCII alphanumeric
/// characters or single internal hyphens.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TopicSlug(Cow<'static, str>);

impl TopicSlug {
    /// Construct a [`TopicSlug`] from a static literal, checking slug rules at
    /// compile time when called in a `const` context.
    ///
    /// # Panics
    ///
    /// Fails compilation (or panics if called at run time with invalid input)
    /// when `raw` violates `agentskills.io` slug rules.
    #[must_use]
    pub const fn from_static(raw: &'static str) -> Self {
        assert_valid_slug(raw);
        Self(Cow::Borrowed(raw))
    }

    /// Validate and construct a [`TopicSlug`].
    ///
    /// # Errors
    ///
    /// Returns [`FrontmatterError`] when `raw` violates slug rules.
    pub fn parse(raw: impl Into<String>) -> Result<Self, FrontmatterError> {
        let candidate = raw.into();
        validate_slug("topic", &candidate)?;
        Ok(Self(Cow::Owned(candidate)))
    }

    /// Borrow the validated slug as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }
}

impl fmt::Display for TopicSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<str> for TopicSlug {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Validate a slug (`name` or topic slug) under `agentskills.io` naming rules.
pub(crate) fn validate_slug(field: &'static str, raw: &str) -> Result<(), FrontmatterError> {
    match check_slug(raw) {
        Ok(()) => Ok(()),
        Err(SlugIssue::Empty) => Err(FrontmatterError::new(field, "must not be empty")),
        Err(SlugIssue::TooLong) => Err(FrontmatterError::new(
            field,
            format!("length {} exceeds maximum {MAX_SKILL_NAME_LEN}", raw.len()),
        )),
        Err(SlugIssue::BoundaryHyphen) => Err(FrontmatterError::new(
            field,
            format!("`{raw}` must not start or end with `-`"),
        )),
        Err(SlugIssue::ConsecutiveHyphens) => Err(FrontmatterError::new(
            field,
            format!("`{raw}` must not contain consecutive `--`"),
        )),
        Err(SlugIssue::InvalidByte) => Err(FrontmatterError::new(
            field,
            format!("`{raw}` must contain only lowercase ASCII letters, digits, and `-`"),
        )),
    }
}

/// Validate a non-empty, length-bounded text field after trimming.
fn validate_bounded_text<'a>(
    field: &'static str,
    raw: &'a str,
    max_chars: usize,
) -> Result<&'a str, FrontmatterError> {
    let trimmed = raw.trim();
    match check_trimmed_text(trimmed, max_chars) {
        Ok(()) => Ok(trimmed),
        Err(TextIssue::Empty | TextIssue::Untrimmed) => {
            Err(FrontmatterError::new(field, "must not be empty"))
        }
        Err(TextIssue::TooLong) => Err(FrontmatterError::new(
            field,
            format!(
                "length {} exceeds maximum {max_chars}",
                count_utf8_chars(trimmed)
            ),
        )),
    }
}

/// Validated `agentskills.io` skill description: non-empty and at most 1024
/// characters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillDescription(Cow<'static, str>);

impl SkillDescription {
    /// Construct a [`SkillDescription`] from a static literal, checking length
    /// and non-emptiness at compile time when called in a `const` context.
    ///
    /// # Panics
    ///
    /// Fails compilation (or panics at run time) when `raw` is empty, has
    /// leading or trailing whitespace, or exceeds 1024 characters.
    #[must_use]
    pub const fn from_static(raw: &'static str) -> Self {
        if let Err(issue) = check_trimmed_text(raw, MAX_SKILL_DESCRIPTION_LEN) {
            assert!(
                !matches!(issue, TextIssue::Empty),
                "skill description must not be empty"
            );
            assert!(
                !matches!(issue, TextIssue::Untrimmed),
                "static skill description must not have leading or trailing whitespace"
            );
            assert!(
                !matches!(issue, TextIssue::TooLong),
                "skill description exceeds maximum 1024 characters"
            );
            match issue {
                TextIssue::Empty | TextIssue::Untrimmed | TextIssue::TooLong => {}
            }
        }
        Self(Cow::Borrowed(raw))
    }

    /// Validate and construct a [`SkillDescription`].
    ///
    /// # Errors
    ///
    /// Returns [`FrontmatterError`] when `raw` is blank or exceeds 1024
    /// characters.
    pub fn parse(raw: impl Into<String>) -> Result<Self, FrontmatterError> {
        let candidate = raw.into();
        let trimmed = validate_bounded_text("description", &candidate, MAX_SKILL_DESCRIPTION_LEN)?;
        Ok(Self(Cow::Owned(trimmed.to_owned())))
    }

    /// Borrow the validated description as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    pub(crate) fn into_string(self) -> String {
        self.0.into_owned()
    }
}

impl fmt::Display for SkillDescription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<str> for SkillDescription {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Full six-field `agentskills.io` YAML frontmatter declaration.
///
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct SkillFrontmatter {
    /// Optional explicit skill name; defaults to the catalog's binary name.
    pub name: Option<String>,
    /// Optional explicit description; defaults to the catalog's root `about`.
    pub description: Option<String>,
    /// Optional SPDX license identifier or license summary.
    pub license: Option<String>,
    /// Optional environment requirements note (maximum 500 characters).
    pub compatibility: Option<String>,
    /// Ordered string-to-string metadata map.
    pub metadata: BTreeMap<String, String>,
    /// Space-delimited tool names pre-approved for this skill.
    pub allowed_tools: Vec<String>,
}

/// Resolved, validated frontmatter ready to emit as YAML.
pub(crate) struct ResolvedFrontmatter {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) license: Option<String>,
    pub(crate) compatibility: Option<String>,
    pub(crate) metadata: BTreeMap<String, String>,
    pub(crate) allowed_tools: Vec<String>,
}

impl SkillFrontmatter {
    /// Resolve frontmatter against fallback catalog fields for rendering.
    pub(crate) fn resolve_for_render(
        &self,
        fallback_name: &str,
        fallback_description: Option<&str>,
    ) -> ResolvedFrontmatter {
        let name = self
            .name
            .as_deref()
            .unwrap_or(fallback_name)
            .trim()
            .to_owned();
        let description = self
            .description
            .as_deref()
            .or(fallback_description)
            .unwrap_or("Command-line interface reference.")
            .trim()
            .to_owned();
        ResolvedFrontmatter {
            name,
            description,
            license: self.license.clone(),
            compatibility: self.compatibility.clone(),
            metadata: self.metadata.clone(),
            allowed_tools: self.allowed_tools.clone(),
        }
    }

    /// Validate all six `agentskills.io` frontmatter fields against fallbacks.
    pub(crate) fn validate(
        &self,
        fallback_name: &str,
        fallback_description: Option<&str>,
    ) -> Vec<FrontmatterError> {
        let mut errors = Vec::new();
        let effective_name = self.name.as_deref().unwrap_or(fallback_name).trim();
        if let Err(error) = validate_slug("name", effective_name) {
            errors.push(error);
        }
        let effective_description = self
            .description
            .as_deref()
            .or(fallback_description)
            .unwrap_or("");
        if let Err(error) = SkillDescription::parse(effective_description) {
            errors.push(error);
        }
        if let Some(license) = &self.license
            && license.trim().is_empty()
        {
            errors.push(FrontmatterError::new("license", "must not be empty"));
        }
        if let Some(compatibility) = &self.compatibility
            && let Err(error) =
                validate_bounded_text("compatibility", compatibility, MAX_COMPATIBILITY_LEN)
        {
            errors.push(error);
        }
        for (key, val) in &self.metadata {
            if key.trim().is_empty() {
                errors.push(FrontmatterError::new(
                    "metadata",
                    "metadata keys must not be empty",
                ));
            }
            if val.trim().is_empty() {
                errors.push(FrontmatterError::new(
                    "metadata",
                    format!("metadata value for `{key}` must not be empty"),
                ));
            }
        }
        for tool in &self.allowed_tools {
            if tool.trim().is_empty() {
                errors.push(FrontmatterError::new(
                    "allowed-tools",
                    "allowed tool names must not be empty",
                ));
            }
        }
        errors
    }
}

impl ResolvedFrontmatter {
    /// Emit deterministic YAML frontmatter delimited by `---` lines.
    pub(crate) fn write_yaml(&self, out: &mut String) {
        let _ = writeln!(out, "---");
        let _ = writeln!(out, "name: {}", yaml_scalar(&self.name));
        let _ = writeln!(out, "description: {}", yaml_scalar(&self.description));
        if let Some(license) = &self.license {
            let _ = writeln!(out, "license: {}", yaml_scalar(license.trim()));
        }
        if let Some(compatibility) = &self.compatibility {
            let _ = writeln!(out, "compatibility: {}", yaml_scalar(compatibility.trim()));
        }
        if !self.metadata.is_empty() {
            let _ = writeln!(out, "metadata:");
            for (key, val) in &self.metadata {
                let _ = writeln!(out, "  {}: {}", yaml_key(key), yaml_scalar(val));
            }
        }
        if !self.allowed_tools.is_empty() {
            let joined: Vec<&str> = self.allowed_tools.iter().map(|s| s.trim()).collect();
            let _ = writeln!(out, "allowed-tools: {}", yaml_scalar(&joined.join(" ")));
        }
        let _ = writeln!(out, "---");
    }
}

fn yaml_key(raw: &str) -> String {
    if raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        raw.to_owned()
    } else {
        yaml_quoted(raw)
    }
}

fn yaml_scalar(raw: &str) -> String {
    if needs_yaml_quoting(raw) { yaml_quoted(raw) } else { raw.to_owned() }
}

fn needs_yaml_quoting(raw: &str) -> bool {
    if raw.is_empty()
        || raw.starts_with(char::is_whitespace)
        || raw.ends_with(char::is_whitespace)
        || matches!(
            raw.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~"
        )
        || raw.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return true;
    }
    let Some(first) = raw.chars().next() else {
        return true;
    };
    if matches!(
        first,
        '-' | '+'
            | '.'
            | '?'
            | ':'
            | ','
            | '['
            | ']'
            | '{'
            | '}'
            | '#'
            | '&'
            | '*'
            | '!'
            | '|'
            | '>'
            | '\''
            | '"'
            | '%'
            | '@'
            | '`'
    ) || first.is_ascii_digit()
    {
        return true;
    }
    raw.contains(": ")
        || raw.contains(":\t")
        || raw.ends_with(':')
        || raw.contains(" #")
        || raw.contains('\t')
        || raw.contains('\n')
        || raw.contains('\r')
}

fn yaml_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().saturating_add(2));
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
