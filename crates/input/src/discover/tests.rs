use std::env;
use std::path::{Path, PathBuf};

use super::{GitPresence, SearchStopRoots, WalkPosition};

#[test]
fn should_probe_respects_boundaries_start_dir_and_git_marker() {
    let marker = Path::new("/tmp/.git");
    let boundaries = SearchStopRoots {
        home: Some(PathBuf::from("/home/alice")),
        temp: Some(PathBuf::from("/tmp")),
        #[cfg(unix)]
        process_uid: None,
    };
    assert!(
        !boundaries.should_probe(
            Path::new("/"),
            marker,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "fs root ancestor must not be probed"
    );
    assert!(
        !boundaries.should_probe(
            Path::new("/home/alice"),
            marker,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "unmarked $HOME ancestor must stop before ~/.config injection"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice"),
            marker,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "$HOME with .git dotfiles repo must be probed"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice"),
            marker,
            WalkPosition::Start,
            GitPresence::Absent
        ),
        "starting directory at $HOME is explicitly requested and probed"
    );
    assert!(
        !boundaries.should_probe(
            Path::new("/tmp"),
            marker,
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "shared temp root ancestor must never be probed even when .git exists"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice/work/app"),
            marker,
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "project directory below $HOME must be searched"
    );
}

#[cfg(unix)]
#[test]
fn should_probe_enforces_unix_ownership_boundaries() {
    let tmp = env::temp_dir();
    let Some(temp_uid) = super::dir_uid(&tmp) else {
        return;
    };

    let foreign = SearchStopRoots {
        home: Some(tmp.clone()),
        temp: None,
        process_uid: Some(temp_uid.wrapping_add(1)),
    };
    assert!(
        !foreign.should_probe(&tmp, &tmp, WalkPosition::Ancestor, GitPresence::Present),
        "foreign-owned ancestor directory or foreign .git must stop upward traversal"
    );
    assert!(
        foreign.should_probe(&tmp, &tmp, WalkPosition::Start, GitPresence::Absent),
        "starting directory is still probed even across ownership difference"
    );

    let matching_home = SearchStopRoots {
        home: Some(tmp.clone()),
        temp: None,
        process_uid: Some(temp_uid),
    };
    assert!(
        !matching_home.should_probe(
            &tmp,
            Path::new("/nonexistent-marker"),
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "missing or unreadable marker must fail closed"
    );
    assert!(
        matching_home.should_probe(&tmp, &tmp, WalkPosition::Ancestor, GitPresence::Present),
        "matching uid $HOME with owned marker is probed"
    );
}
