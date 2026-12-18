//! Upward repository discovery and path resolution for CLI configuration files.

use std::path::{Path, PathBuf};
use std::{env, fs};

use super::formats::{CONFIG_DIR, Formats};
use super::{Input, InputError};

/// Whether discovery falls back to a root-level file outside `.config/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootFallback {
    /// Inspect only `<dir>/.config/<stem>.<ext>`.
    ConfigDirOnly,
    /// Inspect `<dir>/.config/<stem>.<ext>` and `<dir>/<stem>.<ext>`, failing
    /// closed when both exist in the same directory.
    AllowRoot,
}

/// Where upward directory traversal stops when looking for configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchBoundary {
    /// Inspect only the starting directory.
    CurrentDirOnly,
    /// Walk upward from the starting directory until a directory holding
    /// `.git` (directory or worktree file), `$HOME` (unless owned `.git` is
    /// present), the temp root, a foreign-owned ancestor, or the filesystem
    /// root.
    GitOrFsRoot,
}

/// Options controlling how project configuration files are located.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigSearch {
    root_fallback: RootFallback,
    boundary: SearchBoundary,
}

impl ConfigSearch {
    /// Search from the starting directory upward to the repository boundary,
    /// accepting either `.config/<stem>.<ext>` or `<stem>.<ext>`.
    #[must_use]
    pub const fn project() -> Self {
        Self {
            root_fallback: RootFallback::AllowRoot,
            boundary: SearchBoundary::GitOrFsRoot,
        }
    }

    /// Search from the starting directory upward to the repository boundary,
    /// accepting only `.config/<stem>.<ext>`.
    #[must_use]
    pub const fn config_dir_only() -> Self {
        Self {
            root_fallback: RootFallback::ConfigDirOnly,
            boundary: SearchBoundary::GitOrFsRoot,
        }
    }

    /// Search only the starting directory with the chosen fallback policy.
    #[must_use]
    pub const fn in_dir(root_fallback: RootFallback) -> Self {
        Self {
            root_fallback,
            boundary: SearchBoundary::CurrentDirOnly,
        }
    }

    /// Return a copy of these search options using `root_fallback`.
    #[must_use]
    pub const fn with_root_fallback(self, root_fallback: RootFallback) -> Self {
        Self {
            root_fallback,
            ..self
        }
    }

    /// Return a copy of these search options using `boundary`.
    #[must_use]
    pub const fn with_boundary(self, boundary: SearchBoundary) -> Self {
        Self { boundary, ..self }
    }

    /// The fallback policy for `<dir>/<stem>.<ext>` outside `.config/`.
    #[must_use]
    pub const fn root_fallback(self) -> RootFallback {
        self.root_fallback
    }

    /// The upward traversal boundary.
    #[must_use]
    pub const fn boundary(self) -> SearchBoundary {
        self.boundary
    }
}

/// A located configuration file together with the project root that owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedConfig {
    path: PathBuf,
    root: PathBuf,
}

impl LocatedConfig {
    /// Path to the located configuration file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Project root directory owning the configuration file.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Consume `self`, returning `(path, root)`.
    #[must_use]
    pub fn into_parts(self) -> (PathBuf, PathBuf) {
        (self.path, self.root)
    }
}

/// Derive the project root owning `config_path`.
///
/// When `config_path` sits directly inside a `.config` folder, returns the
/// folder above `.config`; otherwise returns the file's parent directory.
#[must_use]
pub fn project_root_of(config_path: &Path) -> PathBuf {
    let Some(parent) = config_path.parent() else {
        return PathBuf::from(".");
    };
    let root = if parent.file_name().is_some_and(|name| name == CONFIG_DIR) {
        parent.parent().unwrap_or(Path::new("."))
    } else {
        parent
    };
    if root.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        root.to_path_buf()
    }
}

impl Formats {
    /// Locate a configuration file named `<stem>.<ext>` starting at `start`
    /// according to `search`.
    ///
    /// Returns `Ok(None)` when no matching file exists within the search
    /// boundary.
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] when `start` cannot be canonicalized, when
    /// multiple config files match in the same directory (including both
    /// `.config/<stem>.<ext>` and `<stem>.<ext>`), when the sole match requires
    /// a disabled feature, or when probing the filesystem fails.
    pub fn locate_config(
        &self,
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<Option<LocatedConfig>, InputError> {
        let canonical_start = fs::canonicalize(start)
            .map_err(|error| InputError::unread(start.display().to_string(), &error))?;
        let boundaries = SearchStopRoots::detect(&canonical_start);
        self.locate_config_with(&canonical_start, stem, search, &boundaries)
    }

    fn locate_config_with(
        &self,
        canonical_start: &Path,
        stem: &str,
        search: ConfigSearch,
        boundaries: &SearchStopRoots,
    ) -> Result<Option<LocatedConfig>, InputError> {
        let mut cursor = Some(canonical_start);
        while let Some(dir) = cursor {
            match search.boundary {
                SearchBoundary::CurrentDirOnly => {
                    return self.probe_dir(dir, stem, search.root_fallback);
                }
                SearchBoundary::GitOrFsRoot => {
                    let position = if dir == canonical_start {
                        WalkPosition::Start
                    } else {
                        WalkPosition::Ancestor
                    };
                    let marker = dir.join(".git");
                    let git = match marker.try_exists() {
                        Ok(true) => GitPresence::Present,
                        Ok(false) => GitPresence::Absent,
                        Err(error) => {
                            return Err(InputError::unread(marker.display().to_string(), &error));
                        }
                    };
                    if !boundaries.should_probe(dir, &marker, position, git) {
                        break;
                    }
                    if let Some(found) = self.probe_dir(dir, stem, search.root_fallback)? {
                        return Ok(Some(found));
                    }
                    if git == GitPresence::Present {
                        break;
                    }
                    cursor = dir.parent();
                }
            }
        }
        Ok(None)
    }

    /// Locate a configuration file named `<stem>.<ext>`, failing with
    /// [`io::ErrorKind::NotFound`](std::io::ErrorKind::NotFound) when absent.
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] with `NotFound` when no matching file exists,
    /// or any conflict, disabled-feature, or I/O error from
    /// [`Self::locate_config`].
    pub fn find_config(
        &self,
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<LocatedConfig, InputError> {
        if let Some(found) = self.locate_config(start, stem, search)? {
            return Ok(found);
        }
        Err(self.not_found_error(&start.join(CONFIG_DIR), stem))
    }

    /// Resolve an explicit configuration path or discover `<stem>.<ext>` using
    /// `search`.
    ///
    /// When `explicit` is `Some(path)`, checks that `self` supports its file
    /// extension and derives its project root via [`project_root_of`].
    ///
    /// # Errors
    ///
    /// Returns an [`InputError`] if an explicit path has an unsupported
    /// extension or if discovery fails via [`Self::find_config`].
    pub fn resolve_config(
        &self,
        explicit: Option<&Path>,
        start: &Path,
        stem: &str,
        search: ConfigSearch,
    ) -> Result<LocatedConfig, InputError> {
        if let Some(path) = explicit {
            let _ = self.of(path)?;
            return Ok(LocatedConfig {
                path: path.to_path_buf(),
                root: project_root_of(path),
            });
        }
        self.find_config(start, stem, search)
    }

    /// Open a previously located configuration file through this registry.
    ///
    /// # Errors
    ///
    /// Returns any [`InputError`] reported by [`Self::open`].
    pub fn open_located(&self, located: &LocatedConfig) -> Result<Input, InputError> {
        self.open(located.path())
    }

    fn probe_dir(
        &self,
        dir: &Path,
        stem: &str,
        fallback: RootFallback,
    ) -> Result<Option<LocatedConfig>, InputError> {
        let in_config_dir = self.discover(&dir.join(CONFIG_DIR), stem)?;
        let at_root = match fallback {
            RootFallback::ConfigDirOnly => None,
            RootFallback::AllowRoot => self.discover(dir, stem)?,
        };
        match (in_config_dir, at_root) {
            (Some(first), Some(second)) => Err(InputError::whole(
                dir.join(stem).display().to_string(),
                format!(
                    "multiple config files found: {}, {}; keep only one",
                    first.display(),
                    second.display()
                ),
            )),
            (Some(path), None) | (None, Some(path)) => Ok(Some(LocatedConfig {
                path,
                root: dir.to_path_buf(),
            })),
            (None, None) => Ok(None),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkPosition {
    Start,
    Ancestor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GitPresence {
    Present,
    Absent,
}

struct SearchStopRoots {
    home: Option<PathBuf>,
    temp: Option<PathBuf>,
    #[cfg(unix)]
    process_uid: Option<u32>,
}

impl SearchStopRoots {
    fn detect(canonical_start: &Path) -> Self {
        let home = env::var_os("HOME")
            .filter(|raw| !raw.is_empty())
            .and_then(|raw| fs::canonicalize(raw).ok());
        let temp = fs::canonicalize(env::temp_dir()).ok();
        #[cfg(unix)]
        let process_uid = proc_self_euid().or_else(|| dir_uid(canonical_start));
        Self {
            home,
            temp,
            #[cfg(unix)]
            process_uid,
        }
    }

    fn should_probe(
        &self,
        dir: &Path,
        marker: &Path,
        position: WalkPosition,
        git: GitPresence,
    ) -> bool {
        if position == WalkPosition::Start {
            return true;
        }
        if dir.parent().is_none() || self.temp.as_deref() == Some(dir) {
            return false;
        }
        #[cfg(unix)]
        if let (Some(expected), Some(actual)) = (self.process_uid, dir_uid(dir))
            && actual != expected
        {
            return false;
        }
        if self.home.as_deref() == Some(dir) {
            if git != GitPresence::Present {
                return false;
            }
            #[cfg(unix)]
            if let Some(expected) = self.process_uid
                && dir_uid(marker) != Some(expected)
            {
                return false;
            }
            return true;
        }
        let _ = marker;
        true
    }
}

#[cfg(unix)]
fn proc_self_euid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().nth(1)?.parse().ok();
        }
    }
    None
}

#[cfg(unix)]
fn dir_uid(path: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt as _;

    fs::symlink_metadata(path).ok().map(|meta| meta.uid())
}

#[cfg(test)]
mod tests;
