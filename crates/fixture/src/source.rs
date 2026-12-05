//! Declarative handles to committed real-extension fixture files and
//! directories under `<crate>/tests/fixtures/`.

use std::any::type_name;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[cfg(feature = "git")]
use crate::{BuiltRepo, GitScenario, Root};

/// Read-only handle to a committed fixture directory under `tests/fixtures/`.
///
/// Obtain one with [`crate::fixtures!`] (or [`Self::from_manifest_dir`]) so
/// tests never repeat `env!("CARGO_MANIFEST_DIR")` or hand-built paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureDir {
    path: PathBuf,
}

impl FixtureDir {
    /// Open `<manifest_dir>/tests/fixtures`, panicking if it is not a
    /// readable directory.
    ///
    /// Prefer [`crate::fixtures!`] in test code.
    ///
    /// # Panics
    ///
    /// Panics when `<manifest_dir>/tests/fixtures` does not exist or is not a
    /// directory.
    #[must_use]
    #[track_caller]
    pub fn from_manifest_dir(manifest_dir: impl AsRef<Path>) -> Self {
        let root = manifest_dir.as_ref().join("tests/fixtures");
        assert_is_dir(&root);
        Self { path: root }
    }

    /// The absolute path of this fixture directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Open a subdirectory at `relative` inside this fixture directory.
    ///
    /// # Panics
    ///
    /// Panics when `relative` escapes this directory or is not an existing
    /// directory.
    #[must_use]
    #[track_caller]
    pub fn dir(&self, relative: impl AsRef<Path>) -> Self {
        let path = inside(&self.path, relative.as_ref());
        assert_is_dir(&path);
        Self { path }
    }

    /// Open a regular file at `relative` inside this fixture directory.
    ///
    /// # Panics
    ///
    /// Panics when `relative` escapes this directory or is not an existing
    /// file.
    #[must_use]
    #[track_caller]
    pub fn file(&self, relative: impl AsRef<Path>) -> FixtureFile {
        let path = inside(&self.path, relative.as_ref());
        assert_is_file(&path);
        FixtureFile { path }
    }

    /// Read the UTF-8 text of the fixture file at `relative`.
    ///
    /// # Panics
    ///
    /// Panics when `relative` escapes this directory or cannot be read as
    /// UTF-8.
    #[must_use]
    #[track_caller]
    pub fn read(&self, relative: impl AsRef<Path>) -> String {
        self.file(relative).text()
    }

    /// Read the raw bytes of the fixture file at `relative`.
    ///
    /// # Panics
    ///
    /// Panics when `relative` escapes this directory or cannot be read.
    #[must_use]
    #[track_caller]
    pub fn read_bytes(&self, relative: impl AsRef<Path>) -> Vec<u8> {
        self.file(relative).bytes()
    }

    /// Return whether `relative` exists inside this fixture directory.
    ///
    /// # Panics
    ///
    /// Panics when `relative` escapes this directory.
    #[must_use]
    #[track_caller]
    pub fn exists(&self, relative: impl AsRef<Path>) -> bool {
        inside(&self.path, relative.as_ref()).exists()
    }

    /// Materialize this numbered commit directory as an isolated git
    /// repository inside `root`.
    ///
    /// # Panics
    ///
    /// Panics on any [`GitScenario::from_numbered_dir`] failure.
    #[cfg(feature = "git")]
    #[must_use]
    #[track_caller]
    pub fn git_repo<'suite>(&self, root: Root<'suite>) -> BuiltRepo<'suite> {
        GitScenario::from_numbered_dir(root, &self.path)
    }
}

impl AsRef<Path> for FixtureDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

/// Read-only handle to a single committed fixture file under `tests/fixtures/`.
///
/// Obtain one with [`crate::fixture!`] or [`FixtureDir::file`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureFile {
    path: PathBuf,
}

impl FixtureFile {
    /// The absolute path of this fixture file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file name component of this fixture file.
    ///
    /// # Panics
    ///
    /// Panics if the file name is missing or not valid UTF-8.
    #[must_use]
    #[track_caller]
    pub fn name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| panic!("fixture file name is not UTF-8: {}", self.path.display()))
    }

    /// Read the fixture file as UTF-8 text.
    ///
    /// # Panics
    ///
    /// Panics if the file cannot be read as UTF-8.
    #[must_use]
    #[track_caller]
    pub fn text(&self) -> String {
        fs::read_to_string(&self.path)
            .unwrap_or_else(|error| panic!("read fixture {}: {error}", self.path.display()))
    }

    /// Read the fixture file as raw bytes.
    ///
    /// # Panics
    ///
    /// Panics if the file cannot be read.
    #[must_use]
    #[track_caller]
    pub fn bytes(&self) -> Vec<u8> {
        fs::read(&self.path)
            .unwrap_or_else(|error| panic!("read fixture {}: {error}", self.path.display()))
    }
}

impl AsRef<Path> for FixtureFile {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

#[track_caller]
fn inside(root: &Path, relative: &Path) -> PathBuf {
    assert!(
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "{} must stay inside fixture directory {}",
        relative.display(),
        root.display()
    );
    root.join(relative)
}

#[track_caller]
fn assert_is_dir(path: &Path) {
    let meta = fs::metadata(path)
        .unwrap_or_else(|error| panic!("read fixture directory {}: {error}", path.display()));
    assert!(
        meta.is_dir(),
        "fixture path {} is not a directory",
        path.display()
    );
}

#[track_caller]
fn assert_is_file(path: &Path) {
    let meta = fs::metadata(path)
        .unwrap_or_else(|error| panic!("read fixture file {}: {error}", path.display()));
    assert!(
        meta.is_file(),
        "fixture path {} is not a file",
        path.display()
    );
}

/// Macro implementation support; not part of the public API.
#[doc(hidden)]
pub mod __private {
    use super::type_name;

    /// Derive a short, filesystem-safe suite prefix from the enclosing test
    /// function's type name.
    #[must_use]
    pub fn suite_name_for<T>(_: &T) -> String {
        let mut raw = type_name::<T>();
        if let Some(prefix) = raw.strip_suffix("::__ctl_fixture_anchor") {
            raw = prefix;
        }
        while let Some(prefix) = raw.strip_suffix("::{{closure}}") {
            raw = prefix;
        }
        let tail = raw.rsplit("::").next().unwrap_or("suite");
        let sanitized: String = tail
            .chars()
            .map(
                |ch| {
                    if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '-' }
                },
            )
            .take(48)
            .collect();
        if sanitized.is_empty() { "suite".to_owned() } else { sanitized }
    }
}
