use std::env;
use std::path::{Path, PathBuf};

use super::SearchStopRoots;

#[test]
fn stops_before_root_home_and_temp_boundaries() {
    let boundaries = SearchStopRoots {
        home: Some(PathBuf::from("/home/alice")),
        temp: Some(PathBuf::from("/tmp")),
        #[cfg(unix)]
        start_uid: None,
    };
    assert!(boundaries.stops_at(Path::new("/")), "fs root must stop");
    assert!(
        boundaries.stops_at(Path::new("/home/alice")),
        "$HOME must stop before ~/.config injection"
    );
    assert!(
        boundaries.stops_at(Path::new("/tmp")),
        "shared temp root must stop"
    );
    assert!(
        !boundaries.stops_at(Path::new("/home/alice/work/app")),
        "project directory below $HOME must be searched"
    );
    #[cfg(unix)]
    if let Some(temp_uid) = super::dir_uid(&env::temp_dir()) {
        let foreign = SearchStopRoots {
            home: None,
            temp: None,
            start_uid: Some(temp_uid.wrapping_add(1)),
        };
        assert!(
            foreign.stops_at(&env::temp_dir()),
            "foreign-owned ancestor directory must stop upward traversal"
        );
    }
}
