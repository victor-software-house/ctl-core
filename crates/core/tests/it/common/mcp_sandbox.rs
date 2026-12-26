//! Isolated temporary filesystem and stubbed service-manager binaries for
//! `mcp-unixd` subprocess integration tests.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use indoc::indoc;
use tempfile::{Builder, TempDir};

const STUB_SCRIPT: &str = indoc! {"
    #!/bin/sh
    exit 0
"};

/// Temporary directory layout isolating `HOME`, `XDG_CONFIG_HOME`,
/// `XDG_RUNTIME_DIR`, and stubbed `systemctl`/`launchctl` binaries.
pub(crate) struct ServiceSandbox {
    _root: TempDir,
    pub(crate) home: PathBuf,
    pub(crate) xdg_config: PathBuf,
    pub(crate) runtime_dir: PathBuf,
    pub(crate) bin_dir: PathBuf,
}

impl ServiceSandbox {
    #[expect(
        clippy::expect_used,
        reason = "test support helper: setup failure fails the calling test"
    )]
    pub(crate) fn new() -> Self {
        let root = short_temp_dir();
        fs::set_permissions(root.path(), Permissions::from_mode(0o700))
            .expect("chmod sandbox root");
        let home = root.path().join("home");
        let xdg_config = root.path().join("xdg-config");
        let runtime_dir = root.path().join("rt");
        let bin_dir = root.path().join("bin");
        for dir in [&home, &xdg_config, &runtime_dir, &bin_dir] {
            fs::create_dir_all(dir).expect("create sandbox subdirectory");
            fs::set_permissions(dir, Permissions::from_mode(0o700))
                .expect("chmod sandbox subdirectory");
        }
        write_stub(&bin_dir, "systemctl");
        write_stub(&bin_dir, "launchctl");
        Self {
            _root: root,
            home,
            xdg_config,
            runtime_dir,
            bin_dir,
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "test support helper: setup failure fails the calling test"
)]
pub(crate) fn short_temp_dir() -> TempDir {
    Builder::new()
        .prefix("cm-")
        .tempdir_in("/tmp")
        .expect("create short tempdir in /tmp")
}

#[expect(
    clippy::expect_used,
    reason = "test support helper: setup failure fails the calling test"
)]
fn write_stub(dir: &Path, name: &str) {
    let path = dir.join(name);
    fs::write(&path, STUB_SCRIPT).expect("write stub script");
    fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("chmod stub script");
}
