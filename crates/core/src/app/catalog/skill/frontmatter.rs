//! Type-safe `agentskills.io` frontmatter types and validation.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Write as _};

/// Maximum length of a valid `agentskills.io` skill name or topic slug.
pub const MAX_SKILL_NAME_LEN: usize = 64;

/// Maximum length of a valid `agentskills.io` skill description.
pub const MAX_SKILL_DESCRIPTION_LEN: usize = 1024;

/// Maximum length of a valid `agentskills.io` compatibility note.
pub const MAX_COMPATIBILITY_LEN: usize = 500;

/// Validation error returned when constructing [`SkillName`],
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

/// Validated `agentskills.io` skill name or topic slug: 1 to 64 lowercase
/// ASCII alphanumeric characters or single internal hyphens.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SkillName(String);

impl SkillName {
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
        Ok(Self(candidate))
    }

    /// Borrow the validated name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for SkillName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SkillName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Validate a slug (`name` or topic slug) under `agentskills.io` naming rules.
pub(crate) fn validate_slug(field: &'static str, raw: &str) -> Result<(), FrontmatterError> {
    if raw.is_empty() {
        return Err(FrontmatterError::new(field, "must not be empty"));
    }
    if raw.len() > MAX_SKILL_NAME_LEN {
        return Err(FrontmatterError::new(
            field,
            format!("length {} exceeds maximum {MAX_SKILL_NAME_LEN}", raw.len()),
        ));
    }
    if raw.starts_with('-') || raw.ends_with('-') {
        return Err(FrontmatterError::new(
            field,
            format!("`{raw}` must not start or end with `-`"),
        ));
    }
    if raw.contains("--") {
        return Err(FrontmatterError::new(
            field,
            format!("`{raw}` must not contain consecutive `--`"),
        ));
    }
    if !raw
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(FrontmatterError::new(
            field,
            format!("`{raw}` must contain only lowercase ASCII letters, digits, and `-`"),
        ));
    }
    Ok(())
}

/// Validated `agentskills.io` skill description: non-empty and at most 1024
/// characters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillDescription(String);

impl SkillDescription {
    /// Validate and construct a [`SkillDescription`].
    ///
    /// # Errors
    ///
    /// Returns [`FrontmatterError`] when `raw` is blank or exceeds 1024
    /// characters.
    pub fn parse(raw: impl Into<String>) -> Result<Self, FrontmatterError> {
        let candidate = raw.into();
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return Err(FrontmatterError::new("description", "must not be empty"));
        }
        let count = trimmed.chars().count();
        if count > MAX_SKILL_DESCRIPTION_LEN {
            return Err(FrontmatterError::new(
                "description",
                format!("length {count} exceeds maximum {MAX_SKILL_DESCRIPTION_LEN}"),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Borrow the validated description as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for SkillDescription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SkillDescription {
    fn as_ref(&self) -> &str {
        &self.0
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
        stub_version: Option<&str>,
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
        let mut metadata = self.metadata.clone();
        if let Some(version) = stub_version {
            metadata
                .entry("stub-version".to_owned())
                .or_insert_with(|| version.to_owned());
        }
        ResolvedFrontmatter {
            name,
            description,
            license: self.license.clone(),
            compatibility: self.compatibility.clone(),
            metadata,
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
        if let Some(compatibility) = &self.compatibility {
            let trimmed = compatibility.trim();
            if trimmed.is_empty() {
                errors.push(FrontmatterError::new("compatibility", "must not be empty"));
            } else if trimmed.chars().count() > MAX_COMPATIBILITY_LEN {
                errors.push(FrontmatterError::new(
                    "compatibility",
                    format!(
                        "length {} exceeds maximum {MAX_COMPATIBILITY_LEN}",
                        trimmed.chars().count()
                    ),
                ));
            }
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
                    "tool entries must not be empty",
                ));
            }
        }
        errors
    }
}

impl ResolvedFrontmatter {
    /// Render YAML frontmatter fenced with `---`.
    pub(crate) fn write_yaml(&self, out: &mut String) {
        let _ = writeln!(out, "---");
        let _ = writeln!(out, "name: {}", self.name);
        let _ = writeln!(out, "description: {}", yaml_quote(&self.description));
        if let Some(license) = &self.license {
            let _ = writeln!(out, "license: {}", yaml_quote(license.trim()));
        }
        if let Some(compatibility) = &self.compatibility {
            let _ = writeln!(out, "compatibility: {}", yaml_quote(compatibility.trim()));
        }
        if !self.metadata.is_empty() {
            let _ = writeln!(out, "metadata:");
            for (key, val) in &self.metadata {
                let _ = writeln!(out, "  {}: {}", key.trim(), yaml_quote(val.trim()));
            }
        }
        if !self.allowed_tools.is_empty() {
            let joined = self
                .allowed_tools
                .iter()
                .map(|tool| tool.trim())
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "allowed-tools: {}", yaml_quote(&joined));
        }
        let _ = writeln!(out, "---");
    }
}

pub(crate) fn yaml_quote(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!(r#""{escaped}""#)
}
