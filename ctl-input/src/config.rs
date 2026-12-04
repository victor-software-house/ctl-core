//! Repository configuration discovery under `.config/` with optional
//! single-file root configs and strict ambiguity rejection.

use std::path::{Path, PathBuf};
use std::{fs, io};

use super::formats::{Formats, default_formats};
use super::{Input, InputError};

/// The default directory for repository configuration files.
pub const CONFIG_DIR: &str = ".config";

/// Locates a tool's repository configuration under `.config/<name>.<ext>` and
/// optionally at the repository root `<name>.<ext>`.
///
/// Discovery never picks silently between competing files. When more than one
/// candidate exists, [`Self::find`] and [`Self::open`] return an [`InputError`]
/// naming every conflicting path so the caller keeps only one.
///
/// ```
/// # #[cfg(feature = "toml")]
/// # {
/// use std::path::{Path, PathBuf};
///
/// use ctl_input::{ConfigLocator, Formats, TOML};
///
/// let locator = ConfigLocator::new("ver")
///     .allow_root(true)
///     .formats(Formats::empty().add(&TOML));
/// let candidates = locator.candidates(Path::new("repo"));
/// assert_eq!(
///     candidates,
///     [
///         PathBuf::from("repo/.config/ver.toml"),
///         PathBuf::from("repo/ver.toml"),
///     ]
/// );
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct ConfigLocator {
    name: String,
    dir: String,
    allow_root: bool,
    formats: Option<Formats>,
}

impl ConfigLocator {
    /// Locate files named `name` inside [`CONFIG_DIR`] across
    /// [`default_formats`], without checking the repository root.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            dir: CONFIG_DIR.to_owned(),
            allow_root: false,
            formats: None,
        }
    }

    /// Also check `<root>/<name>.<ext>` when `allow` is `true`.
    ///
    /// Finding both `.config/<name>.<ext>` and `<name>.<ext>` still fails as
    /// ambiguous.
    #[must_use]
    pub const fn allow_root(mut self, allow: bool) -> Self {
        self.allow_root = allow;
        self
    }

    /// Override the subdirectory checked before the root.
    ///
    /// Passing an empty string disables the subdirectory search.
    #[must_use]
    pub fn dir(mut self, dir: impl Into<String>) -> Self {
        self.dir = dir.into();
        self
    }

    /// Override the [`Formats`] registry used for candidate extensions and
    /// opening files.
    #[must_use]
    pub fn formats(mut self, formats: Formats) -> Self {
        self.formats = Some(formats);
        self
    }

    /// Candidate paths checked under `root`, ordered with `.toml` first when
    /// registered and subdirectory paths before root paths.
    #[must_use]
    pub fn candidates(&self, root: &Path) -> Vec<PathBuf> {
        let formats = self.active_formats();
        let extensions = ordered_extensions(&formats);
        let mut paths = Vec::new();
        if !self.dir.is_empty() {
            let base = root.join(&self.dir);
            for extension in &extensions {
                let path = base.join(format!("{}.{extension}", self.name));
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        if self.allow_root {
            for extension in &extensions {
                let path = root.join(format!("{}.{extension}", self.name));
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        paths
    }

    /// Find the single matching configuration file under `root`, or `None`
    /// when no candidate exists.
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] when more than one candidate exists, or when
    /// inspecting a candidate fails with an I/O error other than not found.
    pub fn find(&self, root: &Path) -> Result<Option<PathBuf>, InputError> {
        let mut found = Vec::new();
        for candidate in self.candidates(root) {
            match fs::symlink_metadata(&candidate) {
                Ok(_) => found.push(candidate),
                Err(error)
                    if error.kind() == io::ErrorKind::NotFound
                        || error.kind() == io::ErrorKind::NotADirectory => {}
                Err(error) => {
                    return Err(InputError::unread(candidate.display().to_string(), &error));
                }
            }
        }
        let mut iter = found.into_iter();
        let Some(first) = iter.next() else {
            return Ok(None);
        };
        let Some(second) = iter.next() else {
            return Ok(Some(first));
        };
        let mut conflicts = vec![
            display_relative(root, &first),
            display_relative(root, &second),
        ];
        conflicts.extend(iter.map(|path| display_relative(root, &path)));
        Err(InputError::whole(
            first.display().to_string(),
            format!(
                "ambiguous configuration: found {}; keep only one",
                join_list(&conflicts)
            ),
        ))
    }

    /// Find and open the single matching configuration file under `root`, or
    /// `None` when no candidate exists.
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] when [`Self::find`] fails or the matched file
    /// cannot be read.
    pub fn open(&self, root: &Path) -> Result<Option<Input>, InputError> {
        self.find(root)?
            .map(|path| self.active_formats().open(&path))
            .transpose()
    }

    /// Return `explicit` as given when present, or else locate a file under
    /// `root` with [`Self::find`].
    ///
    /// # Errors
    ///
    /// Returns the error [`Self::find`] returns when `explicit` is `None`.
    pub fn resolve(
        &self,
        root: &Path,
        explicit: Option<&Path>,
    ) -> Result<Option<PathBuf>, InputError> {
        explicit.map_or_else(|| self.find(root), |path| Ok(Some(path.to_path_buf())))
    }

    /// Open `explicit` directly when present, or else open the discovered file
    /// under `root` with [`Self::open`].
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] when `explicit` cannot be opened or has an
    /// unsupported extension, or when [`Self::open`] fails.
    pub fn open_or_explicit(
        &self,
        root: &Path,
        explicit: Option<&Path>,
    ) -> Result<Option<Input>, InputError> {
        explicit.map_or_else(
            || self.open(root),
            |path| self.active_formats().open(path).map(Some),
        )
    }

    fn active_formats(&self) -> Formats {
        self.formats.clone().unwrap_or_else(default_formats)
    }
}

fn ordered_extensions(formats: &Formats) -> Vec<&'static str> {
    let mut extensions = Vec::new();
    for extension in formats.extensions() {
        if extension == "toml" && !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    for extension in formats.extensions() {
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    extensions
}

fn display_relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn join_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
