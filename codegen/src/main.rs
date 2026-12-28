//! Generates `ctl-forge` REST API bindings from vendored OpenAPI specs.

mod split;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs, io, mem};

use progeny::{
    Config as ProgenyConfig, DateTimeCrate, Decoding, Derive, Docs, Emit, Packaging, SerdeImpl,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use split::{SplitError, split_github_output};
use thiserror::Error;
use toml::de::Error as TomlError;

/// Fixed operation keys of an OpenAPI 3.1.0 Path Item Object (section 4.7.9).
///
/// Used only while pre-slicing raw OpenAPI JSON by tag to distinguish operation
/// entries from Path Item metadata (`summary`, `description`, `servers`,
/// `parameters`, `$ref`).
const OPENAPI_PATH_ITEM_OPERATIONS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

#[derive(Debug, Deserialize)]
struct SchemasManifest {
    github: GitHubSchema,
}

#[derive(Debug, Deserialize)]
struct GitHubSchema {
    api_version: String,
    spec: PathBuf,
    out_dir: PathBuf,
    tags: Vec<String>,
}

#[derive(Debug, Error)]
pub(crate) enum CodegenError {
    #[error("read {path}: {source}")]
    Read {
        path: PathBuf,
        source: io::Error,
    },
    #[error("write {path}: {source}")]
    Write {
        path: PathBuf,
        source: io::Error,
    },
    #[error("parse manifest {path}: {source}")]
    Manifest {
        path: PathBuf,
        source: TomlError,
    },
    #[error("parse OpenAPI JSON {path}: {source}")]
    OpenApiJson {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("invalid OpenAPI structure: {0}")]
    InvalidSpec(String),
    #[error("progeny rejected spec: {0}")]
    Progeny(#[from] progeny::RejectError),
    #[error("split generated output: {0}")]
    Split(#[from] SplitError),
    #[error("render template: {0}")]
    Template(String),
    #[error("generated files are out of date: {0}")]
    OutOfDate(String),
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("codegen failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), CodegenError> {
    let check_only = env::args().any(|arg| arg == "--check");
    let root = repo_root();
    let manifest_path = root.join(".config/forge-schemas.toml");
    let manifest_raw = fs::read_to_string(&manifest_path).map_err(|source| CodegenError::Read {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest: SchemasManifest =
        toml::from_str(&manifest_raw).map_err(|source| CodegenError::Manifest {
            path: manifest_path,
            source,
        })?;

    let spec_path = root.join(&manifest.github.spec);
    let spec_raw = fs::read_to_string(&spec_path).map_err(|source| CodegenError::Read {
        path: spec_path.clone(),
        source,
    })?;
    let mut doc: Value =
        serde_json::from_str(&spec_raw).map_err(|source| CodegenError::OpenApiJson {
            path: spec_path,
            source,
        })?;

    let allowed_tags: BTreeSet<&str> = manifest.github.tags.iter().map(String::as_str).collect();
    let op_tags = slice_openapi_by_tags(&mut doc, &allowed_tags)?;

    let sliced_bytes = serde_json::to_vec(&doc).map_err(|source| CodegenError::OpenApiJson {
        path: PathBuf::from("<sliced>"),
        source,
    })?;

    let mut cfg = ProgenyConfig {
        emit: Emit {
            types: true,
            client: true,
            server: false,
        },
        docs: Docs::None,
        decoding: Decoding::Lenient,
        serde_impl: SerdeImpl::HandWrittenWhereEligible,
        packaging: Packaging::Crate,
        ..ProgenyConfig::default()
    };
    cfg.formats.date_time = DateTimeCrate::Jiff;
    cfg.derives.insert(Derive::Default);
    cfg.package.name = "ctl_forge_github".to_owned();

    let output = progeny::generate(&sliced_bytes, &cfg)?;
    let spec_display = manifest.github.spec.to_string_lossy();
    let generated = split_github_output(
        &output.files,
        &op_tags,
        &manifest.github.tags,
        &spec_display,
        &manifest.github.api_version,
    )?;

    // `out_dir` is e.g. `crates/forge/src/github/generated`; its parent holds
    // `generated.rs`.
    let out_dir = root.join(&manifest.github.out_dir);
    let github_dir = out_dir
        .parent()
        .ok_or_else(|| CodegenError::Split("out_dir has no parent".to_owned()))?;

    let mut expected_paths: BTreeSet<PathBuf> = BTreeSet::new();
    let mut stale: Vec<String> = Vec::new();
    let mut written = 0usize;

    for (rel, content) in &generated {
        let dest = github_dir.join(rel);
        expected_paths.insert(dest.clone());
        let current = fs::read_to_string(&dest).ok();
        if current.as_deref() == Some(content.as_str()) {
            continue;
        }
        let rel_from_root = dest
            .strip_prefix(&root)
            .unwrap_or(&dest)
            .display()
            .to_string();
        if check_only {
            stale.push(format!("  stale: {rel_from_root}"));
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|source| CodegenError::Write {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(&dest, content)
                .map_err(|source| CodegenError::Write { path: dest, source })?;
            written += 1;
        }
    }

    // Detect or remove unexpected extra files inside `out_dir`.
    if out_dir.exists() {
        let mut existing = Vec::new();
        collect_files(&out_dir, &mut existing)?;
        for path in existing {
            if !expected_paths.contains(&path) {
                let rel_from_root = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                if check_only {
                    stale.push(format!("  extra: {rel_from_root}"));
                } else {
                    fs::remove_file(&path)
                        .map_err(|source| CodegenError::Write { path, source })?;
                }
            }
        }
    }

    if !stale.is_empty() {
        return Err(CodegenError::OutOfDate(stale.join("\n")));
    }

    eprintln!(
        "github {} ({} ops across {} tags): {} generated files ({} written, check_only={check_only})",
        manifest.github.api_version,
        op_tags.len(),
        allowed_tags.len(),
        generated.len(),
        written,
    );
    Ok(())
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CodegenError> {
    let entries = fs::read_dir(dir).map_err(|source| CodegenError::Read {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| CodegenError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn slice_openapi_by_tags(
    doc: &mut Value,
    allowed_tags: &BTreeSet<&str>,
) -> Result<BTreeMap<String, String>, CodegenError> {
    let root = doc
        .as_object_mut()
        .ok_or_else(|| CodegenError::InvalidSpec("root is not a JSON object".to_owned()))?;
    let paths_val = root
        .get_mut("paths")
        .ok_or_else(|| CodegenError::InvalidSpec("missing top-level `paths`".to_owned()))?;
    let paths = paths_val
        .as_object_mut()
        .ok_or_else(|| CodegenError::InvalidSpec("`paths` is not a JSON object".to_owned()))?;

    let mut kept_paths = Map::new();
    let mut op_tags = BTreeMap::new();

    for (path_key, path_item) in mem::take(paths) {
        let Some(mut item_obj) = path_item.as_object().cloned() else {
            continue;
        };
        let mut kept_any_op = false;
        let mut new_item = Map::new();

        for (k, v) in mem::take(&mut item_obj) {
            if OPENAPI_PATH_ITEM_OPERATIONS.contains(&k.as_str()) {
                let matched_tag = v
                    .get("tags")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .find(|tag| allowed_tags.contains(tag))
                    })
                    .map(str::to_owned);
                if let Some(tag) = matched_tag {
                    if let Some(op_id) = v.get("operationId").and_then(Value::as_str) {
                        op_tags.insert(op_id.to_owned(), tag);
                    }
                    new_item.insert(k, v);
                    kept_any_op = true;
                }
            } else {
                new_item.insert(k, v);
            }
        }

        if kept_any_op {
            kept_paths.insert(path_key, Value::Object(new_item));
        }
    }

    *paths = kept_paths;

    if let Some(Value::Array(tags)) = root.get_mut("tags") {
        tags.retain(|entry| {
            entry
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| allowed_tags.contains(name))
        });
    }

    Ok(op_tags)
}

fn repo_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}
