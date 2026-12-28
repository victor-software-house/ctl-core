//! Test fixture helpers for `ctl-git` integration tests.

#![expect(
    clippy::expect_used,
    reason = "integration test fixture helpers unwrap git and tempdir setup"
)]

#[cfg(feature = "push")]
use std::fs;
use std::path::Path;
use std::process::Command;

use ctl_git::discover;
#[cfg(feature = "push")]
use ctl_git::head_oid;
#[cfg(feature = "push")]
use gix::ObjectId;
use tempfile::TempDir;

pub(crate) fn empty_temp_dir() -> TempDir {
    TempDir::new().expect("tempdir")
}

pub(crate) fn init_unborn_repo() -> (TempDir, gix::Repository) {
    let dir = TempDir::new().expect("tempdir");
    run_git(dir.path(), &["init", "-b", "main"]);
    let repo = discover(dir.path()).expect("discover unborn repo");
    (dir, repo)
}

pub(crate) fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed");
}

#[cfg(feature = "push")]
pub(crate) fn init_two_commit_and_tag_repo()
-> (TempDir, gix::Repository, ObjectId, ObjectId, ObjectId) {
    let dir = TempDir::new().expect("tempdir");
    run_git(dir.path(), &["init", "-b", "main"]);
    run_git(dir.path(), &["config", "user.name", "Test"]);
    run_git(dir.path(), &["config", "user.email", "test@example.test"]);
    fs::create_dir_all(dir.path().join("nested")).expect("mkdir");
    fs::write(dir.path().join("README.md"), "v1\n").expect("write v1");
    fs::write(dir.path().join("nested/a.txt"), "alpha\n").expect("write a");
    run_git(dir.path(), &["add", "."]);
    run_git(dir.path(), &["commit", "-m", "first"]);
    let repo = discover(dir.path()).expect("discover");
    let first_oid = head_oid(&repo).expect("first oid");

    fs::write(dir.path().join("nested/b.txt"), "beta\n").expect("write b");
    run_git(dir.path(), &["add", "."]);
    run_git(dir.path(), &["commit", "-m", "second"]);
    let second_oid = head_oid(&repo).expect("second oid");

    run_git(dir.path(), &["tag", "-a", "v1.0.0", "-m", "release v1"]);
    let out = Command::new("git")
        .args(["rev-parse", "refs/tags/v1.0.0"])
        .current_dir(dir.path())
        .output()
        .expect("rev-parse tag");
    let tag_hex = String::from_utf8(out.stdout).expect("utf8");
    let tag_oid = ObjectId::from_hex(tag_hex.trim().as_bytes()).expect("tag oid");

    (dir, repo, first_oid, second_oid, tag_oid)
}
