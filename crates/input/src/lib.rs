//! Declared input: read a file, parse it, validate it once, and report every
//! problem on its file and line.
//!
//! Each format is its own feature. `toml` parses TOML with the `toml` crate,
//! `yaml` parses YAML with `serde-saphyr`, `json` parses strict RFC 8259 JSON,
//! and `jsonc` parses JSON with comments and trailing commas with an own
//! reader that links no parser crate; none needs another.
//! `validate` adds `Input::check` and `Input::load`, which validate with
//! garde. This is the one boundary where a CLI's config enters. Downstream
//! code keeps the validated type and never checks it again. With no format
//! feature the crate is empty.
//!
//! A check that runs after the read, such as one that needs a file the config
//! names, places its problem with a [`FieldPath`] and [`Input::problem_at`],
//! the way the loader places garde's.
//!
//! A text's [`Format`] is chosen, never guessed. [`Input::open`] takes it from
//! the file's extension through the process's [`Formats`] registry,
//! [`Input::open_config`] discovers `.config/<stem>.<ext>` across every
//! registered format, [`Input::locate_config`] and [`Input::resolve_config`]
//! walk upward to the repository root, [`Formats::open`] reads through a
//! registry of the caller's, and [`Input::new_with_format`] takes it for text
//! in memory. With `yaml`, `Input::new` and `Input::read` are YAML.
//!
//! ## The tree, the format trait and the registry
//!
//! `tree` holds the located tree: each node keeps its byte span, each scalar
//! its processed value and style, and each mapping its key and value nodes.
//! `format::Format` is the trait that reads a text into that tree and
//! resolves one scalar for the type a field needs, and `Formats` is the
//! registry a CLI adds its own format to. `TOML`, `YAML`, `JSONC` and `JSON`
//! are the built-in formats, each a value of its feature.
//!
//! An [`Input`] reads its text into that tree once and keeps it. Parsing,
//! placing a problem, listing the top-level entries and checking with garde
//! all work on it, so every format, a CLI's own included, is read, placed and
//! worded the same way.
//!
//! ## The Deserializer, the messages, `Tagged` and `Keyed`
//!
//! `de::deserialize` reads a typed value from a tree, asking the format to
//! resolve each scalar for the type its field needs.
//! A problem is a `format::Fault` with the bytes it sits at, and
//! `Messages` words it, in English by default and in another voice after
//! `set_messages`.
//! [`Tagged`] reads a node's tag beside its value.
//! [`Keyed`] reads an externally tagged enum from one mapping whose
//! [`VariantKey::KEY`] entry names the variant, without serde's content
//! buffer, and serializes back to the same mapping with the key first.
//!
//! ```
//! # #[cfg(feature = "yaml")]
//! # {
//! # fn run() -> Result<(), ctl_input::InputError> {
//! use ctl_input::{Input, Keyed, VariantKey};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Debug, Deserialize, Serialize, PartialEq)]
//! #[serde(rename_all = "lowercase")]
//! enum Source {
//!     Git { url: String, depth: u8 },
//!     Empty,
//! }
//!
//! impl VariantKey for Source {
//!     const KEY: &'static str = "type";
//! }
//!
//! #[derive(Debug, Deserialize, PartialEq)]
//! struct Config {
//!     source: Keyed<Source>,
//! }
//!
//! let config: Config =
//!     Input::new("toy.yaml", "source: {type: git, url: x, depth: '3'}\n").parse()?;
//! assert_eq!(
//!     config.source,
//!     Keyed(Source::Git {
//!         url: "x".to_owned(),
//!         depth: 3,
//!     })
//! );
//! # Ok(())
//! # }
//! # run().unwrap();
//! # }
//! ```
//!
//! ```
//! # #[cfg(all(feature = "yaml", feature = "validate"))]
//! # {
//! use ctl_input::Input;
//! use serde::Deserialize;
//!
//! #[derive(Debug, Deserialize)]
//! struct Config {
//!     name: String,
//! }
//!
//! let config: Config = Input::new("toy.yaml", "name: release\n").parse()?;
//! assert_eq!(config.name, "release");
//!
//! let error = Input::new("toy.yaml", "name: a\nname: b\n")
//!     .parse::<Config>()
//!     .unwrap_err();
//! assert!(error.to_string().starts_with("toy.yaml"));
//! # }
//! # Ok::<(), ctl_input::InputError>(())
//! ```
//!
//! ## Cargo features
#![cfg_attr(
    not(any(
        feature = "yaml",
        feature = "json",
        feature = "jsonc",
        feature = "toml"
    )),
    doc = "",
    doc = "[`FieldPath`]: crate#cargo-features",
    doc = "[`Input::problem_at`]: crate#cargo-features",
    doc = "[`Format`]: crate#cargo-features",
    doc = "[`Formats`]: crate#cargo-features",
    doc = "[`Formats::open`]: crate#cargo-features",
    doc = "[`Input`]: crate#cargo-features",
    doc = "[`Input::open`]: crate#cargo-features",
    doc = "[`Input::open_config`]: crate#cargo-features",
    doc = "[`Input::locate_config`]: crate#cargo-features",
    doc = "[`Input::resolve_config`]: crate#cargo-features",
    doc = "[`Input::new_with_format`]: crate#cargo-features",
    doc = "[`Tagged`]: crate#cargo-features",
    doc = "[`Keyed`]: crate#cargo-features",
    doc = "[`VariantKey::KEY`]: crate#cargo-features"
)]
// ast-grep-ignore: no-stuttering-call
#![doc = document_features::document_features!()]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg(any(
    feature = "yaml",
    feature = "json",
    feature = "jsonc",
    feature = "toml"
))]

#[cfg(feature = "source-context")]
use std::slice;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[cfg(feature = "validate")]
use garde::Validate;
use serde::de::DeserializeOwned;

pub mod de;
mod discover;
mod error;
pub mod format;
mod formats;
mod limits;
pub mod tree;

pub use de::{Keyed, Tagged, VariantKey};
pub use discover::{ConfigSearch, LocatedConfig, RootFallback, SearchBoundary, project_root_of};
#[cfg(feature = "yaml")]
use error::input_error::read_text;
use error::messages::{messages, printable};
#[cfg(feature = "source-context")]
pub use error::{
    input_error::{DEFAULT_SOURCE_CONTEXT_BYTES, SourceExcerpt},
    leading_context::LeadingContext,
};
pub use error::{
    input_error::{InputError, Problem},
    messages::{EnglishMessages, Messages, set_messages},
};
pub use format::Format;
#[cfg(feature = "json")]
pub use format::JSON;
#[cfg(feature = "jsonc")]
pub use format::JSONC;
#[cfg(feature = "toml")]
pub use format::TOML;
#[cfg(feature = "yaml")]
pub use format::YAML;
use format::{Fault, Raise, Reading, Refusal};
pub use formats::{CONFIG_DIR, Formats, default_formats, set_default_formats};
pub use limits::{Limits, Loosened, REPO_FILE, set_default_limits, use_repo_limits};
use tree::kept::Kept;
pub use tree::{
    entries::{Entry, Written},
    field_path::{FieldPath, Place, Step},
};

/// Policy controlling bounded source-excerpt retention on [`InputError`].
#[cfg(feature = "source-context")]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SourceContextPolicy {
    /// Retain zero source buffer bytes on error.
    #[default]
    Disabled,
    /// Retain a line-aligned window capped at this many bytes around failing
    /// spans.
    Bounded(usize),
}

/// A named text, ready to parse and validate.
///
/// The name is usually the file's path, and appears in every problem. Build
/// one with [`Input::new_with_format`] for text in memory, or [`Input::open`]
/// for a file. With `yaml`, `Input::new` and `Input::read` build a YAML
/// one.
#[derive(Clone)]
pub struct Input {
    name: String,
    text: String,
    lines_before: usize,
    limits: Limits,
    #[cfg(feature = "source-context")]
    source_context: SourceContextPolicy,
    format: &'static dyn Format,
    /// The schema fields serde flattens into their parents, which
    /// [`Input::flattened`] declares.
    #[cfg(feature = "validate")]
    flattened: Vec<FieldPath>,
    /// The tree the text was read into, for every operation to share.
    kept: Kept,
}

/// A format has no `Debug`, so it shows by its name, and the kept tree is
/// left out.
impl fmt::Debug for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Input");
        shown
            .field("name", &self.name)
            .field("text", &self.text)
            .field("lines_before", &self.lines_before)
            .field("limits", &self.limits);
        #[cfg(feature = "source-context")]
        shown.field("source_context", &self.source_context);
        shown.field("format", &self.format.name());
        #[cfg(feature = "validate")]
        shown.field("flattened", &self.flattened);
        shown.finish_non_exhaustive()
    }
}

/// Two inputs are equal when they read the same text the same way. A format
/// is compared by its name, and the kept tree is derived from the rest, so
/// placing on one input does not make it differ from its clone.
impl PartialEq for Input {
    fn eq(&self, other: &Self) -> bool {
        let same = self.name == other.name
            && self.text == other.text
            && self.lines_before == other.lines_before
            && self.limits == other.limits
            && self.format.name() == other.format.name();
        #[cfg(feature = "source-context")]
        let same = same && self.source_context == other.source_context;
        #[cfg(feature = "validate")]
        let same = same && self.flattened == other.flattened;
        same
    }
}

impl Eq for Input {}

impl Input {
    /// A YAML input from text already in memory, whatever the extension of
    /// `name`. Set another format with [`Input::format`].
    #[cfg(feature = "yaml")]
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new_with_format(name, text, &YAML)
    }

    /// An input of `format` from text already in memory, whatever the
    /// extension of `name`. The format is any [`Format`], one a CLI wrote
    /// included, and a build needs only its own feature: a build without YAML
    /// builds text in memory with it.
    #[must_use]
    pub fn new_with_format(
        name: impl Into<String>,
        text: impl Into<String>,
        format: &'static dyn Format,
    ) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            lines_before: 0,
            limits: Limits::NONE,
            #[cfg(feature = "source-context")]
            source_context: SourceContextPolicy::Disabled,
            format,
            #[cfg(feature = "validate")]
            flattened: Vec::new(),
            kept: Kept::default(),
        }
    }

    /// Read a YAML file, named by its path, whatever its extension.
    ///
    /// # Errors
    ///
    /// An [`InputError`] with the I/O failure.
    #[cfg(feature = "yaml")]
    pub fn read(path: &Path) -> Result<Self, InputError> {
        let (name, text) = read_text(path)?;
        Ok(Self::new(name, text))
    }

    /// Read a file and take its [`Format`] from its extension, through the
    /// registry the process uses: what [`set_default_formats`] installed, or
    /// else [`Formats::builtin`]. [`Formats::open`] reads through a registry
    /// of the caller's instead.
    ///
    /// # Errors
    ///
    /// An [`InputError`] for an extension [`Formats::of`] refuses, which is
    /// checked before the file is read, or with the I/O failure.
    pub fn open(path: &Path) -> Result<Self, InputError> {
        default_formats().open(path)
    }

    /// Find `<root>/.config/<stem>.<ext>` across every format in the process's
    /// registry, returning `Ok(None)` when absent.
    ///
    /// # Errors
    ///
    /// An [`InputError`] when multiple matching files exist, when the sole
    /// match requires a disabled feature, or on an I/O failure.
    pub fn discover_config(root: &Path, stem: &str) -> Result<Option<PathBuf>, InputError> {
        default_formats().discover(&root.join(CONFIG_DIR), stem)
    }

    /// Discover and open `<root>/.config/<stem>.<ext>` through the process's
    /// registry.
    ///
    /// # Errors
    ///
    /// An [`InputError`] with
    /// [`io::ErrorKind::NotFound`](std::io::ErrorKind::NotFound)
    /// when no matching file exists, when multiple matching files exist, when
    /// the sole match requires a disabled feature, or when reading fails.
    pub fn open_config(root: &Path, stem: &str) -> Result<Self, InputError> {
        default_formats().open_config(root, stem)
    }

    /// Locate a configuration file named `<stem>.<ext>` starting at `start`
    /// through the process's registry according to `search`.
    ///
    /// Returns `Ok(None)` when no matching file exists within the search
    /// boundary.
    ///
    /// # Errors
    ///
    /// An [`InputError`] when multiple config files match in the same
    /// directory, when the sole match requires a disabled feature, or on an I/O
    /// failure.
    pub fn locate_config(
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<Option<LocatedConfig>, InputError> {
        default_formats().locate_config(start, stem, search)
    }

    /// Locate a configuration file named `<stem>.<ext>` through the process's
    /// registry, failing with
    /// [`io::ErrorKind::NotFound`](std::io::ErrorKind::NotFound) when absent.
    ///
    /// # Errors
    ///
    /// An [`InputError`] with `NotFound` when absent, or any conflict,
    /// disabled-feature, or I/O failure from [`Self::locate_config`].
    pub fn find_config(
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<LocatedConfig, InputError> {
        default_formats().find_config(start, stem, search)
    }

    /// Resolve an explicit configuration path or discover `<stem>.<ext>`
    /// through the process's registry according to `search`.
    ///
    /// # Errors
    ///
    /// An [`InputError`] when an explicit path has an unsupported extension or
    /// when discovery fails.
    pub fn resolve_config(
        explicit: Option<&Path>,
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<LocatedConfig, InputError> {
        default_formats().resolve_config(explicit, start, stem, search)
    }

    /// Set how the text is written, over what the constructor took.
    #[must_use]
    pub fn format(mut self, format: &'static dyn Format) -> Self {
        self.format = format;
        self.kept = Kept::default();
        self
    }

    /// The name given at construction, usually the file's path.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The text as read, unchanged.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Split YAML frontmatter from a Markdown body.
    ///
    /// The frontmatter is the text between a first line of `---` and the next
    /// line of `---`. It is YAML whatever this input's format, and problems in
    /// it keep the line numbers of the whole file. The second item is the body
    /// after the closing line. Returns `None` when the text does not start with
    /// a `---` line, or never closes it.
    #[cfg(feature = "yaml")]
    #[must_use]
    pub fn frontmatter(&self) -> Option<(Self, &str)> {
        let text = self.text.strip_prefix('\u{feff}').unwrap_or(&self.text);
        let rest = text
            .strip_prefix("---\n")
            .or_else(|| text.strip_prefix("---\r\n"))?;
        let mut offset: usize = 0;
        for line in rest.split_inclusive('\n') {
            if line.trim_end() == "---" {
                let (matter_text, body) = (rest.get(..offset)?, rest.get(offset + line.len()..)?);
                let mut matter = Self::new_with_format(&self.name, matter_text, &YAML)
                    .limits(self.limits.clone());
                matter.lines_before = self.lines_before + 1;
                #[cfg(feature = "source-context")]
                {
                    matter.source_context = self.source_context;
                }
                #[cfg(feature = "validate")]
                {
                    matter.flattened.clone_from(&self.flattened);
                }
                return Some((matter, body));
            }
            offset += line.len();
        }
        None
    }

    /// Override limits for this input alone, above every other tier. See
    /// [`Limits`] for the order.
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Retain a bounded source excerpt (default
    /// [`DEFAULT_SOURCE_CONTEXT_BYTES`]) on any [`InputError`] produced by this
    /// input so diagnostic renderers can show underlined code snippets.
    #[cfg(feature = "source-context")]
    #[must_use]
    pub const fn with_source_context(mut self) -> Self {
        self.source_context = SourceContextPolicy::Bounded(DEFAULT_SOURCE_CONTEXT_BYTES);
        self
    }

    /// Retain a bounded source excerpt capped at `max_bytes` on errors (`0`
    /// disables retention).
    #[cfg(feature = "source-context")]
    #[must_use]
    pub const fn source_context_bytes(mut self, max_bytes: usize) -> Self {
        self.source_context = if max_bytes == 0 {
            SourceContextPolicy::Disabled
        } else {
            SourceContextPolicy::Bounded(max_bytes)
        };
        self
    }

    /// Disable source excerpt retention on [`InputError`] so failing parses and
    /// checks hold zero source buffer bytes.
    #[cfg(feature = "source-context")]
    #[must_use]
    pub const fn without_source_context(mut self) -> Self {
        self.source_context = SourceContextPolicy::Disabled;
        self
    }

    /// Build an [`InputError`] from CLI-supplied `problems`, attaching a
    /// bounded source excerpt when `source-context` is enabled.
    #[must_use]
    pub fn error_from(&self, problems: impl IntoIterator<Item = Problem>) -> Option<InputError> {
        let error = InputError::try_new(self.name.clone(), problems)?;
        #[cfg(feature = "source-context")]
        {
            let excerpt = self.excerpt_for(&error.problems);
            Some(error.attach_excerpt(excerpt))
        }
        #[cfg(not(feature = "source-context"))]
        Some(error)
    }

    #[cfg(feature = "source-context")]
    pub(crate) fn excerpt_for(&self, problems: &[Problem]) -> Option<SourceExcerpt> {
        let SourceContextPolicy::Bounded(max_bytes) = self.source_context else {
            return None;
        };
        let spans: Vec<_> = problems
            .iter()
            .filter_map(|problem| problem.span.clone())
            .collect();
        SourceExcerpt::extract(&self.text, self.lines_before, &spans, max_bytes)
    }

    /// Parse the text into `T`, without validating it.
    ///
    /// The text is read into the input's tree, which the input keeps for
    /// placing and listing, and `T` is read from that tree. The first problem
    /// found is the one reported, in the order the text is written. The format
    /// decides what a scalar can be: in YAML only `true` and `false` are
    /// booleans, and a TOML string fills only a string. A duplicate key or a
    /// merge key (`<<`) is refused.
    ///
    /// The text must fit the limits in force, decided field by field through
    /// the tiers [`Limits`] lists. TOML and JSON read only
    /// `max_reader_input_bytes`, `max_depth`, and `max_nodes`, because the
    /// other fields name YAML syntax.
    ///
    /// # Errors
    ///
    /// An [`InputError`] with the problem and its line. A limit problem names
    /// the limit, its value, and where to raise it, or, without `yaml`, that
    /// the tool sets it.
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T, InputError> {
        self.parse_within(&limits::effective(&self.limits), Raise::FOR_TEXT)
    }

    /// Lend the root node of the text's tree to `walk`, read as
    /// [`Self::parse`] reads it, and return what `walk` returns.
    ///
    /// The read is strict, under the limits in force, so a duplicate key, a
    /// merge key, a second document and a text past a limit are refused the
    /// same way, each on its line. The node is the tree the input keeps for
    /// placing, lent without a copy. A caller that walks the tree itself, such
    /// as one that turns a document into command-line arguments, places its
    /// own problems with [`Input::place`] and [`Input::place_key`].
    ///
    /// # Errors
    ///
    /// An [`InputError`] with the problem and its line, as [`Self::parse`]
    /// reports it.
    pub fn tree<T>(&self, walk: impl FnOnce(&tree::Node) -> T) -> Result<T, InputError> {
        let limits = limits::effective(&self.limits);
        self.fits(&limits, Raise::FOR_TEXT)?;
        let read = self
            .kept
            .tree(self.format, &self.text, &limits, Reading::Strict);
        match read.as_ref() {
            Ok(root) => Ok(walk(root)),
            Err(refusal) => Err(self.refused(refusal, Raise::FOR_TEXT)),
        }
    }

    /// [`Self::parse`] under exactly `limits`, whatever the tiers say.
    /// `raise` is where a person raises a limit the text goes past.
    fn parse_within<T: DeserializeOwned>(
        &self,
        limits: &Limits,
        raise: Raise,
    ) -> Result<T, InputError> {
        self.fits(limits, raise)?;
        let read = self
            .kept
            .tree(self.format, &self.text, limits, Reading::Strict);
        let tree = read
            .as_ref()
            .as_ref()
            .map_err(|refusal| self.refused(refusal, raise))?;
        de::deserialize(tree, self.format).map_err(|refusal| self.refused(&refusal, raise))
    }

    /// The input's problem for `refusal`, placed on its line and column, and
    /// worded by [`Messages`]. A refusal in a node an alias replayed also
    /// names where its value is defined, counted from the file.
    fn refused(&self, refusal: &Refusal, raise: Raise) -> InputError {
        let fault = if let Fault::Limit {
            name,
            limit,
            raise: _,
        } = refusal.fault().clone()
        {
            Fault::Limit { name, limit, raise }
        } else {
            refusal.fault().clone()
        };
        let mut message = worded(&fault);
        if let Some(defined) = refusal.defined_at() {
            let (line, column) = tree::position(&self.text, defined.start);
            let line = line + self.lines_before;
            message = format!("{message} (defined at line {line}, column {column})");
        }
        let span = refusal.span();
        let place = span
            .as_ref()
            .map(|range| tree::position(&self.text, range.start));
        let problem = Problem {
            line: place.map(|(line, _)| line + self.lines_before),
            column: place.map(|(_, column)| column),
            span,
            field: String::new(),
            message,
        };
        #[cfg(feature = "source-context")]
        {
            let excerpt = self.excerpt_for(slice::from_ref(&problem));
            InputError::one(self.name.clone(), problem).attach_excerpt(excerpt)
        }
        #[cfg(not(feature = "source-context"))]
        InputError::one(self.name.clone(), problem)
    }

    /// Whether the text is within the size `limits` allow.
    fn fits(&self, limits: &Limits, raise: Raise) -> Result<(), InputError> {
        let bounds = limits.bounds();
        if self.text.len() > bounds.input_bytes {
            let fault = Fault::TooLarge {
                bytes: u64::try_from(self.text.len()).unwrap_or(u64::MAX),
                limit: u64::try_from(bounds.input_bytes).unwrap_or(u64::MAX),
                raise,
            };
            return Err(InputError::whole(self.name.clone(), worded(&fault)));
        }
        Ok(())
    }

    /// Parse the text into `T`, then validate it with `T`'s default context.
    ///
    /// # Errors
    ///
    /// As [`Input::parse`] and [`Input::check`].
    #[cfg(feature = "validate")]
    pub fn load<T>(&self) -> Result<T, InputError>
    where
        T: DeserializeOwned + Validate,
        T::Context: Default,
    {
        let value = self.parse::<T>()?;
        self.check(&value, &T::Context::default())?;
        Ok(value)
    }
}

/// The words of `fault` from the process's [`Messages`], with each control
/// character escaped so a name or a value the text wrote cannot move a
/// terminal that prints the problem.
fn worded(fault: &Fault) -> String {
    printable(&messages().message(fault))
}
