//! Declarative JSON Schema registry and byte-drift checker.
//!
//! Each CLI declares its versioned config, ledger, or fragment schemas once
//! through [`SchemaRegistry`] and [`SchemaSpec`]. The registry renders
//! deterministic Draft 2020-12 JSON Schema text from [`schemars::JsonSchema`]
//! types, writes committed or release-asset schema files, and checks them for
//! drift in tests and verification tasks.

use std::collections::HashSet;
use std::error::Error;
use std::fmt::{self, Display};
use std::fs;
use std::io::{self, Error as IoError, ErrorKind};
use std::path::{Component, Path, PathBuf};

pub use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Error as JsonError, Serializer, Value};

/// Indentation used when rendering canonical JSON Schema files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Indent {
    /// Indent each nesting level by a fixed number of ASCII spaces.
    Spaces(usize),
    /// Indent each nesting level with one horizontal tab (`\t`).
    Tab,
}

impl Default for Indent {
    fn default() -> Self {
        Self::Spaces(2)
    }
}

/// Key ordering strategy used when serializing a rendered [`Schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum KeyOrder {
    /// Emit standard JSON Schema keywords first (`$schema`, `$id`, `title`,
    /// `description`, `type`, `properties`, `required`, `$defs`) using
    /// `schemars`'s canonical keyword ordering.
    #[default]
    Canonical,
    /// Sort all object keys alphabetically via `serde_json::Map`.
    Alphabetical,
}

/// One registered JSON Schema and its committed path relative to a repository
/// root.
#[derive(Clone)]
pub struct SchemaSpec {
    name: String,
    committed_path: PathBuf,
    id: Option<String>,
    title: Option<String>,
    indent: Indent,
    key_order: KeyOrder,
    generator: fn() -> Schema,
    transform: Option<fn(&mut Schema)>,
}

impl fmt::Debug for SchemaSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SchemaSpec")
            .field("name", &self.name)
            .field("committed_path", &self.committed_path)
            .field("id", &self.id)
            .field("title", &self.title)
            .field("indent", &self.indent)
            .field("key_order", &self.key_order)
            .field("has_transform", &self.transform.is_some())
            .finish_non_exhaustive()
    }
}

impl SchemaSpec {
    /// Register a schema derived from any [`JsonSchema`] type using
    /// `schemars`'s default Draft 2020-12 generator.
    #[must_use]
    pub fn of<T: JsonSchema>(name: impl Into<String>, committed_path: impl Into<PathBuf>) -> Self {
        Self::from_fn(name, committed_path, || {
            SchemaGenerator::default().into_root_schema_for::<T>()
        })
    }

    /// Register a schema produced by a custom generator function, such as one
    /// configuring custom [`schemars::generate::SchemaSettings`].
    #[must_use]
    pub fn from_fn(
        name: impl Into<String>,
        committed_path: impl Into<PathBuf>,
        generator: fn() -> Schema,
    ) -> Self {
        Self {
            name: name.into(),
            committed_path: committed_path.into(),
            id: None,
            title: None,
            indent: Indent::default(),
            key_order: KeyOrder::default(),
            generator,
            transform: None,
        }
    }

    /// Set the published `$id` URI injected onto the generated root object.
    #[must_use]
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Override the root schema's `title` keyword.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the indentation used when serializing canonical JSON text.
    #[must_use]
    pub const fn with_indent(mut self, indent: Indent) -> Self {
        self.indent = indent;
        self
    }

    /// Set the key ordering strategy used when serializing canonical JSON text.
    #[must_use]
    pub const fn with_key_order(mut self, key_order: KeyOrder) -> Self {
        self.key_order = key_order;
        self
    }

    /// Register a post-processing hook run on the generated [`Schema`] after
    /// `$id` and `title` overrides are applied.
    #[must_use]
    pub const fn with_transform(mut self, transform: fn(&mut Schema)) -> Self {
        self.transform = Some(transform);
        self
    }

    /// Short identifier for this schema registration.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Committed path relative to the repository root.
    #[must_use]
    pub fn committed_path(&self) -> &Path {
        &self.committed_path
    }

    /// Optional `$id` URI configured on this registration.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Optional `title` override configured on this registration.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Configured indentation style.
    #[must_use]
    pub const fn indent(&self) -> Indent {
        self.indent
    }

    /// Configured key ordering strategy.
    #[must_use]
    pub const fn key_order(&self) -> KeyOrder {
        self.key_order
    }

    /// Generate the [`Schema`] value with `$id`, `title`, and any configured
    /// transform applied.
    #[must_use]
    pub fn render_schema(&self) -> Schema {
        let mut schema = (self.generator)();
        if let Some(id) = &self.id {
            schema.insert("$id".to_owned(), Value::String(id.clone()));
        }
        if let Some(title) = &self.title {
            schema.insert("title".to_owned(), Value::String(title.clone()));
        }
        if let Some(transform) = self.transform {
            transform(&mut schema);
        }
        schema
    }

    /// Render the canonical, newline-terminated JSON Schema text.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Serialize`] if `serde_json` cannot serialize the
    /// generated schema.
    pub fn render_json(&self) -> Result<String, SchemaError> {
        let schema = self.render_schema();
        let spaces = match self.indent {
            Indent::Spaces(count) => Some(vec![b' '; count]),
            Indent::Tab => None,
        };
        let indent_bytes: &[u8] = spaces.as_deref().unwrap_or(b"\t");
        let mut out = Vec::new();
        let mut serializer =
            Serializer::with_formatter(&mut out, PrettyFormatter::with_indent(indent_bytes));
        let result = match self.key_order {
            KeyOrder::Canonical => schema.serialize(&mut serializer),
            KeyOrder::Alphabetical => schema.to_value().serialize(&mut serializer),
        };
        result.map_err(|source| SchemaError::Serialize {
            name: self.name.clone(),
            source,
        })?;
        out.push(b'\n');
        String::from_utf8(out).map_err(|err| SchemaError::Serialize {
            name: self.name.clone(),
            source: JsonError::io(IoError::new(ErrorKind::InvalidData, err)),
        })
    }

    /// Write the rendered schema under `repo_root`, creating parent
    /// directories if needed, and return the written path.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Serialize`] if rendering fails or
    /// [`SchemaError::Io`] if creating directories or writing the file fails.
    pub fn write_to(&self, repo_root: impl AsRef<Path>) -> Result<PathBuf, SchemaError> {
        let destination = repo_root.as_ref().join(&self.committed_path);
        let rendered = self.render_json()?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|source| SchemaError::Io {
                name: self.name.clone(),
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::write(&destination, rendered).map_err(|source| SchemaError::Io {
            name: self.name.clone(),
            path: destination.clone(),
            source,
        })?;
        Ok(destination)
    }

    /// Compare the committed file under `repo_root` against the freshly
    /// rendered bytes.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Serialize`] if rendering fails or
    /// [`SchemaError::Io`] if reading an existing file fails for a reason other
    /// than not existing.
    pub fn check(&self, repo_root: impl AsRef<Path>) -> Result<SchemaStatus, SchemaError> {
        let destination = repo_root.as_ref().join(&self.committed_path);
        let expected = self.render_json()?;
        match fs::read_to_string(&destination) {
            Ok(actual) if actual == expected => Ok(SchemaStatus::Current {
                name: self.name.clone(),
                path: destination,
            }),
            Ok(actual) => {
                let (first_diff_line, expected_line, actual_line) =
                    first_difference(&expected, &actual);
                Ok(SchemaStatus::Drifted {
                    name: self.name.clone(),
                    path: destination,
                    first_diff_line,
                    expected_line,
                    actual_line,
                })
            }
            Err(source) if source.kind() == ErrorKind::NotFound => Ok(SchemaStatus::Missing {
                name: self.name.clone(),
                path: destination,
            }),
            Err(source) => Err(SchemaError::Io {
                name: self.name.clone(),
                path: destination,
                source,
            }),
        }
    }
}

/// Comparison result for one schema file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SchemaStatus {
    /// The file on disk matches the rendered schema byte-for-byte.
    Current {
        /// Registered schema name.
        name: String,
        /// Checked file path on disk.
        path: PathBuf,
    },
    /// No file exists at the committed path yet.
    Missing {
        /// Registered schema name.
        name: String,
        /// Expected file path on disk.
        path: PathBuf,
    },
    /// The file exists on disk but differs from the rendered schema.
    Drifted {
        /// Registered schema name.
        name: String,
        /// Checked file path on disk.
        path: PathBuf,
        /// One-based line number of the first differing line.
        first_diff_line: usize,
        /// Rendered line at `first_diff_line`.
        expected_line: String,
        /// On-disk line at `first_diff_line`.
        actual_line: String,
    },
}

impl SchemaStatus {
    /// Whether this schema matches the committed bytes.
    #[must_use]
    pub const fn is_current(&self) -> bool {
        matches!(self, Self::Current { name: _, path: _ })
    }

    /// Registered schema name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Current { name, path: _ }
            | Self::Missing { name, path: _ }
            | Self::Drifted {
                name,
                path: _,
                first_diff_line: _,
                expected_line: _,
                actual_line: _,
            } => name,
        }
    }

    /// Checked path on disk.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Current { name: _, path }
            | Self::Missing { name: _, path }
            | Self::Drifted {
                name: _,
                path,
                first_diff_line: _,
                expected_line: _,
                actual_line: _,
            } => path,
        }
    }
}

/// Result of checking every schema in a [`SchemaRegistry`] against disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftReport {
    statuses: Vec<SchemaStatus>,
}

impl DriftReport {
    /// Every status checked, in registration order.
    #[must_use]
    pub fn statuses(&self) -> &[SchemaStatus] {
        &self.statuses
    }

    /// Whether every registered schema matched its committed file.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.statuses.iter().all(SchemaStatus::is_current)
    }

    /// Iterator over schemas that are missing or drifted.
    pub fn issues(&self) -> impl Iterator<Item = &SchemaStatus> {
        self.statuses.iter().filter(|status| !status.is_current())
    }
}

impl Display for DriftReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_clean() {
            return write!(
                f,
                "all {} schema(s) match committed bytes",
                self.statuses.len()
            );
        }
        writeln!(f, "schema drift detected:")?;
        for status in self.issues() {
            match status {
                SchemaStatus::Missing { name, path } => {
                    writeln!(f, "  - {name}: missing file {}", path.display())?;
                }
                SchemaStatus::Drifted {
                    name,
                    path,
                    first_diff_line,
                    expected_line,
                    actual_line,
                } => {
                    writeln!(
                        f,
                        "  - {name}: {} differs at line {first_diff_line}",
                        path.display()
                    )?;
                    writeln!(f, "    expected: {expected_line}")?;
                    writeln!(f, "    actual:   {actual_line}")?;
                }
                SchemaStatus::Current { name: _, path: _ } => {}
            }
        }
        Ok(())
    }
}

/// Failure while registering, rendering, writing, or checking schemas.
#[derive(Debug)]
#[non_exhaustive]
pub enum SchemaError {
    /// Two registrations in one [`SchemaRegistry`] declared the same name.
    DuplicateName {
        /// Repeated schema name.
        name: String,
    },
    /// Two registrations in one [`SchemaRegistry`] targeted the same path.
    DuplicatePath {
        /// Repeated committed path.
        path: PathBuf,
    },
    /// Serializing a generated schema to JSON failed.
    Serialize {
        /// Registered schema name.
        name: String,
        /// Underlying serialization error.
        source: serde_json::Error,
    },
    /// Reading or writing a schema file failed.
    Io {
        /// Registered schema name.
        name: String,
        /// File or directory path involved in the I/O operation.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// One or more schemas are missing or drifted from their committed files.
    Drift(DriftReport),
}

impl Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateName { name } => {
                write!(f, "duplicate schema registration name '{name}'")
            }
            Self::DuplicatePath { path } => {
                write!(f, "duplicate schema committed path '{}'", path.display())
            }
            Self::Serialize { name, source } => {
                write!(f, "failed to serialize schema '{name}': {source}")
            }
            Self::Io { name, path, source } => {
                write!(
                    f,
                    "I/O failure for schema '{name}' at '{}': {source}",
                    path.display()
                )
            }
            Self::Drift(report) => Display::fmt(report, f),
        }
    }
}

impl Error for SchemaError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Serialize { name: _, source } => Some(source),
            Self::Io {
                name: _,
                path: _,
                source,
            } => Some(source),
            Self::DuplicateName { name: _ } | Self::DuplicatePath { path: _ } | Self::Drift(_) => {
                None
            }
        }
    }
}

/// Ordered registry of a CLI's committed or published JSON Schemas.
#[derive(Debug, Clone, Default)]
pub struct SchemaRegistry {
    specs: Vec<SchemaSpec>,
}

impl SchemaRegistry {
    /// Create an empty schema registry.
    #[must_use]
    pub const fn new() -> Self {
        Self { specs: Vec::new() }
    }

    /// Append one [`SchemaSpec`] in builder style.
    #[must_use]
    pub fn register(mut self, spec: SchemaSpec) -> Self {
        self.specs.push(spec);
        self
    }

    /// Append one [`SchemaSpec`] in place.
    pub fn push(&mut self, spec: SchemaSpec) -> &mut Self {
        self.specs.push(spec);
        self
    }

    /// Registered schemas in insertion order.
    #[must_use]
    pub fn specs(&self) -> &[SchemaSpec] {
        &self.specs
    }

    /// Look up a registered schema by name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&SchemaSpec> {
        self.specs.iter().find(|spec| spec.name == name)
    }

    /// Write every registered schema under `repo_root` and return the written
    /// paths in registration order.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::DuplicateName`] or [`SchemaError::DuplicatePath`]
    /// if the registry contains colliding entries, [`SchemaError::Serialize`]
    /// if rendering fails, or [`SchemaError::Io`] if writing fails.
    pub fn write_all(&self, repo_root: impl AsRef<Path>) -> Result<Vec<PathBuf>, SchemaError> {
        self.validate_unique()?;
        let root = repo_root.as_ref();
        let mut written = Vec::with_capacity(self.specs.len());
        for spec in &self.specs {
            written.push(spec.write_to(root)?);
        }
        Ok(written)
    }

    /// Check every registered schema against its committed file under
    /// `repo_root`.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::DuplicateName`] or [`SchemaError::DuplicatePath`]
    /// if the registry contains colliding entries, [`SchemaError::Serialize`]
    /// if rendering fails, or [`SchemaError::Io`] if reading an existing file
    /// fails.
    pub fn check_all(&self, repo_root: impl AsRef<Path>) -> Result<DriftReport, SchemaError> {
        self.validate_unique()?;
        let root = repo_root.as_ref();
        let mut statuses = Vec::with_capacity(self.specs.len());
        for spec in &self.specs {
            statuses.push(spec.check(root)?);
        }
        Ok(DriftReport { statuses })
    }

    /// Assert that every registered schema matches its committed file on disk.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Drift`] when any schema is missing or out of
    /// date, or any error propagated from [`Self::check_all`].
    pub fn assert_no_drift(&self, repo_root: impl AsRef<Path>) -> Result<(), SchemaError> {
        let report = self.check_all(repo_root)?;
        if report.is_clean() { Ok(()) } else { Err(SchemaError::Drift(report)) }
    }

    fn validate_unique(&self) -> Result<(), SchemaError> {
        let mut names = HashSet::with_capacity(self.specs.len());
        let mut paths = HashSet::with_capacity(self.specs.len());
        for spec in &self.specs {
            if !names.insert(spec.name.as_str()) {
                return Err(SchemaError::DuplicateName {
                    name: spec.name.clone(),
                });
            }
            let normalized = normalize_path(&spec.committed_path);
            if !paths.insert(normalized) {
                return Err(SchemaError::DuplicatePath {
                    path: spec.committed_path.clone(),
                });
            }
        }
        Ok(())
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(parts.last(), Some(Component::Normal(_))) {
                    let _ = parts.pop();
                } else if !matches!(parts.last(), Some(Component::RootDir)) {
                    parts.push(component);
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                parts.push(component);
            }
        }
    }
    parts.into_iter().collect()
}

fn format_diff_line(raw: &str) -> String {
    raw.strip_suffix('\n').map_or_else(
        || {
            raw.strip_suffix('\r').map_or_else(
                || format!("{raw}<no trailing newline>"),
                |cr_body| format!("{cr_body}<CR><no trailing newline>"),
            )
        },
        |body| {
            body.strip_suffix('\r')
                .map_or_else(|| body.to_owned(), |cr_body| format!("{cr_body}<CRLF>"))
        },
    )
}

fn first_difference(expected: &str, actual: &str) -> (usize, String, String) {
    let mut expected_lines = expected.split_inclusive('\n');
    let mut actual_lines = actual.split_inclusive('\n');
    let mut line_number = 1_usize;
    loop {
        match (expected_lines.next(), actual_lines.next()) {
            (Some(exp), Some(act)) if exp == act => {
                line_number = line_number.saturating_add(1);
            }
            (Some(exp), Some(act)) => {
                return (line_number, format_diff_line(exp), format_diff_line(act));
            }
            (Some(exp), None) => {
                return (line_number, format_diff_line(exp), "<eof>".to_owned());
            }
            (None, Some(act)) => {
                return (line_number, "<eof>".to_owned(), format_diff_line(act));
            }
            (None, None) => {
                return (line_number, "<eof>".to_owned(), "<eof>".to_owned());
            }
        }
    }
}
