//! Temporary fixture trees and declarative git repositories for integration
//! tests.
//!
//! A [`Suite`] owns a temporary directory named after a test suite, and each
//! [`Suite::scenario`] owns a directory inside it. Both directories are removed
//! when dropped, so tests clean up when they go out of scope. Every I/O setup
//! failure panics with the failing path: a broken fixture is a broken test.
//!
//! ## Example
//!
//! ```
//! use ctl_fixture::Suite;
//!
//! let suite = Suite::new("example");
//! let root = suite.scenario("one");
//! let path = root.file("notes/a.md", "hello");
//! assert!(path.starts_with(root.path()));
//! assert_eq!(root.read("notes/a.md"), "hello");
//! ```
//!
//! ## Cargo features
//!
//! Default features are empty and pull only `tempfile`.
//!
//! - `git`: adds [`TestRepo`], [`GitScenario`], and [`BuiltRepo`] for isolated
//!   git repositories materialized from numbered real-extension commit folders
//!   or fluent step chains.
#![cfg_attr(
    not(feature = "git"),
    doc = "",
    doc = "[`TestRepo`]: crate#cargo-features",
    doc = "[`GitScenario`]: crate#cargo-features",
    doc = "[`BuiltRepo`]: crate#cargo-features"
)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![expect(
    clippy::panic,
    reason = "test fixture helpers panic with the failing path on I/O setup errors"
)]

use std::fs;
use std::marker::PhantomData;
use std::path::{Component, Path, PathBuf};

use tempfile::{Builder, TempDir};

#[cfg(feature = "git")]
pub mod git;

#[cfg(feature = "git")]
pub use git::{BuiltRepo, GitScenario, TestRepo};

/// A temporary directory for one test suite.
#[derive(Debug)]
pub struct Suite {
    name: String,
    root: Root<'static>,
}

impl Suite {
    /// Create a fresh directory whose name starts with `name`. Removed when the
    /// suite drops.
    ///
    /// # Panics
    ///
    /// Panics when the system temporary directory cannot create the directory.
    #[must_use]
    #[track_caller]
    pub fn new(name: &str) -> Self {
        let dir = Builder::new()
            .prefix(&format!("{name}-"))
            .tempdir()
            .unwrap_or_else(|error| panic!("create a temporary directory for {name}: {error}"));
        Self {
            name: name.to_owned(),
            root: Root {
                dir,
                suite: PhantomData,
            },
        }
    }

    /// Create a fresh directory for one scenario inside this suite's root.
    ///
    /// The returned [`Root`] borrows the suite so dropping the suite while a
    /// scenario is still alive fails to compile:
    ///
    /// ```compile_fail,E0505
    /// let suite = ctl_fixture::Suite::new("early");
    /// let root = suite.scenario("orphan");
    /// drop(suite);
    /// root.file("a.md", "a");
    /// ```
    ///
    /// # Panics
    ///
    /// Panics when the suite's directory cannot create the scenario directory.
    #[must_use]
    #[track_caller]
    pub fn scenario(&self, name: &str) -> Root<'_> {
        let dir = Builder::new()
            .prefix(&format!("{name}-"))
            .tempdir_in(self.root.path())
            .unwrap_or_else(|error| panic!("create {} scenario {name}: {error}", self.name));
        Root {
            dir,
            suite: PhantomData,
        }
    }

    /// The suite's own directory, which holds every scenario directory.
    #[must_use]
    pub fn root(&self) -> &Root<'static> {
        &self.root
    }
}

/// A temporary directory a test stages files into, alive no longer than its
/// owning [`Suite`].
///
/// Every relative path argument must stay inside this directory; absolute paths
/// and parent-directory segments (`..`) panic.
#[derive(Debug)]
pub struct Root<'suite> {
    dir: TempDir,
    suite: PhantomData<&'suite ()>,
}

impl Root<'_> {
    /// The absolute path of the directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Create a directory at `relative`, including missing parents, and return
    /// its absolute path.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves the root or the directory cannot be
    /// created.
    #[track_caller]
    pub fn dir(&self, relative: impl AsRef<Path>) -> PathBuf {
        let path = self.inside(relative.as_ref());
        fs::create_dir_all(&path)
            .unwrap_or_else(|error| panic!("create {}: {error}", path.display()));
        path
    }

    /// Write `body` to `relative`, creating parent directories, and return its
    /// absolute path.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves the root or the file cannot be written.
    #[track_caller]
    pub fn file(&self, relative: impl AsRef<Path>, body: impl AsRef<[u8]>) -> PathBuf {
        let path = self.inside(relative.as_ref());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
        }
        fs::write(&path, body).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
        path
    }

    /// Copy every file and subdirectory from `source` into this root.
    ///
    /// Existing files at matching relative paths are overwritten. Symlinks are
    /// rejected so fixtures cannot pull files from outside `source`.
    ///
    /// # Panics
    ///
    /// Panics when `source` is not a readable directory, contains a symlink, or
    /// any file cannot be copied.
    #[expect(
        clippy::return_self_not_must_use,
        reason = "callers often invoke copy_fixture_dir for side effects without chaining"
    )]
    #[track_caller]
    pub fn copy_fixture_dir(&self, source: impl AsRef<Path>) -> &Self {
        copy_tree(source.as_ref(), self.path(), &|_| true);
        self
    }

    /// Copy every file and subdirectory from `source` into `target` inside this
    /// root.
    ///
    /// # Panics
    ///
    /// Panics when `target` leaves the root, `source` is not a readable
    /// directory, contains a symlink, or any file cannot be copied.
    #[expect(
        clippy::return_self_not_must_use,
        reason = "callers often invoke copy_fixture_dir_to for side effects without chaining"
    )]
    #[track_caller]
    pub fn copy_fixture_dir_to(&self, source: impl AsRef<Path>, target: impl AsRef<Path>) -> &Self {
        let destination = self.inside(target.as_ref());
        fs::create_dir_all(&destination)
            .unwrap_or_else(|error| panic!("create {}: {error}", destination.display()));
        copy_tree(source.as_ref(), &destination, &|_| true);
        self
    }

    /// Read the file at `relative` as UTF-8 text.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves the root or cannot be read as UTF-8.
    #[must_use]
    #[track_caller]
    pub fn read(&self, relative: impl AsRef<Path>) -> String {
        let path = self.inside(relative.as_ref());
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    /// Read the file at `relative` as raw bytes.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves the root or cannot be read.
    #[must_use]
    #[track_caller]
    pub fn read_bytes(&self, relative: impl AsRef<Path>) -> Vec<u8> {
        let path = self.inside(relative.as_ref());
        fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    /// Return whether `relative` exists inside this root.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves the root.
    #[must_use]
    #[track_caller]
    pub fn exists(&self, relative: impl AsRef<Path>) -> bool {
        self.inside(relative.as_ref()).exists()
    }

    /// Remove a file or directory tree at `relative` inside this root.
    ///
    /// # Panics
    ///
    /// Panics when `relative` leaves or names the root itself, does not exist,
    /// or cannot be removed.
    #[track_caller]
    pub fn remove(&self, relative: impl AsRef<Path>) {
        let path = self.inside(relative.as_ref());
        assert!(
            path != self.path(),
            "refusing to remove fixture root {}",
            self.path().display()
        );
        let metadata = fs::symlink_metadata(&path)
            .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()));
        if metadata.is_dir() {
            fs::remove_dir_all(&path)
                .unwrap_or_else(|error| panic!("remove directory {}: {error}", path.display()));
        } else {
            fs::remove_file(&path)
                .unwrap_or_else(|error| panic!("remove file {}: {error}", path.display()));
        }
    }

    /// Join `relative` onto this directory, rejecting absolute paths and `..`.
    #[track_caller]
    pub(crate) fn inside(&self, relative: &Path) -> PathBuf {
        assert!(
            relative
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
            "{} must stay inside the fixture root",
            relative.display()
        );
        self.path().join(relative)
    }
}

#[track_caller]
pub(crate) fn copy_tree(source: &Path, destination: &Path, include: &dyn Fn(&Path) -> bool) {
    let source_meta = fs::metadata(source)
        .unwrap_or_else(|error| panic!("read fixture directory {}: {error}", source.display()));
    assert!(
        source_meta.is_dir(),
        "fixture source {} is not a directory",
        source.display()
    );
    copy_tree_recursive(source, source, destination, include);
}

#[track_caller]
fn copy_tree_recursive(
    root: &Path,
    current: &Path,
    destination: &Path,
    include: &dyn Fn(&Path) -> bool,
) {
    let entries = fs::read_dir(current)
        .unwrap_or_else(|error| panic!("read directory {}: {error}", current.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| {
            panic!("read directory entry in {}: {error}", current.display())
        });
        let source_path = entry.path();
        let relative = source_path
            .strip_prefix(root)
            .unwrap_or_else(|error| panic!("strip prefix {}: {error}", root.display()));
        if !include(relative) {
            continue;
        }
        let metadata = fs::symlink_metadata(&source_path)
            .unwrap_or_else(|error| panic!("stat {}: {error}", source_path.display()));
        assert!(
            !metadata.file_type().is_symlink(),
            "symlink fixtures are not supported: {}",
            source_path.display()
        );
        let target_path = destination.join(relative);
        if metadata.is_dir() {
            fs::create_dir_all(&target_path)
                .unwrap_or_else(|error| panic!("create {}: {error}", target_path.display()));
            copy_tree_recursive(root, &source_path, destination, include);
        } else {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent)
                    .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
            }
            fs::copy(&source_path, &target_path).unwrap_or_else(|error| {
                panic!(
                    "copy {} to {}: {error}",
                    source_path.display(),
                    target_path.display()
                )
            });
        }
    }
}
