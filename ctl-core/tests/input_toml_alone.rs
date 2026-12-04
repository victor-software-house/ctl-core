//! Declared input from TOML in a build with no YAML and no garde, as a
//! consumer that enables only `input-toml` gets it. `test:input-toml` runs
//! this file with that feature alone; a build with `input-yaml` skips it.
//!
//! The process and repository tiers are global, so every test that sets them
//! runs in the one sequence test, and the other tests set every field they
//! depend on through the call tier.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(all(feature = "input-toml", not(feature = "input-yaml")))]

use std::path::{Path, PathBuf};
use std::{env, fs, process};

use ctl_core::indoc;
use ctl_core::input::{
    ConfigLocator, FieldPath, Formats, Input, Limits, Problem, REPO_FILE, TOML, set_default_limits,
    use_repo_limits,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

fn toml(name: &str, text: &str) -> Input {
    Input::new_with_format(name, text, &TOML)
}

/// `depth` inline tables nested in the root table, so the innermost one sits
/// at depth `depth + 1`.
fn nested(depth: usize) -> String {
    let mut value = "1".to_owned();
    for _ in 0..depth {
        value = format!("{{ a = {value} }}");
    }
    format!("a = {value}\n")
}

fn depth(limit: usize) -> Limits {
    Limits {
        max_depth: Some(limit),
        ..Limits::NONE
    }
}

/// The message of the one problem a parse reports, or `None` if it parsed.
fn refusal(input: &Input) -> Option<String> {
    let error = input.parse::<IgnoredAny>().err()?;
    assert_eq!(error.problems.len(), 1, "{error}");
    Some(error.problems[0].message.clone())
}

struct TempDir(PathBuf);

impl TempDir {
    #[expect(
        clippy::unwrap_used,
        reason = "a test helper: a failure here is the calling test failing"
    )]
    fn new(label: &str) -> Self {
        let dir = env::temp_dir().join(format!("ctl-core-toml-alone-{label}-{}", process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    #[expect(
        clippy::unwrap_used,
        reason = "a test helper: a failure here is the calling test failing"
    )]
    fn write(&self, rel: &str, text: &str) {
        let target = self.0.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, text).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn text_in_memory_parses_without_yaml() {
    #[derive(Debug, Deserialize)]
    struct Config {
        name: String,
    }
    let config: Config = toml("app.toml", "name = 'release'\n").parse().unwrap();
    assert_eq!(config.name, "release");
}

#[test]
fn limits_build_from_none_whatever_the_build_enables() {
    let limits = Limits {
        max_reader_input_bytes: Some(1),
        max_depth: Some(2),
        ..Limits::NONE
    };
    assert_eq!(limits.max_reader_input_bytes, Some(1));
    assert_eq!(limits.max_nodes, None);
    assert_eq!(limits.clone().or(&Limits::NONE), limits);
}

#[test]
fn the_byte_limit_names_the_repository_file() {
    let input = toml("big.toml", "name = 'release'\n").limits(Limits {
        max_reader_input_bytes: Some(10),
        ..Limits::NONE
    });
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(
        error.problems,
        [Problem {
            line: None,
            column: None,
            field: String::new(),
            message: "is 17 bytes, which exceeds max_reader_input_bytes (10); \
                      raise limits.max_reader_input_bytes in .config/input.toml"
                .to_owned(),
        }]
    );
}

#[test]
fn the_depth_limit_names_the_repository_file() {
    let input = toml(
        "deep.toml",
        indoc! {"
            a = { b = { c = { d = { e = 1 } } } }
        "},
    );
    let error = input
        .clone()
        .limits(depth(4))
        .parse::<IgnoredAny>()
        .unwrap_err();
    assert_eq!(
        error.problems,
        [Problem {
            line: Some(1),
            column: Some(23),
            field: String::new(),
            message: "exceeds max_depth (4); raise limits.max_depth in .config/input.toml"
                .to_owned(),
        }]
    );
    assert!(input.limits(depth(5)).parse::<IgnoredAny>().is_ok());
}

#[test]
fn the_node_limit_names_the_repository_file() {
    let items = vec!["1"; 30].join(", ");
    let wide = toml("wide.toml", &format!("values = [{items}]\n"));
    let error = wide
        .clone()
        .limits(Limits {
            max_nodes: Some(20),
            ..Limits::NONE
        })
        .parse::<IgnoredAny>()
        .unwrap_err();
    assert_eq!(
        error.problems,
        [Problem {
            line: Some(1),
            column: Some(65),
            field: String::new(),
            message: "exceeds max_nodes (20); raise limits.max_nodes in .config/input.toml"
                .to_owned(),
        }],
        "the root, the array, and 18 items make 20; the 19th item crosses"
    );
    let roomy = Limits {
        max_nodes: Some(32),
        ..Limits::NONE
    };
    assert!(wide.limits(roomy).parse::<IgnoredAny>().is_ok());
}

#[test]
fn a_yaml_file_names_the_feature_it_needs() {
    for name in ["app.yaml", "app.yml"] {
        let error = Input::open(Path::new(name)).unwrap_err();
        let extension = name.trim_start_matches("app");
        assert_eq!(
            error.problems[0].message,
            format!("`{extension}` needs ctl-core's input-yaml feature; name the file *.toml"),
        );
        assert_eq!(error.problems[0].line, None);
    }
    let error = Input::open(Path::new("app.json")).unwrap_err();
    assert_eq!(
        error.problems[0].message,
        "`.json` needs ctl-core's input-json feature; name the file *.toml"
    );
}

#[test]
fn a_registry_refuses_a_yaml_extension_naming_the_feature_it_needs() {
    for extension in ["yaml", "yml"] {
        let name = format!("app.{extension}");
        let Err(error) = Formats::builtin().of(Path::new(&name)) else {
            panic!("{name} was accepted");
        };
        assert_eq!(error.name, name);
        assert_eq!(
            error.problems[0].message,
            format!("`.{extension}` needs ctl-core's input-yaml feature; name the file *.toml"),
        );
        assert_eq!(error.problems[0].line, None);
    }
}

/// The default, then the process, then the repository, then the call. Every
/// test that reads the default or sets the process or repository tier runs
/// here, in order.
#[test]
fn the_default_then_the_process_then_the_repository_then_the_call_decide_each_limit() {
    assert_eq!(REPO_FILE, ".config/input.toml");
    assert_eq!(
        refusal(&toml("deep.toml", &nested(64))).as_deref(),
        Some("exceeds max_depth (64); raise limits.max_depth in .config/input.toml"),
        "ctl-core's default depth holds a TOML text"
    );
    assert_eq!(refusal(&toml("deep.toml", &nested(63))), None);

    set_default_limits(depth(4));
    let six = toml("six.toml", &nested(5));
    assert_eq!(
        refusal(&six).as_deref(),
        Some("exceeds max_depth (4); raise limits.max_depth in .config/input.toml")
    );
    assert_eq!(
        refusal(&six.clone().limits(depth(5))).as_deref(),
        Some("exceeds max_depth (5); raise limits.max_depth in .config/input.toml"),
        "the call beats the process"
    );
    assert_eq!(refusal(&six.clone().limits(depth(6))), None);

    let repo = TempDir::new("repo-limits");
    repo.write(
        REPO_FILE,
        indoc! {"
            [limits]
            max_depth = 80
        "},
    );
    let loosened = use_repo_limits(repo.path()).unwrap();
    assert_eq!(loosened.len(), 1);
    assert_eq!(
        (
            loosened[0].file.as_str(),
            loosened[0].field,
            loosened[0].value.as_str(),
            loosened[0].default.as_str(),
        ),
        (".config/input.toml", "max_depth", "80", "64")
    );
    assert_eq!(refusal(&six), None, "the repository beats the process");

    let empty = TempDir::new("empty");
    assert_eq!(use_repo_limits(empty.path()).unwrap(), []);
    set_default_limits(Limits::NONE);
}

#[test]
fn config_locator_discovers_toml_without_yaml() {
    let dir = TempDir::new("locator");
    dir.write(".config/ver.toml", "name = 'demo'");
    let locator = ConfigLocator::new("ver").allow_root();
    let path = locator.find(dir.path()).unwrap().unwrap();
    assert_eq!(path, dir.path().join(".config/ver.toml"));
}

#[test]
fn a_path_is_placed_without_yaml_and_without_garde() {
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    let input = toml("a.toml", "[files.\"docs/**/*.md\"]\nlabel = ''\n");
    let path = FieldPath::root()
        .key("files")
        .key("docs/**/*.md")
        .key("label");
    let at = input.place(&path).map(|at| (at.line, at.column));
    assert_eq!(at, Some((2, 9)));
    let key = input.place_key(&path).map(|at| (at.line, at.column));
    assert_eq!(key, Some((2, 1)));
    let problem = input.problem_at(&path, "is not a known label");
    assert_eq!(problem.field, "files.docs/**/*.md.label");
    assert_eq!((problem.line, problem.column), (Some(2), Some(9)));
}

#[test]
fn the_top_level_of_a_toml_text_lists_its_entries_without_yaml() {
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    let input = toml("page.toml", "title = \"A page\"\nyear = 2026\n");
    let entries = input.top_level().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(&input.text()[entries[0].value.clone()], "\"A page\"");
    assert_eq!(entries[0].string.as_deref(), Some("A page"));
    assert_eq!(entries[1].string, None);
}
