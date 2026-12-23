//! Pure-Rust `gix` local repository inspection helpers.

use std::error::Error as StdError;
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice as _;
use gix::remote::Direction;
use thiserror::Error;

/// Failures when opening or inspecting a local Git repository with `gix`.
#[derive(Debug, Error)]
pub enum RepoError {
    /// Discovering the Git repository failed.
    #[error("open git repository from {}: {source}", path.display())]
    Discover {
        /// Starting path for discovery.
        path: PathBuf,
        /// Underlying `gix` discovery error.
        #[source]
        source: Box<dyn StdError + Send + Sync>,
    },
    /// The named remote does not exist or could not be loaded.
    #[error("find git remote `{name}`: {source}")]
    RemoteNotFound {
        /// Remote name (for example `origin`).
        name: String,
        /// Underlying `gix` remote error.
        #[source]
        source: Box<dyn StdError + Send + Sync>,
    },
    /// The remote has no URL configured for the requested direction.
    #[error("git remote `{name}` has no configured URL")]
    MissingRemoteUrl {
        /// Remote name.
        name: String,
    },
    /// Resolving `HEAD` to a commit failed.
    #[error("resolve HEAD commit: {source}")]
    HeadCommit {
        /// Underlying `gix` HEAD commit error.
        #[source]
        source: Box<dyn StdError + Send + Sync>,
    },
}

/// Discovers and opens the Git repository enclosing `path`.
///
/// # Errors
///
/// Returns [`RepoError::Discover`] when `path` is not inside a Git repository
/// or the repository cannot be opened.
pub fn discover(path: &Path) -> Result<gix::Repository, RepoError> {
    gix::discover(path).map_err(|source| RepoError::Discover {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// Returns the fetch URL configured for `origin`.
///
/// # Errors
///
/// Returns [`RepoError::RemoteNotFound`] or [`RepoError::MissingRemoteUrl`]
/// when `origin` is absent or has no fetch URL.
pub fn origin_url(repo: &gix::Repository) -> Result<String, RepoError> {
    remote_url(repo, "origin")
}

/// Returns the fetch URL configured for `remote_name`.
///
/// # Errors
///
/// Returns [`RepoError::RemoteNotFound`] or [`RepoError::MissingRemoteUrl`]
/// when `remote_name` is absent or has no fetch URL.
pub fn remote_url(repo: &gix::Repository, remote_name: &str) -> Result<String, RepoError> {
    let remote = repo
        .find_remote(remote_name)
        .map_err(|source| RepoError::RemoteNotFound {
            name: remote_name.to_owned(),
            source: Box::new(source),
        })?;
    let url = remote
        .url(Direction::Fetch)
        .ok_or_else(|| RepoError::MissingRemoteUrl {
            name: remote_name.to_owned(),
        })?;
    Ok(url.to_bstring().to_str_lossy().into_owned())
}

/// Returns the object ID of the current `HEAD` commit.
///
/// # Errors
///
/// Returns [`RepoError::HeadCommit`] when `HEAD` is unborn or cannot be peeled
/// to a commit.
pub fn head_oid(repo: &gix::Repository) -> Result<gix::ObjectId, RepoError> {
    let commit = repo.head_commit().map_err(|source| RepoError::HeadCommit {
        source: Box::new(source),
    })?;
    Ok(commit.id().detach())
}
