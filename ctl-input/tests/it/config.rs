//! Repository configuration discovery via `ConfigLocator`:
//! `.config/<name>.<ext>`, optional repo-root fallback, explicit overrides,
//! and strict ambiguity rejection.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, process};

use ctl_input::{CONFIG_DIR, ConfigLocator, Formats, JSON, TOML, YAML};
use serde::Deserialize;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    #[expect(
        clippy::unwrap_used,
        reason = "a test helper: a failure here is the calling test failing"
    )]
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("ctl-input-config-{label}-{}-{id}", process::id()));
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
    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let target = self.0.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&target, text).unwrap();
        target
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Deserialize, PartialEq)]
struct ToolConfig {
    name: String,
}

#[test]
fn candidates_put_toml_first_and_dot_config_before_root() {
    assert_eq!(CONFIG_DIR, ".config");
    let locator = ConfigLocator::new("ver").allow_root();
    let candidates = locator.candidates(Path::new("repo"));
    assert_eq!(
        candidates,
        [
            PathBuf::from("repo/.config/ver.toml"),
            PathBuf::from("repo/.config/ver.yaml"),
            PathBuf::from("repo/.config/ver.yml"),
            PathBuf::from("repo/.config/ver.json"),
            PathBuf::from("repo/ver.toml"),
            PathBuf::from("repo/ver.yaml"),
            PathBuf::from("repo/ver.yml"),
            PathBuf::from("repo/ver.json"),
        ]
    );
}

#[test]
fn empty_dir_disables_subdirectory_candidates() {
    let locator = ConfigLocator::new("ver")
        .dir("")
        .allow_root()
        .formats(Formats::empty().add(&TOML));
    assert_eq!(
        locator.candidates(Path::new("repo")),
        [PathBuf::from("repo/ver.toml")]
    );
}

#[test]
fn discovers_single_dot_config_toml_and_opens_it() {
    let dir = TempDir::new("single-dot-config");
    let path = dir.write(".config/ver.toml", "name = \"demo\"");
    let locator = ConfigLocator::new("ver").allow_root();
    assert_eq!(locator.find(dir.path()).unwrap(), Some(path));
    let parsed: ToolConfig = locator.open(dir.path()).unwrap().unwrap().parse().unwrap();
    assert_eq!(
        parsed,
        ToolConfig {
            name: "demo".to_owned(),
        }
    );
}

#[test]
fn root_config_requires_allow_root() {
    let dir = TempDir::new("root-opt-in");
    let path = dir.write("ver.toml", "name = \"root\"");
    assert_eq!(ConfigLocator::new("ver").find(dir.path()).unwrap(), None);
    assert_eq!(
        ConfigLocator::new("ver")
            .allow_root()
            .find(dir.path())
            .unwrap(),
        Some(path)
    );
}

#[test]
fn rejects_ambiguity_between_dot_config_and_root() {
    let dir = TempDir::new("ambiguous-root");
    dir.write(".config/ver.toml", "name = \"dot-config\"");
    dir.write("ver.toml", "name = \"root\"");
    let error = ConfigLocator::new("ver")
        .allow_root()
        .find(dir.path())
        .unwrap_err();
    assert_eq!(
        error.problems[0].message,
        "ambiguous configuration: found .config/ver.toml and ver.toml; keep only one"
    );
}

#[test]
fn rejects_ambiguity_across_formats_and_yaml_extensions() {
    let dir = TempDir::new("ambiguous-formats");
    dir.write(".config/ver.toml", "name = \"toml\"");
    dir.write(".config/ver.yaml", "name: yaml");
    dir.write(".config/ver.yml", "name: yml");
    let error = ConfigLocator::new("ver").open(dir.path()).unwrap_err();
    assert_eq!(
        error.problems[0].message,
        "ambiguous configuration: found .config/ver.toml, .config/ver.yaml, and .config/ver.yml; keep only one"
    );
}

#[test]
fn explicit_override_bypasses_ambiguity_and_opens_directly() {
    let dir = TempDir::new("explicit-override");
    dir.write(".config/ver.toml", "name = \"dot-config\"");
    dir.write("ver.toml", "name = \"root\"");
    let custom = dir.write("custom.json", "{\"name\": \"explicit\"}");
    let locator = ConfigLocator::new("ver").allow_root();
    assert_eq!(
        locator.resolve(dir.path(), Some(&custom)).unwrap(),
        Some(custom.clone())
    );
    let parsed: ToolConfig = locator
        .open_or_explicit(dir.path(), Some(&custom))
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        parsed,
        ToolConfig {
            name: "explicit".to_owned(),
        }
    );
}

#[test]
fn custom_formats_and_dir_scope_candidates() {
    let dir = TempDir::new("custom-formats");
    dir.write("cfg/tool.yaml", "name: yaml");
    let json_path = dir.write("cfg/tool.json", "{\"name\": \"json\"}");
    let json_only = ConfigLocator::new("tool")
        .dir("cfg")
        .formats(Formats::empty().add(&JSON));
    assert_eq!(json_only.find(dir.path()).unwrap(), Some(json_path));
    let both = ConfigLocator::new("tool")
        .dir("cfg")
        .formats(Formats::empty().add(&YAML).add(&JSON));
    assert!(
        both.find(dir.path())
            .unwrap_err()
            .to_string()
            .contains("ambiguous configuration")
    );
}

#[test]
fn dot_config_as_a_file_does_not_fail_discovery() {
    let dir = TempDir::new("dot-config-file");
    dir.write(".config", "not a directory");
    let root_path = dir.write("ver.toml", "name = \"root\"");
    assert_eq!(
        ConfigLocator::new("ver")
            .allow_root()
            .find(dir.path())
            .unwrap(),
        Some(root_path)
    );
}

#[cfg(unix)]
#[test]
fn broken_symlink_at_candidate_is_not_silently_ignored() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("broken-symlink");
    fs::create_dir_all(dir.path().join(".config")).unwrap();
    let broken = dir.path().join(".config/ver.toml");
    symlink(dir.path().join("does-not-exist.toml"), &broken).unwrap();
    let locator = ConfigLocator::new("ver");
    assert_eq!(locator.find(dir.path()).unwrap(), Some(broken));
    let _ = locator.open(dir.path()).unwrap_err();
}
