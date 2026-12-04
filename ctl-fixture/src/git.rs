//! Declarative git repository fixtures built over [`Root`].
//!
//! [`TestRepo`] runs the system `git` binary with an isolated configuration and
//! deterministic author and committer metadata. [`GitScenario`] materializes
//! either numbered real-extension commit directories (`01-initial/`,
//! `02-bump/`, ...) or fluent step chains, returning a [`BuiltRepo`] with each
//! step's commit SHA recorded by name.
#![expect(
    clippy::panic,
    reason = "git fixture helpers panic with command and stderr on setup failures"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Root, copy_tree};

const COMMIT_MESSAGE_FILE: &str = ".commit-message";
const REMOVE_LIST_FILE: &str = ".remove";
const TAG_LIST_FILE: &str = ".tag";

/// An isolated git repository backed by a temporary [`Root`].
#[derive(Debug)]
pub struct TestRepo<'suite> {
    root: Root<'suite>,
}

impl<'suite> TestRepo<'suite> {
    /// Initialize a git repository in `root` with `main` as its initial branch.
    ///
    /// # Panics
    ///
    /// Panics if `git init` fails to spawn or exits non-zero.
    #[must_use]
    #[track_caller]
    pub fn init(root: Root<'suite>) -> Self {
        Self::init_branch(root, "main")
    }

    /// Initialize a git repository in `root` with `branch` as its initial
    /// branch.
    ///
    /// # Panics
    ///
    /// Panics if `git init` fails to spawn or exits non-zero.
    #[must_use]
    #[track_caller]
    pub fn init_branch(root: Root<'suite>, branch: &str) -> Self {
        let repo = Self { root };
        repo.git(&["init", "-q", "-b", branch]);
        repo
    }

    /// Borrow the underlying temporary [`Root`].
    #[must_use]
    pub fn root(&self) -> &Root<'suite> {
        &self.root
    }

    /// Absolute path of the repository working tree.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.root.path()
    }

    /// Run `git` with `args` in this repository and return its trimmed stdout.
    ///
    /// User and system git config files are ignored and repository-overriding
    /// `GIT_*` environment variables are cleared so tests stay isolated from
    /// any outer git hook or worktree.
    ///
    /// # Panics
    ///
    /// Panics if `git` fails to spawn, exits non-zero, or emits non-UTF-8
    /// stdout.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers invoke git for side effects and ignore stdout"
    )]
    #[track_caller]
    pub fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(self.path())
            .args(args)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap_or_else(|error| panic!("spawn git {args:?}: {error}"));
        assert!(
            output.status.success(),
            "git {args:?} in {} failed: {}",
            self.path().display(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap_or_else(|error| panic!("git {args:?} stdout is not UTF-8: {error}"))
            .trim()
            .to_owned()
    }

    /// Write `body` to `relative`, creating parent directories.
    ///
    /// # Panics
    ///
    /// Panics if `relative` leaves the root or the file cannot be written.
    #[track_caller]
    pub fn file(&self, relative: impl AsRef<Path>, body: impl AsRef<[u8]>) -> &Self {
        self.root.file(relative, body);
        self
    }

    /// Copy a real-extension fixture directory into the repository root.
    ///
    /// # Panics
    ///
    /// Panics if `source` is not a readable directory or cannot be copied.
    #[track_caller]
    pub fn copy_fixture_dir(&self, source: impl AsRef<Path>) -> &Self {
        self.root.copy_fixture_dir(source);
        self
    }

    /// Copy a real-extension fixture directory into `target` inside the
    /// repository root.
    ///
    /// # Panics
    ///
    /// Panics if `target` leaves the root or `source` cannot be copied.
    #[track_caller]
    pub fn copy_fixture_dir_to(&self, source: impl AsRef<Path>, target: impl AsRef<Path>) -> &Self {
        self.root.copy_fixture_dir_to(source, target);
        self
    }

    /// Remove a file or directory at `relative` inside the repository root.
    ///
    /// # Panics
    ///
    /// Panics if `relative` leaves the root, does not exist, or cannot be
    /// removed.
    #[track_caller]
    pub fn remove(&self, relative: impl AsRef<Path>) -> &Self {
        self.root.remove(relative);
        self
    }

    /// Stage all working-tree changes, create a commit with `subject`, and
    /// return the new commit SHA. An unchanged tree still commits.
    ///
    /// # Panics
    ///
    /// Panics if git staging, committing, or reading `HEAD` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often commit for side effects and ignore the SHA"
    )]
    #[track_caller]
    pub fn commit(&self, subject: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", subject]);
        self.head()
    }

    /// Return the full SHA of `HEAD`.
    ///
    /// # Panics
    ///
    /// Panics if the repository has no commits yet or `git rev-parse` fails.
    #[must_use]
    #[track_caller]
    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    /// Create a lightweight tag `name` at `HEAD`.
    ///
    /// # Panics
    ///
    /// Panics if `git tag` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often invoke fluent git helpers for side effects without chaining"
    )]
    #[track_caller]
    pub fn tag(&self, name: &str) -> &Self {
        self.git(&["tag", name]);
        self
    }

    /// Create an annotated tag `name` with `message` at `HEAD`.
    ///
    /// # Panics
    ///
    /// Panics if `git tag -a` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often invoke fluent git helpers for side effects without chaining"
    )]
    #[track_caller]
    pub fn annotated_tag(&self, name: &str, message: &str) -> &Self {
        self.git(&["tag", "-a", name, "-m", message]);
        self
    }

    /// Create branch `name` pointing at `HEAD` without switching to it.
    ///
    /// # Panics
    ///
    /// Panics if `git branch` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often invoke fluent git helpers for side effects without chaining"
    )]
    #[track_caller]
    pub fn branch(&self, name: &str) -> &Self {
        self.git(&["branch", name]);
        self
    }

    /// Switch the working tree to `rev`.
    ///
    /// # Panics
    ///
    /// Panics if `git checkout` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often invoke fluent git helpers for side effects without chaining"
    )]
    #[track_caller]
    pub fn checkout(&self, rev: &str) -> &Self {
        self.git(&["checkout", "-q", rev]);
        self
    }

    /// Create branch `name` at `HEAD` and switch to it.
    ///
    /// # Panics
    ///
    /// Panics if `git checkout -b` fails.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers often invoke fluent git helpers for side effects without chaining"
    )]
    #[track_caller]
    pub fn checkout_new_branch(&self, name: &str) -> &Self {
        self.git(&["checkout", "-q", "-b", name]);
        self
    }
}

/// A materialized [`TestRepo`] together with the named commit SHAs recorded by
/// a [`GitScenario`].
#[derive(Debug)]
pub struct BuiltRepo<'suite> {
    repo: TestRepo<'suite>,
    shas: BTreeMap<String, String>,
}

impl<'suite> BuiltRepo<'suite> {
    /// Borrow the underlying [`TestRepo`].
    #[must_use]
    pub fn repo(&self) -> &TestRepo<'suite> {
        &self.repo
    }

    /// Borrow the underlying temporary [`Root`].
    #[must_use]
    pub fn root(&self) -> &Root<'suite> {
        self.repo.root()
    }

    /// Absolute path of the repository working tree.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.repo.path()
    }

    /// Return the commit SHA recorded under `name`.
    ///
    /// # Panics
    ///
    /// Panics when `name` was not recorded by the scenario, listing known step
    /// names.
    #[must_use]
    #[track_caller]
    pub fn sha(&self, name: &str) -> &str {
        self.shas.get(name).map_or_else(
            || {
                let known: Vec<&str> = self.shas.keys().map(String::as_str).collect();
                panic!("unknown scenario step {name:?}; recorded steps: {known:?}")
            },
            String::as_str,
        )
    }

    /// All recorded commit SHAs keyed by step name.
    #[must_use]
    pub fn shas(&self) -> &BTreeMap<String, String> {
        &self.shas
    }

    /// Consume the wrapper and return the underlying [`TestRepo`].
    #[must_use]
    pub fn into_repo(self) -> TestRepo<'suite> {
        self.repo
    }
}

/// Declarative builder for multi-commit git fixtures.
///
/// Use [`GitScenario::from_numbered_dir`] to materialize sorted numbered commit
/// folders (`01-initial/`, `02-bump/`, ...) directly from `tests/fixtures/`, or
/// chain [`GitScenario::step`], [`GitScenario::fixture_step`], and
/// [`GitScenario::tag`] before calling [`GitScenario::build`].
#[derive(Debug)]
pub struct GitScenario<'suite> {
    repo: TestRepo<'suite>,
    shas: BTreeMap<String, String>,
}

impl<'suite> GitScenario<'suite> {
    /// Start a scenario in `root` on initial branch `main`.
    ///
    /// # Panics
    ///
    /// Panics if `git init` fails.
    #[must_use]
    #[track_caller]
    pub fn new(root: Root<'suite>) -> Self {
        Self {
            repo: TestRepo::init(root),
            shas: BTreeMap::new(),
        }
    }

    /// Start a scenario in `root` on initial branch `branch`.
    ///
    /// # Panics
    ///
    /// Panics if `git init` fails.
    #[must_use]
    #[track_caller]
    pub fn on_branch(root: Root<'suite>, branch: &str) -> Self {
        Self {
            repo: TestRepo::init_branch(root, branch),
            shas: BTreeMap::new(),
        }
    }

    /// Materialize a complete scenario from numbered subdirectories inside
    /// `dir` on branch `main`.
    ///
    /// # Panics
    ///
    /// Panics if `dir` has no numbered subdirectories or any step fails.
    #[must_use]
    #[track_caller]
    pub fn from_numbered_dir(root: Root<'suite>, dir: impl AsRef<Path>) -> BuiltRepo<'suite> {
        Self::new(root).apply_numbered_dir(dir).build()
    }

    /// Apply every sorted numbered subdirectory (`<digits>-<slug>` or
    /// `<digits>_<slug>`) inside `dir` as one commit each.
    ///
    /// Inside each step folder, optional metadata files control the commit:
    ///
    /// - `.commit-message`: commit subject (defaults to the folder name).
    /// - `.remove`: newline-separated relative paths removed before committing.
    /// - `.tag`: newline-separated lightweight tags created on the commit.
    ///
    /// All other files are copied verbatim into the repository root with their
    /// real extensions preserved.
    ///
    /// # Panics
    ///
    /// Panics if `dir` cannot be read, contains no numbered subdirectories, or
    /// any file operation or git command fails.
    #[must_use]
    #[track_caller]
    pub fn apply_numbered_dir(mut self, dir: impl AsRef<Path>) -> Self {
        let steps = numbered_step_dirs(dir.as_ref());
        assert!(
            !steps.is_empty(),
            "no numbered commit directories found in {}",
            dir.as_ref().display()
        );
        for (name, step_dir) in steps {
            let remove_file = step_dir.join(REMOVE_LIST_FILE);
            if remove_file.is_file() {
                for line in read_non_empty_lines(&remove_file) {
                    self.repo.remove(line);
                }
            }
            copy_tree(&step_dir, self.repo.path(), &|relative| {
                !is_step_metadata(relative)
            });
            let message_file = step_dir.join(COMMIT_MESSAGE_FILE);
            let subject = if message_file.is_file() {
                fs::read_to_string(&message_file)
                    .unwrap_or_else(|error| panic!("read {}: {error}", message_file.display()))
                    .trim()
                    .to_owned()
            } else {
                name.clone()
            };
            let sha = self.repo.commit(&subject);
            let tag_file = step_dir.join(TAG_LIST_FILE);
            if tag_file.is_file() {
                for tag_name in read_non_empty_lines(&tag_file) {
                    self.repo.tag(&tag_name);
                }
            }
            self.record_sha(name, sha);
        }
        self
    }

    /// Run `apply` against the repository, commit with `subject`, and record
    /// the resulting commit SHA under `name`.
    ///
    /// # Panics
    ///
    /// Panics if `name` was already recorded or committing fails.
    #[must_use]
    #[track_caller]
    pub fn step(
        mut self,
        name: impl Into<String>,
        subject: &str,
        apply: impl FnOnce(&TestRepo<'suite>),
    ) -> Self {
        apply(&self.repo);
        let sha = self.repo.commit(subject);
        self.record_sha(name.into(), sha);
        self
    }

    /// Copy `source` into the repository root, commit with `subject`, and
    /// record the resulting commit SHA under `name`.
    ///
    /// # Panics
    ///
    /// Panics if `name` was already recorded, `source` cannot be copied, or
    /// committing fails.
    #[must_use]
    #[track_caller]
    pub fn fixture_step(
        mut self,
        name: impl Into<String>,
        subject: &str,
        source: impl AsRef<Path>,
    ) -> Self {
        self.repo.copy_fixture_dir(source);
        let sha = self.repo.commit(subject);
        self.record_sha(name.into(), sha);
        self
    }

    /// Create a lightweight tag `name` at `HEAD`.
    ///
    /// # Panics
    ///
    /// Panics if `git tag` fails.
    #[must_use]
    #[track_caller]
    pub fn tag(self, name: &str) -> Self {
        self.repo.tag(name);
        self
    }

    /// Create an annotated tag `name` with `message` at `HEAD`.
    ///
    /// # Panics
    ///
    /// Panics if `git tag -a` fails.
    #[must_use]
    #[track_caller]
    pub fn annotated_tag(self, name: &str, message: &str) -> Self {
        self.repo.annotated_tag(name, message);
        self
    }

    /// Create branch `name` at `HEAD` without switching to it.
    ///
    /// # Panics
    ///
    /// Panics if `git branch` fails.
    #[must_use]
    #[track_caller]
    pub fn branch(self, name: &str) -> Self {
        self.repo.branch(name);
        self
    }

    /// Switch the working tree to `rev`.
    ///
    /// # Panics
    ///
    /// Panics if `git checkout` fails.
    #[must_use]
    #[track_caller]
    pub fn checkout(self, rev: &str) -> Self {
        self.repo.checkout(rev);
        self
    }

    /// Create branch `name` at `HEAD` and switch to it.
    ///
    /// # Panics
    ///
    /// Panics if `git checkout -b` fails.
    #[must_use]
    #[track_caller]
    pub fn checkout_new_branch(self, name: &str) -> Self {
        self.repo.checkout_new_branch(name);
        self
    }

    /// Finish the scenario and return the [`BuiltRepo`].
    #[must_use]
    pub fn build(self) -> BuiltRepo<'suite> {
        BuiltRepo {
            repo: self.repo,
            shas: self.shas,
        }
    }

    #[track_caller]
    fn record_sha(&mut self, name: String, sha: String) {
        assert!(
            !self.shas.contains_key(&name),
            "duplicate git scenario step {name:?}"
        );
        self.shas.insert(name, sha);
    }
}

fn is_step_metadata(relative: &Path) -> bool {
    matches!(
        relative.to_str(),
        Some(COMMIT_MESSAGE_FILE | REMOVE_LIST_FILE | TAG_LIST_FILE)
    )
}

#[track_caller]
fn numbered_step_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read scenario directory {}: {error}", dir.display()));
    let mut steps = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| {
            panic!(
                "read entry in scenario directory {}: {error}",
                dir.display()
            )
        });
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_numbered_step_name(&name) {
            steps.push((name, path));
        }
    }
    steps.sort_by(|(left, _), (right, _)| {
        step_number(left)
            .cmp(&step_number(right))
            .then_with(|| left.cmp(right))
    });
    steps
}

fn step_number(name: &str) -> u128 {
    let digit_count = name.bytes().take_while(u8::is_ascii_digit).count();
    name.get(..digit_count)
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(u128::MAX)
}

fn is_numbered_step_name(name: &str) -> bool {
    let digit_count = name.bytes().take_while(u8::is_ascii_digit).count();
    if digit_count == 0 {
        return false;
    }
    matches!(name.as_bytes().get(digit_count), Some(b'-' | b'_'))
}

#[track_caller]
fn read_non_empty_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}
