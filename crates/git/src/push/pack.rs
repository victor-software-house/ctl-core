//! Minimal Git PACK v2 object collector and binary encoder
//! (`gitformat-pack(5)`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use gix::hash::{self, Kind as HashKind};
use gix::objs::Kind as ObjKind;
use gix::objs::tree::EntryKind;

use super::PushError;

const OBJ_COMMIT: u8 = 1;
const OBJ_TREE: u8 = 2;
const OBJ_BLOB: u8 = 3;
const OBJ_TAG: u8 = 4;

/// A raw uncompressed Git object ready for PACK v2 encoding.
#[derive(Debug)]
pub(super) struct PackObject {
    pub(super) object_code: u8,
    pub(super) bytes: Vec<u8>,
}

/// Collects the minimal set of tags, commits, trees, and blobs reachable from
/// `new_oid` that are not already reachable from `remote_oids`.
pub(super) fn collect_push_objects(
    repo: &gix::Repository,
    new_oid: gix::ObjectId,
    remote_oids: &BTreeSet<gix::ObjectId>,
) -> Result<Vec<PackObject>, PushError> {
    let mut packed_oids = BTreeSet::new();
    let mut out = Vec::new();
    let mut target_oid = new_oid;
    let target_kind = loop {
        let object = repo
            .find_object(target_oid)
            .map_err(|err| PushError::Pack {
                message: format!("read object {target_oid}: {err}"),
            })?;
        if object.kind == ObjKind::Tag {
            push_raw_object(repo, target_oid, &mut packed_oids, &mut out)?;
            let tag = object.into_tag();
            target_oid = tag
                .target_id()
                .map_err(|err| PushError::Pack {
                    message: format!("read tag {target_oid} target: {err}"),
                })?
                .detach();
            continue;
        }
        break object.kind;
    };

    match target_kind {
        ObjKind::Blob => {
            push_raw_object(repo, target_oid, &mut packed_oids, &mut out)?;
            return Ok(out);
        }
        ObjKind::Tree => {
            collect_tree_diff_against(repo, target_oid, &[], &mut packed_oids, &mut out)?;
            return Ok(out);
        }
        ObjKind::Commit | ObjKind::Tag => {}
    }

    let local_remote_commits: Vec<gix::ObjectId> = remote_oids
        .iter()
        .filter_map(|oid| {
            repo.find_object(*oid)
                .ok()
                .and_then(|object| object.peel_to_commit().ok())
                .map(|commit| commit.id().detach())
        })
        .collect();

    let walk = repo
        .rev_walk([target_oid])
        .with_hidden(local_remote_commits)
        .all()
        .map_err(|err| PushError::Pack {
            message: format!("walk commits from {target_oid}: {err}"),
        })?;

    let mut commits_to_send = Vec::new();
    let mut sending_commits = BTreeSet::new();
    for info in walk {
        let info = info.map_err(|err| PushError::Pack {
            message: format!("read commit while walking {target_oid}: {err}"),
        })?;
        if sending_commits.insert(info.id) {
            commits_to_send.push(info.id);
        }
    }

    for commit_oid in commits_to_send {
        push_raw_object(repo, commit_oid, &mut packed_oids, &mut out)?;
        let commit = repo
            .find_commit(commit_oid)
            .map_err(|err| PushError::Pack {
                message: format!("read commit {commit_oid}: {err}"),
            })?;
        let tree_oid = commit
            .tree_id()
            .map_err(|err| PushError::Pack {
                message: format!("read commit {commit_oid} tree id: {err}"),
            })?
            .detach();
        let mut parent_trees = Vec::new();
        for parent_id in commit.parent_ids() {
            if let Ok(parent_commit) = repo.find_commit(parent_id.detach())
                && let Ok(parent_tree_id) = parent_commit.tree_id()
            {
                let parent_tree_oid = parent_tree_id.detach();
                if !parent_trees.contains(&parent_tree_oid) {
                    parent_trees.push(parent_tree_oid);
                }
            }
        }
        collect_tree_diff_against(repo, tree_oid, &parent_trees, &mut packed_oids, &mut out)?;
    }
    Ok(out)
}

fn collect_tree_diff_against(
    repo: &gix::Repository,
    new_tree_oid: gix::ObjectId,
    parent_tree_oids: &[gix::ObjectId],
    packed_oids: &mut BTreeSet<gix::ObjectId>,
    out: &mut Vec<PackObject>,
) -> Result<(), PushError> {
    if parent_tree_oids.contains(&new_tree_oid) || packed_oids.contains(&new_tree_oid) {
        return Ok(());
    }
    push_raw_object(repo, new_tree_oid, packed_oids, out)?;
    let new_tree = repo
        .find_tree(new_tree_oid)
        .map_err(|err| PushError::Pack {
            message: format!("read tree {new_tree_oid}: {err}"),
        })?;

    let mut parent_entries: BTreeMap<Vec<u8>, Vec<(EntryKind, gix::ObjectId)>> = BTreeMap::new();
    for &parent_tree_oid in parent_tree_oids {
        let parent_tree = repo
            .find_tree(parent_tree_oid)
            .map_err(|err| PushError::Pack {
                message: format!("read parent tree {parent_tree_oid}: {err}"),
            })?;
        for entry in parent_tree.iter() {
            let entry = entry.map_err(|err| PushError::Pack {
                message: format!("decode parent tree entry in {parent_tree_oid}: {err}"),
            })?;
            parent_entries
                .entry(entry.filename().to_vec())
                .or_default()
                .push((entry.mode().kind(), entry.object_id()));
        }
    }

    for entry in new_tree.iter() {
        let entry = entry.map_err(|err| PushError::Pack {
            message: format!("decode tree entry in {new_tree_oid}: {err}"),
        })?;
        let oid = entry.object_id();
        if packed_oids.contains(&oid) {
            continue;
        }
        let filename: &[u8] = entry.filename();
        let matching_parents = parent_entries.get(filename);
        if matching_parents
            .is_some_and(|entries| entries.iter().any(|(_, parent_oid)| *parent_oid == oid))
        {
            continue;
        }
        match entry.mode().kind() {
            EntryKind::Tree => {
                let mut child_parents = Vec::new();
                if let Some(entries) = matching_parents {
                    for &(parent_kind, parent_oid) in entries {
                        if parent_kind == EntryKind::Tree && !child_parents.contains(&parent_oid) {
                            child_parents.push(parent_oid);
                        }
                    }
                }
                collect_tree_diff_against(repo, oid, &child_parents, packed_oids, out)?;
            }
            EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link => {
                push_raw_object(repo, oid, packed_oids, out)?;
            }
            EntryKind::Commit => {}
        }
    }
    Ok(())
}

fn push_raw_object(
    repo: &gix::Repository,
    oid: gix::ObjectId,
    packed_oids: &mut BTreeSet<gix::ObjectId>,
    out: &mut Vec<PackObject>,
) -> Result<(), PushError> {
    if !packed_oids.insert(oid) {
        return Ok(());
    }
    let object = repo
        .find_object(oid)
        .map_err(|err| PushError::Pack {
            message: format!("read object {oid}: {err}"),
        })?
        .detach();
    let object_code = match object.kind {
        ObjKind::Commit => OBJ_COMMIT,
        ObjKind::Tree => OBJ_TREE,
        ObjKind::Blob => OBJ_BLOB,
        ObjKind::Tag => OBJ_TAG,
    };
    out.push(PackObject {
        object_code,
        bytes: object.data,
    });
    Ok(())
}

/// Encodes `objects` into a canonical Git PACK v2 byte stream with a trailing
/// `hash_kind` checksum (`gitformat-pack(5)`).
pub(super) fn encode_pack_v2(
    objects: &[PackObject],
    hash_kind: HashKind,
) -> Result<Vec<u8>, PushError> {
    let count = u32::try_from(objects.len()).map_err(|err| PushError::Pack {
        message: format!("pack object count exceeds u32::MAX: {err}"),
    })?;
    let mut pack = Vec::new();
    pack.extend_from_slice(b"PACK");
    pack.extend_from_slice(&2_u32.to_be_bytes());
    pack.extend_from_slice(&count.to_be_bytes());

    for object in objects {
        write_entry_header(object.object_code, object.bytes.len(), &mut pack)?;
        let mut encoder = ZlibEncoder::new(&mut pack, Compression::default());
        encoder
            .write_all(&object.bytes)
            .map_err(|err| PushError::Pack {
                message: format!("compress pack object: {err}"),
            })?;
        let _ = encoder.finish().map_err(|err| PushError::Pack {
            message: format!("finish pack object compression: {err}"),
        })?;
    }

    let mut hasher = hash::hasher(hash_kind);
    hasher.update(&pack);
    let digest = hasher.try_finalize().map_err(|err| PushError::Pack {
        message: format!("compute PACK v2 checksum: {err}"),
    })?;
    pack.extend_from_slice(digest.as_bytes());
    Ok(pack)
}

fn write_entry_header(kind: u8, mut size: usize, out: &mut Vec<u8>) -> Result<(), PushError> {
    if !(1..=4).contains(&kind) {
        return Err(PushError::Pack {
            message: format!("unsupported PACK object type {kind}"),
        });
    }
    let low = u8::try_from(size & 0x0f).map_err(|err| PushError::Pack {
        message: format!("4-bit pack size mask: {err}"),
    })?;
    size >>= 4;
    let first = (kind << 4) | low | if size > 0 { 0x80 } else { 0 };
    out.push(first);
    while size > 0 {
        let chunk = u8::try_from(size & 0x7f).map_err(|err| PushError::Pack {
            message: format!("7-bit pack size mask: {err}"),
        })?;
        size >>= 7;
        out.push(chunk | if size > 0 { 0x80 } else { 0 });
    }
    Ok(())
}
