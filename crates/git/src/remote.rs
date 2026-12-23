//! Remote Git URL parsing, host normalization, and credential redaction.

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
        format!("{}/{}", self.owner, self.name)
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
        format!("{}/{}", self.owner, self.name)
    }

    /// Formats the canonical HTTPS Smart HTTP clone/push URL for this remote.
    #[must_use]
    pub fn https_url(&self) -> String {
        format!("https://{}/{}/{}.git", self.host, self.owner, self.name)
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

/// Normalizes a hostname by trimming whitespace, stripping a port or trailing
/// dot, and lowercasing ASCII characters.
#[must_use]
pub fn normalize_host(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_port = trimmed.strip_prefix('[').map_or_else(
        || {
            if trimmed.matches(':').count() == 1 {
                trimmed.split_once(':').map_or(trimmed, |(host, _)| host)
            } else {
                trimmed
            }
        },
        |rest| {
            rest.split_once(']')
                .map_or(trimmed, |(bracketed, _)| bracketed)
        },
    );
    without_port.trim_end_matches('.').to_ascii_lowercase()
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
    let redacted = redact_userinfo(trimmed);

    if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("ssh://"))
    {
        let Some((authority, path)) = rest.split_once('/') else {
            return Err(RemoteError::MissingPath { url: redacted });
        };
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let host = normalize_host(host_port);
        if host.is_empty() {
            return Err(RemoteError::MissingHost { url: redacted });
        }
        let slug = parse_slug(path)?;
        return Ok(RemoteRepo {
            host,
            owner: slug.owner,
            name: slug.name,
        });
    }

    if trimmed.contains("://") {
        return Err(RemoteError::UnsupportedUrl { url: redacted });
    }

    // Scp-style `[user@]host:owner/repo[.git]`
    let Some((host_part, path)) = trimmed.split_once(':') else {
        return Err(RemoteError::UnsupportedUrl { url: redacted });
    };
    let host_only = host_part
        .rsplit_once('@')
        .map_or(host_part, |(_, host)| host);
    let host = normalize_host(host_only);
    if host.is_empty() {
        return Err(RemoteError::MissingHost { url: redacted });
    }
    let slug = parse_slug(path)?;
    Ok(RemoteRepo {
        host,
        owner: slug.owner,
        name: slug.name,
    })
}

/// Removes `userinfo@` credentials from `scheme://` URLs while preserving the
/// scheme, host, port, and path.
#[must_use]
pub fn redact_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(authority_end);
    if let Some((_, host_port)) = authority.rsplit_once('@') {
        return format!("{scheme}://{host_port}{suffix}");
    }
    if let Some((before_at, after_at)) = rest.rsplit_once('@')
        && before_at.contains(':')
    {
        return format!("{scheme}://{after_at}");
    }
    url.to_owned()
}
