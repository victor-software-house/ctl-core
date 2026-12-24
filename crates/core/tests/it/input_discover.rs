//! Upward project config discovery, `.config/` vs root fallback, boundaries,
//! and explicit path resolution.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ctl_core::fixture::Suite;
use ctl_core::indoc;
use ctl_core::input::{
    ConfigSearch, Formats, Input, RootFallback, SearchBoundary, project_root_of,
};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Settings {
    name: String,
}

#[rstest::rstest]
#[case::config_dir_nested(
    "config-dir-nested",
    ".config/pm.toml",
    RootFallback::ConfigDirOnly,
    indoc! {"
        name = 'nested-config'
    "},
    "nested-config",
)]
#[case::root_fallback_nested(
    "root-fallback-nested",
    "pm.toml",
    RootFallback::AllowRoot,
    indoc! {"
        name = 'root-config'
    "},
    "root-config",
)]
fn upward_discovery_finds_config_from_nested_subdirectory(
    #[case] label: &str,
    #[case] config_rel: &str,
    #[case] fallback: RootFallback,
    #[case] body: &str,
    #[case] expected: &str,
) {
    let suite = Suite::new("input-discover-nested");
    let root = suite.scenario(label);
    let written = root.file(config_rel, body);
    let nested = root.dir("crates/pm-cli/src");

    let expected_root = fs::canonicalize(root.path()).unwrap();
    let expected_written = expected_root.join(config_rel);
    let search = ConfigSearch::project().with_root_fallback(fallback);
    let located = Formats::builtin()
        .find_config(&nested, "pm", search)
        .unwrap();
    assert_eq!(located.path(), expected_written.as_path());
    assert_eq!(located.root(), expected_root.as_path());

    let parsed: Settings = Formats::builtin()
        .open_located(&located)
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        parsed,
        Settings {
            name: expected.to_owned(),
        }
    );

    let (path, owner) = located.into_parts();
    assert_eq!(path, expected_written);
    assert_eq!(owner, expected_root);
    let _ = written;
}

#[test]
fn config_dir_only_ignores_root_level_manifest() {
    let suite = Suite::new("input-discover-config-dir-only");
    let root = suite.scenario("only-root");
    root.dir(".git");
    root.file(
        "pm.toml",
        indoc! {"
            name = 'root-only'
        "},
    );
    let nested = root.dir("crates/sub");

    let found = Input::locate_config(&nested, "pm", ConfigSearch::config_dir_only()).unwrap();
    assert_eq!(found, None);
}

#[test]
fn upward_discovery_refuses_when_both_config_dir_and_root_exist() {
    let suite = Suite::new("input-discover-both");
    let root = suite.scenario("conflict");
    let in_dir = root.file(
        ".config/pm.toml",
        indoc! {"
            name = 'a'
        "},
    );
    let at_root = root.file(
        "pm.toml",
        indoc! {"
            name = 'b'
        "},
    );
    let nested = root.dir("sub");

    let error = Input::find_config(&nested, "pm", ConfigSearch::project()).unwrap_err();
    assert_eq!(error.io_failure(), None);
    assert_eq!(
        error.problems[0].message,
        format!(
            "multiple config files found: {}, {}; keep only one",
            in_dir.display(),
            at_root.display()
        )
    );
}

#[derive(Debug, Clone, Copy)]
enum GitMarker {
    Dir,
    WorktreeFile,
}

#[rstest::rstest]
#[case::git_dir("git-dir", GitMarker::Dir)]
#[case::git_worktree_file("git-file", GitMarker::WorktreeFile)]
fn upward_discovery_stops_at_git_boundary(#[case] label: &str, #[case] marker: GitMarker) {
    let suite = Suite::new("input-discover-git-stop");
    let outer = suite.scenario(label);
    outer.file(
        ".config/pm.toml",
        indoc! {"
            name = 'outer'
        "},
    );
    match marker {
        GitMarker::Dir => {
            outer.dir("repo/.git");
        }
        GitMarker::WorktreeFile => {
            outer.file("repo/.git", "gitdir: /tmp/main/.git/worktrees/wt\n");
        }
    }
    let nested = outer.dir("repo/crates/sub");

    assert_eq!(
        Input::locate_config(&nested, "pm", ConfigSearch::project()).unwrap(),
        None
    );

    outer.file(
        "repo/pm.toml",
        indoc! {"
            name = 'inner'
        "},
    );
    let inner = Input::find_config(&nested, "pm", ConfigSearch::project()).unwrap();
    assert_eq!(
        inner.root(),
        fs::canonicalize(outer.path().join("repo"))
            .unwrap()
            .as_path()
    );
}

#[test]
fn current_dir_only_does_not_walk_upward() {
    let suite = Suite::new("input-discover-cwd-only");
    let root = suite.scenario("parent-has-config");
    root.file(
        ".config/pm.toml",
        indoc! {"
            name = 'parent'
        "},
    );
    let nested = root.dir("nested");

    let search = ConfigSearch::in_dir(RootFallback::AllowRoot);
    assert_eq!(search.root_fallback(), RootFallback::AllowRoot);
    assert_eq!(search.boundary(), SearchBoundary::CurrentDirOnly);
    assert_eq!(Input::locate_config(&nested, "pm", search).unwrap(), None);

    let err = Input::find_config(&nested, "pm", search).unwrap_err();
    assert_eq!(err.io_failure(), Some(ErrorKind::NotFound));
    assert!(err.name.ends_with(".config/pm.toml"), "{}", err.name);
}

#[rstest::rstest]
#[case::empty("", ".")]
#[case::root("/", ".")]
#[case::fs_root_config_dir("/.config/pm.toml", "/")]
#[case::relative_config_dir(".config/pm.toml", ".")]
#[case::relative_root("pm.toml", ".")]
#[case::nested_config_dir("crates/sub/.config/hakkiri.yaml", "crates/sub")]
#[case::abs_config_dir("/repo/.config/hakkiri.yaml", "/repo")]
#[case::abs_root("/repo/pm.toml", "/repo")]
#[case::fs_root("/pm.toml", "/")]
fn project_root_of_derives_owner_directory(#[case] raw: &str, #[case] expected: &str) {
    assert_eq!(project_root_of(Path::new(raw)), PathBuf::from(expected));
}

#[test]
fn nearest_directory_config_shadows_parent_without_conflict() {
    let suite = Suite::new("input-discover-shadow");
    let outer = suite.scenario("shadow");
    outer.file(
        ".config/pm.toml",
        indoc! {"
            name = 'outer'
        "},
    );
    let inner_cfg = outer.file(
        "packages/app/pm.toml",
        indoc! {"
            name = 'inner'
        "},
    );
    let nested = outer.dir("packages/app/src");

    let search =
        ConfigSearch::in_dir(RootFallback::AllowRoot).with_boundary(SearchBoundary::GitOrFsRoot);
    let located = Input::find_config(&nested, "pm", search).unwrap();
    let expected_app = fs::canonicalize(outer.path().join("packages/app")).unwrap();
    assert_eq!(located.path(), expected_app.join("pm.toml").as_path());
    assert_eq!(located.root(), expected_app.as_path());
    let _ = inner_cfg;

    let bounded = search.with_boundary(SearchBoundary::CurrentDirOnly);
    assert_eq!(Input::locate_config(&nested, "pm", bounded).unwrap(), None);
}

#[test]
fn upward_discovery_without_git_returns_none_at_fs_root() {
    let suite = Suite::new("input-discover-no-git-miss");
    let root = suite.scenario("empty");
    let nested = root.dir("deep/sub");

    let found = Input::locate_config(
        &nested,
        "ctl-core-absent-config-stem",
        ConfigSearch::project(),
    )
    .unwrap();
    assert_eq!(found, None);
}

#[test]
fn upward_discovery_collapses_parent_dir_traversal() {
    let suite = Suite::new("input-discover-dotdot");
    let outer = suite.scenario("parent-traversal");
    outer.file(
        ".config/pm.toml",
        indoc! {"
            name = 'outer'
        "},
    );
    let child = outer.dir("repo/sub");
    outer.dir("repo/.git");
    let traversed = outer.path().join("repo/sub/..");

    assert_eq!(
        Input::locate_config(&child, "pm", ConfigSearch::project()).unwrap(),
        None
    );
    assert_eq!(
        Input::locate_config(&traversed, "pm", ConfigSearch::project()).unwrap(),
        None
    );

    outer.file(
        "repo/pm.toml",
        indoc! {"
            name = 'repo'
        "},
    );
    let found = Input::find_config(&traversed, "pm", ConfigSearch::project()).unwrap();
    let expected_repo = fs::canonicalize(outer.path().join("repo")).unwrap();
    assert_eq!(found.root(), expected_repo.as_path());
    assert_eq!(found.path(), expected_repo.join("pm.toml").as_path());
}

#[test]
fn resolve_config_handles_explicit_paths_and_rejects_bad_extensions() {
    let suite = Suite::new("input-resolve");
    let root = suite.scenario("explicit");
    let cfg = root.file(
        ".config/hakkiri.yaml",
        indoc! {"
            name: resolved
        "},
    );
    let nested = root.dir("src");

    let resolved =
        Input::resolve_config(Some(&cfg), &nested, "hakkiri", ConfigSearch::project()).unwrap();
    assert_eq!(resolved.path(), cfg.as_path());
    assert_eq!(resolved.root(), root.path());

    let parsed: Settings = Formats::builtin()
        .open_located(&resolved)
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        parsed,
        Settings {
            name: "resolved".to_owned(),
        }
    );

    let bad = Input::resolve_config(
        Some(Path::new("cfg.ini")),
        &nested,
        "hakkiri",
        ConfigSearch::project(),
    )
    .unwrap_err();
    assert_eq!(bad.io_failure(), None);

    let fallback =
        Input::resolve_config(None, &nested, "hakkiri", ConfigSearch::config_dir_only()).unwrap();
    assert_eq!(fallback.path(), cfg.as_path());
    assert_eq!(fallback.root(), root.path());
}

#[cfg(unix)]
#[test]
fn upward_discovery_refuses_sticky_ancestor_but_probes_start_dir() {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;

    let suite = Suite::new("input-discover-sticky");
    let shared = suite.scenario("shared");
    shared.dir(".git");
    let cfg = shared.file(
        ".config/pm.toml",
        indoc! {"
            name = 'sticky-config'
        "},
    );
    let sub = shared.dir("sub");
    fs::set_permissions(shared.path(), Permissions::from_mode(0o1755)).unwrap();

    let from_child = Input::locate_config(&sub, "pm", ConfigSearch::project()).unwrap();
    assert_eq!(from_child, None);

    let expected_root = fs::canonicalize(shared.path()).unwrap();
    let from_sticky = Input::locate_config(shared.path(), "pm", ConfigSearch::project())
        .expect("locate sticky dir")
        .expect("sticky start dir must be probed");
    assert_eq!(from_sticky.root(), expected_root.as_path());
    assert_eq!(from_sticky.path(), expected_root.join(".config/pm.toml"));
    let _ = cfg;
}
