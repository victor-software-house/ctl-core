#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use ctl_fixture::Suite;

use super::{GitPresence, SearchStopRoots, WalkPosition};

#[test]
fn should_probe_respects_boundaries_start_dir_and_git_marker() {
    let suite = Suite::new("discover-boundaries");
    let home_scenario = suite.scenario("home");
    let home = home_scenario.path().to_path_buf();
    let home_git = home_scenario.dir(".git");
    let project = home_scenario.dir("work/app");
    let temp_scenario = suite.scenario("temp");
    let temp = temp_scenario.dir("root");
    let boundaries = SearchStopRoots {
        home: Some(home.clone()),
        temp: Some(temp.clone()),
        #[cfg(unix)]
        process_uid: super::geteuid().as_raw(),
    };
    assert!(
        !boundaries.should_probe(
            Path::new("/"),
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "fs root ancestor must not be probed"
    );
    assert!(
        !boundaries.should_probe(
            &home,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "unmarked $HOME ancestor must stop before ~/.config injection"
    );
    assert!(
        boundaries.should_probe(
            &home,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "$HOME with .git dotfiles repo must be probed"
    );
    assert!(
        boundaries.should_probe(&home, &home_git, WalkPosition::Start, GitPresence::Absent),
        "starting directory at $HOME is explicitly requested and probed"
    );
    assert!(
        !boundaries.should_probe(
            &temp,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "shared temp root ancestor must never be probed even when .git exists"
    );
    assert!(
        boundaries.should_probe(
            &project,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "project directory below $HOME must be searched"
    );
}

#[cfg(unix)]
#[test]
fn should_probe_rejects_foreign_shared_and_unreadable_ancestors() {
    let suite = Suite::new("discover-unix-guards");
    let home_scenario = suite.scenario("home");
    let home = home_scenario.path().to_path_buf();
    let home_git = home_scenario.dir(".git");
    let world_writable_scenario = suite.scenario("world-writable");
    let world_writable = world_writable_scenario.dir("root");
    let sticky_scenario = suite.scenario("sticky");
    let sticky = sticky_scenario.dir("root");
    let euid = super::geteuid().as_raw();

    assert!(
        fs::set_permissions(&world_writable, fs::Permissions::from_mode(0o777)).is_ok(),
        "chmod world-writable test directory"
    );
    assert!(
        fs::set_permissions(&sticky, fs::Permissions::from_mode(0o1755)).is_ok(),
        "chmod sticky test directory"
    );

    let foreign = SearchStopRoots {
        home: Some(home.clone()),
        temp: None,
        process_uid: euid.wrapping_add(1),
    };
    assert!(
        !foreign.should_probe(
            &home,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "foreign-owned ancestor directory or foreign .git must stop upward traversal"
    );
    assert!(
        foreign.should_probe(&home, &home_git, WalkPosition::Start, GitPresence::Absent),
        "starting directory is still probed even across ownership difference"
    );

    let owned = SearchStopRoots {
        home: Some(home.clone()),
        temp: None,
        process_uid: euid,
    };
    assert!(
        !owned.should_probe(
            &home,
            Path::new("/nonexistent-marker"),
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "missing or unreadable marker must fail closed"
    );
    assert!(
        owned.should_probe(
            &home,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "matching uid $HOME with owned marker is probed"
    );
    assert!(
        !owned.should_probe(
            &world_writable,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "world-writable ancestor must never be probed"
    );
    assert!(
        owned.should_probe(
            &world_writable,
            &home_git,
            WalkPosition::Start,
            GitPresence::Absent
        ),
        "world-writable starting directory is still probed directly"
    );
    assert!(
        !owned.should_probe(
            &sticky,
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "sticky ancestor must never be probed"
    );
    assert!(
        !owned.should_probe(
            Path::new("/nonexistent-ancestor-dir"),
            &home_git,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "unreadable or nonexistent ancestor must fail closed"
    );
}
