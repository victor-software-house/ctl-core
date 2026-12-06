//! Integration tests for `ctl-fixture` temporary trees, committed fixture
//! handles, and declarative git scenarios.

use std::any::Any;
use std::panic::catch_unwind;

use ctl_fixture::{Suite, fixture, fixtures, suite};

fn panic_message(payload: &dyn Any) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map_or_else(String::new, |message| (*message).to_owned())
        })
}

#[test]
fn nested_file_writes_parents_and_reads_back() {
    let suite = suite!();
    let root = suite.scenario("nested");
    let body = r#"name = "demo""#;
    let path = root.file(".config/app.toml", body);

    assert_eq!(path, root.join(".config/app.toml"));
    assert!(root.exists(".config/app.toml"));
    assert_eq!(root.read(".config/app.toml"), body);
    assert_eq!(root.read_bytes(".config/app.toml"), body.as_bytes());
}

#[test]
fn dir_and_remove_manage_files_and_folders_inside_root() {
    let suite = suite!();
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
fn fixtures_and_fixture_macros_read_and_stage_trees() {
    let all = fixtures!();
    let tree = fixtures!("tree");
    let notes = fixture!("tree/notes.md");

    assert_eq!(all.dir("tree"), tree);
    assert_eq!(tree.file("notes.md"), notes);
    assert_eq!(notes.name(), "notes.md");
    assert!(notes.path().ends_with("tests/fixtures/tree/notes.md"));
    assert_eq!(notes.as_ref(), notes.path());
    assert_eq!(tree.as_ref(), tree.path());
    assert!(tree.exists("nested/config.toml"));
    assert_eq!(tree.read_bytes("notes.md"), notes.bytes());

    let suite = suite!();
    let root = suite
        .seed("staged", &tree)
        .maybe_overlay(None::<&ctl_fixture::FixtureDir>)
        .maybe_overlay(Some(tree.dir("nested")))
        .overlay(&tree);

    assert_eq!(
        root.read("nested/config.toml"),
        tree.read("nested/config.toml")
    );
    assert_eq!(root.read("config.toml"), tree.read("nested/config.toml"));
    assert_eq!(root.read("notes.md"), notes.text());

    root.copy_fixture_dir_to(&tree, "sub");
    assert!(root.exists("sub/nested/config.toml"));
    assert!(root.exists("sub/notes.md"));
}

#[test]
fn suite_macro_supports_auto_and_explicit_names() {
    let auto = suite!();
    let auto_name = auto
        .root()
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .expect("utf-8 temp dir name");
    assert!(
        auto_name.starts_with("suite_macro_supports_auto_and_explicit_names-"),
        "unexpected suite prefix: {auto_name}"
    );

    let named = suite!("custom-suite");
    let named_dir = named
        .root()
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .expect("utf-8 temp dir name");
    assert!(
        named_dir.starts_with("custom-suite-"),
        "unexpected named prefix: {named_dir}"
    );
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
    let suite = suite!();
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
fn paths_escaping_root_or_fixture_dir_are_rejected() {
    let suite = suite!();
    let root = suite.scenario("escape");
    let outside = suite.root().path().join("outside.md");
    let tree = fixtures!("tree");

    assert_eq!(
        panic_message(
            &*catch_unwind(|| root.file("../outside.md", "x")).expect_err("reject parent escape"),
        ),
        "../outside.md must stay inside the fixture root"
    );
    assert_eq!(
        panic_message(
            &*catch_unwind(|| root.file(&outside, "x")).expect_err("reject absolute path"),
        ),
        format!("{} must stay inside the fixture root", outside.display())
    );
    assert_eq!(
        panic_message(&*catch_unwind(|| root.remove(".")).expect_err("reject root removal")),
        format!("refusing to remove fixture root {}", root.path().display())
    );
    assert_eq!(
        panic_message(
            &*catch_unwind(|| tree.dir("../tree")).expect_err("reject fixture dir escape"),
        ),
        format!(
            "../tree must stay inside fixture directory {}",
            tree.path().display()
        )
    );
    let missing = panic_message(
        &*catch_unwind(|| tree.file("missing.txt")).expect_err("reject missing fixture file"),
    );
    let missing_prefix = format!(
        "read fixture file {}:",
        tree.path().join("missing.txt").display()
    );
    assert!(missing.starts_with(&missing_prefix), "{missing}");
    assert_eq!(
        panic_message(
            &*catch_unwind(|| tree.dir("notes.md")).expect_err("reject file as fixture dir"),
        ),
        format!(
            "fixture path {} is not a directory",
            tree.path().join("notes.md").display()
        )
    );
    assert!(!outside.exists());
}

#[cfg(feature = "git")]
mod git_scenarios {
    use std::panic::catch_unwind;

    use ctl_fixture::{GitScenario, TestRepo, fixtures, suite};

    #[test]
    fn numbered_fixture_dirs_materialize_commits_removals_and_tags() {
        let suite = suite!();
        let history = fixtures!("git-history");
        let built = history.git_repo(suite.scenario("numbered"));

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

        let repeat = history.git_repo(suite.scenario("numbered-repeat"));
        assert_eq!(repeat.sha("01-initial"), first);
        assert_eq!(repeat.sha("02-bump"), second);
    }

    #[test]
    fn numbered_step_dirs_sort_numerically_before_lexicographically() {
        let suite = suite!();
        let built = fixtures!("git-history-order").git_repo(suite.scenario("numeric-order"));

        let second = built.sha("2-second");
        let tenth = built.sha("10-tenth");
        assert_eq!(built.repo().head(), tenth);
        assert_eq!(built.repo().git(&["rev-parse", "HEAD~1"]), second);
        assert_eq!(built.root().read("state.txt").trim(), "tenth");
    }

    #[test]
    fn fluent_scenario_records_named_shas_branches_and_tags() {
        let suite = suite!();
        let built = GitScenario::on_branch(suite.scenario("fluent"), "trunk")
            .fixture_step("seed", "chore: seed tree", fixtures!("tree"))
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
        let suite = suite!();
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
        let suite = suite!();
        let built = GitScenario::new(suite.scenario("errors"))
            .step("only", "init", |repo| {
                repo.file("a.txt", "a");
            })
            .build();

        assert_eq!(
            super::panic_message(
                &*catch_unwind(|| built.sha("missing")).expect_err("reject unknown step"),
            ),
            r#"unknown scenario step "missing"; recorded steps: ["only"]"#
        );

        assert_eq!(
            super::panic_message(
                &*catch_unwind(|| {
                    let _ = GitScenario::new(suite.scenario("dup"))
                        .step("same", "one", |_| {})
                        .step("same", "two", |_| {})
                        .build();
                })
                .expect_err("reject duplicate step"),
            ),
            r#"duplicate git scenario step "same""#
        );
    }
}
