//! Remote Git URL parsing, host normalization, and credential redaction.

use std::fmt;

#[doc(inline)]
pub use ctl_text::{normalize_host, redact_userinfo};
use thiserror::Error;

/// A parsed `owner/name` repository slug.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RepoSlug {
    /// Repository owner (user or organization).
    pub owner: String,
    /// Repository name with any trailing `.git` suffix removed.
    pub name: String,
}

impl RepoSlug {
    /// Formats the slug as `owner/name`.
    #[must_use]
    pub fn as_slug(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for RepoSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { owner, name } = self;
        write!(f, "{owner}/{name}")
    }
}

impl From<RemoteRepo> for RepoSlug {
    fn from(remote: RemoteRepo) -> Self {
        let RemoteRepo {
            host: _,
            owner,
            name,
        } = remote;
        Self { owner, name }
    }
}

/// A parsed Git remote repository reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RemoteRepo {
    /// Normalized lowercase hostname with any port stripped.
    pub host: String,
    /// Repository owner (user or organization).
    pub owner: String,
    /// Repository name with any trailing `.git` suffix removed.
    pub name: String,
}

impl RemoteRepo {
    /// Formats the repository slug as `owner/name`.
    #[must_use]
    pub fn slug(&self) -> String {
        let Self {
            host: _,
            owner,
            name,
        } = self;
        format!("{owner}/{name}")
    }

    /// Formats the canonical HTTPS Smart HTTP clone/push URL for this remote.
    #[must_use]
    pub fn https_url(&self) -> String {
        let Self { host, owner, name } = self;
        format!("https://{host}/{owner}/{name}.git")
    }
}

/// Failures when parsing a Git remote URL or `owner/name` slug.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RemoteError {
    /// The input is not a valid `owner/name` slug.
    #[error("repository slug must be `owner/name`, got `{input}`")]
    InvalidSlug {
        /// Redacted input string.
        input: String,
    },
    /// The URL scheme or syntax is unsupported.
    #[error("unsupported Git remote URL `{url}`")]
    UnsupportedUrl {
        /// Redacted input URL.
        url: String,
    },
    /// The remote URL has no host component.
    #[error("Git remote URL `{url}` has no host")]
    MissingHost {
        /// Redacted input URL.
        url: String,
    },
    /// The remote URL has no repository path component.
    #[error("Git remote URL `{url}` has no repository path")]
    MissingPath {
        /// Redacted input URL.
        url: String,
    },
}

/// Parses an `owner/name` slug, stripping an optional trailing `.git`.
///
/// # Errors
///
/// Returns [`RemoteError::InvalidSlug`] when `slug` does not contain exactly
/// two non-empty path segments.
pub fn parse_slug(slug: &str) -> Result<RepoSlug, RemoteError> {
    let trimmed = slug.trim().trim_matches('/');
    let Some((owner, raw_name)) = trimmed.split_once('/') else {
        return Err(RemoteError::InvalidSlug {
            input: redact_userinfo(slug),
        });
    };
    let name = raw_name.strip_suffix(".git").unwrap_or(raw_name);
    if owner.is_empty() || name.is_empty() || raw_name.contains('/') {
        return Err(RemoteError::InvalidSlug {
            input: redact_userinfo(slug),
        });
    }
    Ok(RepoSlug {
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

/// Parses `https://`, `http://`, `ssh://`, and scp-style `[user@]host:owner/repo`
/// Git remote URLs, stripping optional ports and `.git` suffixes.
///
/// # Errors
///
/// Returns [`RemoteError`] when the URL uses an unsupported scheme, lacks a
/// host or path, or does not end in a valid `owner/name` path.
pub fn parse_remote(url: &str) -> Result<RemoteRepo, RemoteError> {
    let trimmed = url.trim();
    trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("ssh://"))
        .map_or_else(
            || {
                if trimmed.contains("://") {
                    Err(RemoteError::UnsupportedUrl {
                        url: redact_userinfo(trimmed),
                    })
                } else {
                    parse_scp_remote(trimmed)
                }
            },
            |rest| parse_scheme_remote(rest, &redact_userinfo(trimmed)),
        )
}

fn parse_scheme_remote(rest: &str, redacted: &str) -> Result<RemoteRepo, RemoteError> {
    let (authority, path) = rest
        .split_once('/')
        .ok_or_else(|| RemoteError::MissingPath {
            url: redacted.to_owned(),
        })?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    finish_remote(host_port, path, redacted)
}

fn parse_scp_remote(trimmed: &str) -> Result<RemoteRepo, RemoteError> {
    // Scp-style `[user@]host:owner/repo[.git]`. Restrict the `@` strip to the
    // portion before the first `/` so `user:secret@host:bad` never leaks
    // `secret`, while `git@host:acme/app@v2.git` keeps its repository name.
    let head_end = trimmed.find('/').unwrap_or(trimmed.len());
    let scp_redacted = trimmed
        .split_at_checked(head_end)
        .and_then(|(head, _)| head.rfind('@'))
        .and_then(|idx| trimmed.get(idx + 1..))
        .unwrap_or(trimmed);
    let (host_part, path) =
        scp_redacted
            .split_once(':')
            .ok_or_else(|| RemoteError::UnsupportedUrl {
                url: scp_redacted.to_owned(),
            })?;
    finish_remote(host_part, path, scp_redacted)
}

fn finish_remote(host_part: &str, path: &str, redacted: &str) -> Result<RemoteRepo, RemoteError> {
    let host = normalize_host(host_part);
    if host.is_empty() {
        return Err(RemoteError::MissingHost {
            url: redacted.to_owned(),
        });
    }
    #[expect(
        clippy::map_err_ignore,
        reason = "report the redacted full URL rather than an unredacted path slice"
    )]
    let slug = parse_slug(path).map_err(|_| RemoteError::InvalidSlug {
        input: redacted.to_owned(),
    })?;
    Ok(RemoteRepo {
        host,
        owner: slug.owner,
        name: slug.name,
    })
}
