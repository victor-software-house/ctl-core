//! Integration tests for `ctl-fixture` temporary trees and declarative git
//! scenarios.
#![expect(
    clippy::expect_used,
    reason = "integration tests assert fixture files are readable"
)]

use std::fs;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};

use ctl_fixture::Suite;

fn fixture_dir(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(relative)
}

#[test]
fn nested_file_writes_parents_and_reads_back() {
    let suite = Suite::new("ctl-fixture");
    let root = suite.scenario("nested");
    let body = r#"name = "demo""#;
    let path = root.file(".config/app.toml", body);

    assert_eq!(path, root.path().join(".config/app.toml"));
    assert!(root.exists(".config/app.toml"));
    assert_eq!(root.read(".config/app.toml"), body);
    assert_eq!(root.read_bytes(".config/app.toml"), body.as_bytes());
}

#[test]
fn dir_and_remove_manage_files_and_folders_inside_root() {
    let suite = Suite::new("ctl-fixture");
    let root = suite.scenario("remove");
    let empty = root.dir("nested/empty");
    assert!(empty.is_dir());

    root.file("nested/empty/file.txt", "hello");
    root.remove("nested/empty/file.txt");
    assert!(!root.exists("nested/empty/file.txt"));

    root.remove("nested");
    assert!(!root.exists("nested"));
}

#[test]
fn copy_fixture_dir_stages_real_extension_trees() {
    let suite = Suite::new("ctl-fixture");
    let root = suite.scenario("copy");
    root.copy_fixture_dir(fixture_dir("tree"));

    let expected_toml =
        fs::read_to_string(fixture_dir("tree/nested/config.toml")).expect("read fixture toml");
    let expected_notes =
        fs::read_to_string(fixture_dir("tree/notes.md")).expect("read fixture markdown");

    assert_eq!(root.read("nested/config.toml"), expected_toml);
    assert_eq!(root.read("notes.md"), expected_notes);

    root.copy_fixture_dir_to(fixture_dir("tree"), "sub");
    assert!(root.exists("sub/nested/config.toml"));
    assert!(root.exists("sub/notes.md"));
}

#[test]
fn each_scenario_owns_its_own_directory_inside_the_suite() {
    let suite = Suite::new("ctl-fixture");
    let first = suite.scenario("first");
    let second = suite.scenario("second");
    first.file("Cargo.toml", "[package]");

    assert_ne!(first.path(), second.path());
    assert!(first.path().starts_with(suite.root().path()));
    assert!(!second.exists("Cargo.toml"));
}

#[test]
fn dropping_scenario_and_suite_removes_directories() {
    let suite = Suite::new("ctl-fixture");
    let scenario = suite.scenario("dropped");
    let file_path = scenario.file("a.md", "a");
    drop(scenario);

    assert!(!file_path.exists());
    assert!(suite.root().path().exists());

    let suite_path = suite.root().path().to_path_buf();
    drop(suite);
    assert!(!suite_path.exists());
}

#[test]
fn paths_escaping_root_are_rejected() {
    let suite = Suite::new("ctl-fixture");
    let root = suite.scenario("escape");
    let outside = suite.root().path().join("outside.md");

    assert!(catch_unwind(|| root.file("../outside.md", "x")).is_err());
    assert!(catch_unwind(|| root.file(&outside, "x")).is_err());
    assert!(catch_unwind(|| root.remove(".")).is_err());
    assert!(!outside.exists());
}

#[cfg(feature = "git")]
mod git_scenarios {
    use std::panic::catch_unwind;

    use ctl_fixture::{GitScenario, Suite, TestRepo};

    use super::fixture_dir;

    #[test]
    fn numbered_fixture_dirs_materialize_commits_removals_and_tags() {
        let suite = Suite::new("ctl-fixture-git");
        let built =
            GitScenario::from_numbered_dir(suite.scenario("numbered"), fixture_dir("git-history"));

        let first = built.sha("01-initial");
        let second = built.sha("02-bump");
        assert_ne!(first, second);
        assert_eq!(built.repo().head(), second);
        assert_eq!(built.shas().len(), 2);

        assert!(!built.root().exists("README.md"));
        assert!(!built.root().exists(".commit-message"));
        assert!(!built.root().exists(".remove"));
        assert!(!built.root().exists(".tag"));
        assert_eq!(built.root().read("VERSION").trim(), "0.2.0");
        assert!(built.root().read("manifest.toml").contains("0.2.0"));

        assert_eq!(
            built.repo().git(&["show", "-s", "--format=%s", first]),
            "chore: initial fixture commit"
        );
        assert_eq!(
            built.repo().git(&["show", "-s", "--format=%s", second]),
            "feat: bump demo version"
        );
        assert_eq!(built.repo().git(&["rev-parse", "v0.2.0"]), second);

        let repeat = GitScenario::from_numbered_dir(
            suite.scenario("numbered-repeat"),
            fixture_dir("git-history"),
        );
        assert_eq!(repeat.sha("01-initial"), first);
        assert_eq!(repeat.sha("02-bump"), second);
    }

    #[test]
    fn numbered_step_dirs_sort_numerically_before_lexicographically() {
        let suite = Suite::new("ctl-fixture-git");
        let built = GitScenario::from_numbered_dir(
            suite.scenario("numeric-order"),
            fixture_dir("git-history-order"),
        );

        let second = built.sha("2-second");
        let tenth = built.sha("10-tenth");
        assert_eq!(built.repo().head(), tenth);
        assert_eq!(built.repo().git(&["rev-parse", "HEAD~1"]), second);
        assert_eq!(built.root().read("state.txt").trim(), "tenth");
    }

    #[test]
    fn fluent_scenario_records_named_shas_branches_and_tags() {
        let suite = Suite::new("ctl-fixture-git");
        let built = GitScenario::on_branch(suite.scenario("fluent"), "trunk")
            .fixture_step("seed", "chore: seed tree", fixture_dir("tree"))
            .tag("v0.1.0")
            .checkout_new_branch("release")
            .step("bump", "feat: add release note", |repo| {
                repo.file("RELEASE.md", "# Release");
            })
            .annotated_tag("v0.2.0", "release 0.2.0")
            .build();

        assert_eq!(built.repo().git(&["branch", "--show-current"]), "release");
        assert_eq!(
            built.repo().git(&["rev-parse", "v0.1.0"]),
            built.sha("seed")
        );
        assert_eq!(
            built.repo().git(&["rev-parse", "v0.2.0^{commit}"]),
            built.sha("bump")
        );
        assert!(built.root().exists("nested/config.toml"));
        assert!(built.root().exists("RELEASE.md"));
    }

    #[test]
    fn test_repo_supports_direct_file_commit_and_checkout() {
        let suite = Suite::new("ctl-fixture-git");
        let repo = TestRepo::init(suite.scenario("direct"));
        let first = repo.file("a.txt", "one").commit("first");
        let second = repo.remove("a.txt").file("b.txt", "two").commit("second");

        assert_ne!(first, second);
        assert!(!repo.root().exists("a.txt"));
        assert_eq!(repo.root().read("b.txt"), "two");

        repo.branch("keep").checkout(&first);
        assert_eq!(repo.root().read("a.txt"), "one");
    }

    #[test]
    fn unknown_and_duplicate_step_names_panic() {
        let suite = Suite::new("ctl-fixture-git");
        let built = GitScenario::new(suite.scenario("errors"))
            .step("only", "init", |repo| {
                repo.file("a.txt", "a");
            })
            .build();

        assert!(catch_unwind(|| built.sha("missing")).is_err());

        let duplicate = catch_unwind(|| {
            let _ = GitScenario::new(suite.scenario("dup"))
                .step("same", "one", |_| {})
                .step("same", "two", |_| {})
                .build();
        });
        assert!(duplicate.is_err());
    }
}
