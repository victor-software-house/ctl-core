//! Configurable CLI surface runner (`SurfaceRunner`) and snapshot test macros
//! (`assert_surface_snapshots!`, `surface_snapshot_tests!`).
//!
//! Pair these helpers with `ctl_core::catalog::SurfaceCrawl` and
//! `App::surface_cases` to snapshot `--help`, `<cli> skill` (all tiers and
//! every declared topic), `<cli> describe`, `--usage-spec`, and shell
//! completions with zero boilerplate.

use std::fmt;
use std::path::{Path, PathBuf};

use bok::Builder;
use bok::state::CanAssign;
use surface_runner_builder::members as runner_members;

use crate::command::{assert_no_ansi_bytes, cli_command};

type InProcessHandler = Box<dyn Fn(&[String]) -> String>;
type OutputRedactor = Box<dyn Fn(String) -> String>;

/// Whether [`SurfaceRunner`] asserts that captured stdout contains zero ANSI
/// escape bytes (`0x1b`).
///
/// Closed set: ANSI escapes are either forbidden (the default for deterministic
/// surface snapshots) or allowed.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AnsiPolicy {
    /// Panic if stdout contains any `0x1b` byte (the default).
    #[default]
    Forbid,
    /// Allow ANSI escape sequences in captured stdout.
    Allow,
}

/// How [`SurfaceRunner`] executes each crawled CLI invocation.
pub enum SurfaceTarget {
    /// Spawn the compiled CLI binary at this path through [`cli_command`] with
    /// ambient colour, width, CI, and agent environment variables scrubbed.
    Binary(PathBuf),
    /// Execute in-process via a closure receiving `argv` (arguments after the
    /// binary name) and returning rendered stdout.
    InProcess(InProcessHandler),
}

impl fmt::Debug for SurfaceTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(path) => f.debug_tuple("Binary").field(path).finish(),
            Self::InProcess(_) => f.write_str("InProcess(<fn>)"),
        }
    }
}

/// Configurable executor and normalizer for CLI surface snapshot tests.
///
/// Build one with [`Self::builder`] using either `.binary(path)` or
/// `.in_process(closure)`:
///
/// ```no_run
/// use ctl_fixture::SurfaceRunner;
///
/// let runner = SurfaceRunner::builder()
///     .binary("/path/to/mycli")
///     .columns(80)
///     .redact_version("1.2.3")
///     .build();
/// ```
#[derive(Builder)]
#[bok(state_mod = "surface_runner_builder")]
pub struct SurfaceRunner {
    #[bok(field)]
    envs: Vec<(String, String)>,
    #[bok(field)]
    redactors: Vec<OutputRedactor>,
    /// Execution backend (set via `.binary(...)`, `.in_process(...)`, or
    /// `.target(...)`).
    target: SurfaceTarget,
    /// Optional working directory for subprocess invocations.
    cwd: Option<PathBuf>,
    /// Optional `COLUMNS` width override for subprocess invocations.
    columns: Option<u16>,
    /// Whether captured stdout must contain zero ANSI escape bytes.
    #[bok(default)]
    ansi: AnsiPolicy,
    /// Optional crate version string (for example `env!("CARGO_PKG_VERSION")`)
    /// normalized to `<VERSION>` in skill sentinels and `describe` JSON so
    /// version bumps do not churn snapshots.
    redact_version: Option<String>,
}

impl fmt::Debug for SurfaceRunner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SurfaceRunner")
            .field("target", &self.target)
            .field("cwd", &self.cwd)
            .field("envs", &self.envs)
            .field("columns", &self.columns)
            .field("ansi", &self.ansi)
            .field("redact_version", &self.redact_version)
            .field("redactors_count", &self.redactors.len())
            .finish()
    }
}

impl<S: surface_runner_builder::State> SurfaceRunnerBuilder<S> {
    /// Execute each invocation by spawning the CLI binary at `path` through
    /// [`cli_command`].
    pub fn binary(
        self,
        path: impl Into<PathBuf>,
    ) -> SurfaceRunnerBuilder<surface_runner_builder::SetTarget<S>>
    where
        S::Target: CanAssign<runner_members::Target>,
    {
        self.target(SurfaceTarget::Binary(path.into()))
    }

    /// Execute each invocation in-process through `handler`, receiving the
    /// argument slice after the binary name and returning rendered stdout.
    pub fn in_process(
        self,
        handler: impl Fn(&[String]) -> String + 'static,
    ) -> SurfaceRunnerBuilder<surface_runner_builder::SetTarget<S>>
    where
        S::Target: CanAssign<runner_members::Target>,
    {
        self.target(SurfaceTarget::InProcess(Box::new(handler)))
    }

    /// Add one environment variable for subprocess invocations (applied after
    /// ambient environment scrubbing).
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.envs.push((key.into(), value.into()));
        self
    }

    /// Add multiple environment variables for subprocess invocations (applied
    /// after ambient environment scrubbing).
    pub fn envs(
        mut self,
        vars: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        self.envs
            .extend(vars.into_iter().map(|(k, v)| (k.into(), v.into())));
        self
    }

    /// Append a custom output normalizer applied after built-in version
    /// redaction.
    pub fn redact(mut self, redactor: impl Fn(String) -> String + 'static) -> Self {
        self.redactors.push(Box::new(redactor));
        self
    }
}

impl SurfaceRunner {
    /// Execute one surface invocation with `argv` (arguments after the binary
    /// name), verify clean exit, empty stderr, and [`AnsiPolicy`], and return
    /// normalized stdout.
    ///
    /// # Panics
    ///
    /// Panics if spawning fails, the process exits non-zero, stderr is
    /// non-empty, stdout is not valid UTF-8, or stdout contains ANSI escape
    /// bytes under [`AnsiPolicy::Forbid`].
    #[must_use]
    #[track_caller]
    pub fn run_argv(&self, argv: &[String]) -> String {
        let mut stdout = match &self.target {
            SurfaceTarget::Binary(path) => self.run_binary(path, argv),
            SurfaceTarget::InProcess(handler) => {
                let text = handler(argv);
                if self.ansi == AnsiPolicy::Forbid {
                    assert_no_ansi_bytes("stdout", text.as_bytes());
                }
                text
            }
        };
        if let Some(version) = self.redact_version.as_deref().filter(|v| !v.is_empty()) {
            stdout = normalize_version(stdout, version);
        }
        for redactor in &self.redactors {
            stdout = redactor(stdout);
        }
        stdout
    }

    /// Convenience wrapper over [`Self::run_argv`] accepting any iterator of
    /// string-like arguments.
    ///
    /// # Panics
    ///
    /// Panics under the same conditions as [`Self::run_argv`].
    #[must_use]
    #[track_caller]
    pub fn run(&self, argv: impl IntoIterator<Item = impl Into<String>>) -> String {
        let collected: Vec<String> = argv.into_iter().map(Into::into).collect();
        self.run_argv(&collected)
    }

    #[track_caller]
    fn run_binary(&self, path: &Path, argv: &[String]) -> String {
        let mut command = cli_command(path);
        if let Some(cwd) = &self.cwd {
            command.current_dir(cwd);
        }
        if let Some(columns) = self.columns {
            command.env("COLUMNS", columns.to_string());
        }
        for (key, value) in &self.envs {
            command.env(key, value);
        }
        command.args(argv);
        let output = command
            .output()
            .unwrap_or_else(|error| panic!("spawn `{}` with {argv:?}: {error}", path.display()));
        assert!(
            output.status.success(),
            "surface command `{}` {argv:?} exited with {} (stdout={:?}, stderr={:?})",
            path.display(),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        assert!(
            output.stderr.is_empty(),
            "surface command `{}` {argv:?} wrote unexpected stderr: {:?}",
            path.display(),
            String::from_utf8_lossy(&output.stderr),
        );
        if self.ansi == AnsiPolicy::Forbid {
            assert_no_ansi_bytes("stdout", &output.stdout);
        }
        String::from_utf8(output.stdout).unwrap_or_else(|error| {
            panic!(
                "surface command `{}` {argv:?} wrote non-UTF-8 stdout: {error}",
                path.display()
            )
        })
    }
}

/// Replace known runtime binary-version occurrences (skill end-of-guide/topic
/// sentinels and `describe` JSON `version` fields) with `<VERSION>` so patch
/// and prerelease bumps do not churn surface snapshots.
#[must_use]
pub fn normalize_version(text: String, version: &str) -> String {
    if version.is_empty() {
        return text;
    }
    let guide_from = format!("end of guide v{version}");
    let topic_from = format!("end of topic v{version}");
    let json_pretty_from = format!(r#""version": "{version}""#);
    let json_compact_from = format!(r#""version":"{version}""#);
    text.replace(&guide_from, "end of guide v<VERSION>")
        .replace(&topic_from, "end of topic v<VERSION>")
        .replace(&json_pretty_from, r#""version": "<VERSION>""#)
        .replace(&json_compact_from, r#""version":"<VERSION>""#)
}

/// Snapshot every surface case produced by `cases` through `runner` inside an
/// `insta::Settings` block.
///
/// Defaults to `snapshot_dir: "snapshots/surface"` and `prepend_module: false`
/// so snapshot filenames stay clean and direct (`skill_stub.snap`,
/// `skill_guide.snap`, `skill_topic_<slug>.snap`, `help_root_long.snap`,
/// `describe_root.snap`). Import directly rather than qualifying the crate
/// name:
///
/// ```ignore
/// use ctl_fixture::{SurfaceRunner, assert_surface_snapshots};
///
/// assert_surface_snapshots! {
///     runner: runner,
///     cases: app.surface_cases(&SurfaceCrawl::skill_only()),
/// };
/// ```
#[macro_export]
macro_rules! assert_surface_snapshots {
    (runner: $runner:expr,cases: $cases:expr $(,)?) => {
        $crate::assert_surface_snapshots! {
            runner: $runner,
            cases: $cases,
            snapshot_dir: "snapshots/surface",
            prepend_module: false,
        }
    };
    (runner: $runner:expr,cases: $cases:expr,snapshot_dir: $dir:expr $(,)?) => {
        $crate::assert_surface_snapshots! {
            runner: $runner,
            cases: $cases,
            snapshot_dir: $dir,
            prepend_module: false,
        }
    };
    (runner: $runner:expr,cases: $cases:expr,prepend_module: $prepend:expr $(,)?) => {
        $crate::assert_surface_snapshots! {
            runner: $runner,
            cases: $cases,
            snapshot_dir: "snapshots/surface",
            prepend_module: $prepend,
        }
    };
    (
        runner:
        $runner:expr,cases:
        $cases:expr,snapshot_dir:
        $dir:expr,prepend_module:
        $prepend:expr $(,)?
    ) => {{
        let __ctl_runner = &$runner;
        let mut __ctl_settings = ::insta::Settings::clone_current();
        __ctl_settings.set_snapshot_path($dir);
        __ctl_settings.set_prepend_module_to_snapshot($prepend);
        __ctl_settings.bind(|| {
            for __ctl_case in $cases {
                let __ctl_rendered = __ctl_runner.run_argv(&__ctl_case.argv);
                ::insta::assert_snapshot!(__ctl_case.name.as_str(), __ctl_rendered);
            }
        });
    }};
}

/// Generate a complete, cleanly grouped CLI surface snapshot test suite from
/// `app` and `runner` (with configurable `crawl`, `snapshot_dir`,
/// `prepend_module`, and `verify_skill`).
///
/// Import directly at the top of an integration test module:
///
/// ```ignore
/// use ctl_fixture::{SurfaceRunner, surface_snapshot_tests};
///
/// surface_snapshot_tests! {
///     app: build_app(),
///     runner: SurfaceRunner::builder()
///         .binary(env!("CARGO_BIN_EXE_mycli"))
///         .redact_version(env!("CARGO_PKG_VERSION"))
///         .build(),
/// }
/// ```
///
/// Expands to focused `#[test]` items:
///
/// - `surface_skill_contract` (unless `verify_skill: false`), verifying
///   `App::verify_skill` and `App::verify_skill_stub` against `skill --stub`
/// - `surface_help_snapshots` (root `-h`/`--help` and visible subcommands)
/// - `surface_skill_snapshots` (`--stub`, guide, `--frontmatter`, `--full`,
///   `--topics`, and every declared topic)
/// - `surface_describe_snapshots` (`describe --format json`)
/// - `surface_extra_snapshots` (`--usage-spec`, completions, custom cases)
#[macro_export]
macro_rules! surface_snapshot_tests {
    ($($tt:tt)*) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [],
                runner: [],
                crawl: [::ctl_core::catalog::SurfaceCrawl::default()],
                snapshot_dir: ["snapshots/surface"],
                prepend_module: [false],
                verify_skill: [true],
            }
            @rest { $($tt)* }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __surface_snapshot_tests_parse {
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { app: $val:expr $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$val],
                runner: [$($runner)*],
                crawl: [$($crawl)*],
                snapshot_dir: [$($dir)*],
                prepend_module: [$($prepend)*],
                verify_skill: [$($verify)*],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { runner: $val:expr $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$($app)*],
                runner: [$val],
                crawl: [$($crawl)*],
                snapshot_dir: [$($dir)*],
                prepend_module: [$($prepend)*],
                verify_skill: [$($verify)*],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { crawl: $val:expr $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$($app)*],
                runner: [$($runner)*],
                crawl: [$val],
                snapshot_dir: [$($dir)*],
                prepend_module: [$($prepend)*],
                verify_skill: [$($verify)*],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { snapshot_dir: $val:expr $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$($app)*],
                runner: [$($runner)*],
                crawl: [$($crawl)*],
                snapshot_dir: [$val],
                prepend_module: [$($prepend)*],
                verify_skill: [$($verify)*],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { prepend_module: $val:expr $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$($app)*],
                runner: [$($runner)*],
                crawl: [$($crawl)*],
                snapshot_dir: [$($dir)*],
                prepend_module: [$val],
                verify_skill: [$($verify)*],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$($app:tt)*],
            runner: [$($runner:tt)*],
            crawl: [$($crawl:tt)*],
            snapshot_dir: [$($dir:tt)*],
            prepend_module: [$($prepend:tt)*],
            verify_skill: [$($verify:tt)*],
        }
        @rest { verify_skill: $val:tt $(, $($rest:tt)*)? }
    ) => {
        $crate::__surface_snapshot_tests_parse! {
            @state {
                app: [$($app)*],
                runner: [$($runner)*],
                crawl: [$($crawl)*],
                snapshot_dir: [$($dir)*],
                prepend_module: [$($prepend)*],
                verify_skill: [$val],
            }
            @rest { $($($rest)*)? }
        }
    };
    (
        @state {
            app: [$app:expr],
            runner: [$runner:expr],
            crawl: [$crawl:expr],
            snapshot_dir: [$dir:expr],
            prepend_module: [$prepend:expr],
            verify_skill: [$verify:tt],
        }
        @rest {}
    ) => {
        $crate::__surface_snapshot_tests_contract!($verify, $app, $runner);

        #[test]
        fn surface_help_snapshots() {
            let __ctl_app = $app;
            let __ctl_crawl = $crawl;
            let __ctl_cases: ::std::vec::Vec<_> = __ctl_app
                .surface_cases(&__ctl_crawl)
                .into_iter()
                .filter(|__ctl_case| __ctl_case.group == ::ctl_core::catalog::SurfaceGroup::Help)
                .collect();
            $crate::assert_surface_snapshots! {
                runner: $runner,
                cases: __ctl_cases,
                snapshot_dir: $dir,
                prepend_module: $prepend,
            };
        }

        #[test]
        fn surface_skill_snapshots() {
            let __ctl_app = $app;
            let __ctl_crawl = $crawl;
            let __ctl_cases: ::std::vec::Vec<_> = __ctl_app
                .surface_cases(&__ctl_crawl)
                .into_iter()
                .filter(|__ctl_case| __ctl_case.group == ::ctl_core::catalog::SurfaceGroup::Skill)
                .collect();
            $crate::assert_surface_snapshots! {
                runner: $runner,
                cases: __ctl_cases,
                snapshot_dir: $dir,
                prepend_module: $prepend,
            };
        }

        #[test]
        fn surface_describe_snapshots() {
            let __ctl_app = $app;
            let __ctl_crawl = $crawl;
            let __ctl_cases: ::std::vec::Vec<_> = __ctl_app
                .surface_cases(&__ctl_crawl)
                .into_iter()
                .filter(|__ctl_case| {
                    __ctl_case.group == ::ctl_core::catalog::SurfaceGroup::Describe
                })
                .collect();
            $crate::assert_surface_snapshots! {
                runner: $runner,
                cases: __ctl_cases,
                snapshot_dir: $dir,
                prepend_module: $prepend,
            };
        }

        #[test]
        fn surface_extra_snapshots() {
            let __ctl_app = $app;
            let __ctl_crawl = $crawl;
            let __ctl_cases: ::std::vec::Vec<_> = __ctl_app
                .surface_cases(&__ctl_crawl)
                .into_iter()
                .filter(|__ctl_case| {
                    ::core::matches!(
                        __ctl_case.group,
                        ::ctl_core::catalog::SurfaceGroup::UsageSpec
                            | ::ctl_core::catalog::SurfaceGroup::Completion
                            | ::ctl_core::catalog::SurfaceGroup::Custom
                    )
                })
                .collect();
            $crate::assert_surface_snapshots! {
                runner: $runner,
                cases: __ctl_cases,
                snapshot_dir: $dir,
                prepend_module: $prepend,
            };
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __surface_snapshot_tests_contract {
    (true, $app:expr, $runner:expr) => {
        #[test]
        fn surface_skill_contract() {
            let __ctl_app = $app;
            let __ctl_runner = $runner;
            if let ::core::result::Result::Err(__ctl_error) = __ctl_app.verify_skill() {
                panic!("skill contract failed: {__ctl_error}");
            }
            let __ctl_stub = __ctl_runner.run_argv(&[
                ::std::string::String::from("skill"),
                ::std::string::String::from("--stub"),
            ]);
            if let ::core::result::Result::Err(__ctl_error) =
                __ctl_app.verify_skill_stub(&__ctl_stub)
            {
                panic!("skill stub verification failed: {__ctl_error}");
            }
        }
    };
    (false, $app:expr, $runner:expr) => {};
}
