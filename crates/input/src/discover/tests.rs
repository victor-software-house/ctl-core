use std::env;
use std::path::{Path, PathBuf};

use super::{GitPresence, SearchStopRoots, WalkPosition};

#[test]
fn should_probe_respects_boundaries_start_dir_and_git_marker() {
    let boundaries = SearchStopRoots {
        home: Some(PathBuf::from("/home/alice")),
        temp: Some(PathBuf::from("/tmp")),
        #[cfg(unix)]
        process_uid: None,
    };
    assert!(
        !boundaries.should_probe(Path::new("/"), WalkPosition::Ancestor, GitPresence::Absent),
        "fs root ancestor must not be probed"
    );
    assert!(
        !boundaries.should_probe(
            Path::new("/home/alice"),
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "unmarked $HOME ancestor must stop before ~/.config injection"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice"),
            WalkPosition::Ancestor,
            GitPresence::Present
        ),
        "$HOME with .git dotfiles repo must be probed"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice"),
            WalkPosition::Start,
            GitPresence::Absent
        ),
        "starting directory at $HOME is explicitly requested and probed"
    );
    assert!(
        !boundaries.should_probe(
            Path::new("/tmp"),
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "unmarked shared temp root ancestor must not be probed"
    );
    assert!(
        boundaries.should_probe(
            Path::new("/home/alice/work/app"),
            WalkPosition::Ancestor,
            GitPresence::Absent
        ),
        "project directory below $HOME must be searched"
    );
    #[cfg(unix)]
    {
        let missing = Path::new("/nonexistent-ctl-input-uid-probe");
        let tmp = env::temp_dir();
        let uid = super::first_existing_uid(&[Some(missing), Some(tmp.as_path())]);
        assert!(uid.is_some());
        if let Some(temp_uid) = uid {
            let foreign = SearchStopRoots {
                home: None,
                temp: None,
                process_uid: Some(temp_uid.wrapping_add(1)),
            };
            assert!(
                !foreign.should_probe(&tmp, WalkPosition::Ancestor, GitPresence::Absent),
                "foreign-owned ancestor directory must stop upward traversal"
            );
            assert!(
                foreign.should_probe(&tmp, WalkPosition::Start, GitPresence::Absent),
                "starting directory is still probed even across ownership difference"
            );
        }
    }
}
