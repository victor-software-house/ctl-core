//! Host allowlist and HTTPS scheme enforcement for forge APIs.

use std::collections::BTreeSet;

use reqwest::Url;
use thiserror::Error;

/// Failures when validating a forge hostname or API base URL against an
/// [`AllowedHosts`] policy.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HostError {
    /// The URL could not be parsed or contained no host.
    #[error("invalid forge URL `{url}`: {reason}")]
    InvalidUrl {
        /// Redacted URL.
        url: String,
        /// Parse error description.
        reason: String,
    },
    /// The URL used cleartext HTTP or an unsupported scheme.
    #[error("refusing insecure or unsupported forge URL `{url}` (HTTPS required)")]
    InsecureScheme {
        /// Redacted URL.
        url: String,
    },
    /// The normalized hostname is not permitted by the allowlist.
    #[error("refusing forge request to host `{host}` outside the allowed host list")]
    HostNotAllowed {
        /// Normalized host that was rejected.
        host: String,
    },
}

/// Normalizes a forge hostname: trims whitespace, strips brackets/port and
/// trailing dots, and lowercases ASCII characters.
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

/// Normalizes GitHub SSH aliases (`ssh.github.com`) to `github.com`.
#[must_use]
pub fn normalize_github_host(raw: &str) -> String {
    let normalized = normalize_host(raw);
    if normalized == "ssh.github.com" {
        "github.com".to_owned()
    } else {
        normalized
    }
}

/// Host allowlist and HTTPS scheme policy enforced before resolving tokens or
/// opening any HTTP connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedHosts {
    hosts: BTreeSet<String>,
    allow_loopback_http: bool,
}

impl AllowedHosts {
    /// Creates an allowlist from explicit hostnames. Plain `http://` is
    /// rejected unless [`Self::allow_insecure_loopback_http`] is enabled.
    #[must_use]
    pub fn new<I, S>(hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut set = BTreeSet::new();
        for host in hosts {
            let norm = normalize_github_host(host.as_ref());
            if !norm.is_empty() {
                set.insert(norm);
            }
        }
        Self {
            hosts: set,
            allow_loopback_http: false,
        }
    }

    /// Default GitHub allowlist (`github.com` and `api.github.com`).
    #[must_use]
    pub fn github_default() -> Self {
        Self::new(["github.com", "api.github.com"])
    }

    /// Adds an extra enterprise or custom host to the allowlist.
    #[must_use]
    pub fn with_extra(mut self, host: impl AsRef<str>) -> Self {
        let norm = normalize_github_host(host.as_ref());
        if !norm.is_empty() {
            self.hosts.insert(norm);
        }
        self
    }

    /// Adds multiple extra hosts to the allowlist.
    #[must_use]
    pub fn with_extras<I, S>(mut self, hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for host in hosts {
            self = self.with_extra(host);
        }
        self
    }

    /// Explicitly opts into plain `http://` for loopback hosts (`127.0.0.1`,
    /// `localhost`, `::1`) in local test harnesses. Non-loopback `http://`
    /// URLs remain rejected.
    #[must_use]
    pub const fn allow_insecure_loopback_http(mut self) -> Self {
        self.allow_loopback_http = true;
        self
    }

    /// Extends the allowlist from a configured URL: `https://` URLs allow
    /// their host, and loopback `http://` URLs (`127.0.0.1`, `localhost`,
    /// `::1`) allow their host and enable loopback HTTP. Non-loopback
    /// cleartext or unparsable URLs are ignored so [`Self::validate_url`]
    /// still rejects them.
    #[must_use]
    pub fn with_url(mut self, url: &str) -> Self {
        let Ok(parsed) = Url::parse(url.trim()) else {
            return self;
        };
        let Some(raw_host) = parsed.host_str() else {
            return self;
        };
        let host = normalize_github_host(raw_host);
        if host.is_empty() {
            return self;
        }
        match parsed.scheme() {
            "https" => self.with_extra(host),
            "http" if is_loopback_host(&host) => {
                self.allow_loopback_http = true;
                self.with_extra(host)
            }
            _ => self,
        }
    }

    /// Returns whether `host` (after normalization) is permitted.
    ///
    /// Whenever `github.com` is allowed, `api.github.com` is also permitted.
    #[must_use]
    pub fn is_allowed(&self, host: &str) -> bool {
        let norm = normalize_github_host(host);
        if self.hosts.contains(&norm) {
            return true;
        }
        norm == "api.github.com" && self.hosts.contains("github.com")
    }

    /// Validates a bare hostname against the allowlist and returns its
    /// normalized form.
    ///
    /// # Errors
    ///
    /// Returns [`HostError::HostNotAllowed`] when the host is unlisted.
    pub fn validate_host(&self, host: &str) -> Result<String, HostError> {
        let norm = normalize_github_host(host);
        if norm.is_empty() || !self.is_allowed(&norm) {
            return Err(HostError::HostNotAllowed { host: norm });
        }
        Ok(norm)
    }

    /// Validates that `url` uses `https` (or `http` on loopback when explicitly
    /// enabled) and targets an allowlisted host.
    ///
    /// # Errors
    ///
    /// Returns [`HostError::InvalidUrl`], [`HostError::InsecureScheme`], or
    /// [`HostError::HostNotAllowed`] without issuing any network traffic.
    pub fn validate_url(&self, url: &str) -> Result<Url, HostError> {
        let redacted = redact_url_userinfo(url.trim());
        let parsed = Url::parse(url.trim()).map_err(|err| HostError::InvalidUrl {
            url: redacted.clone(),
            reason: err.to_string(),
        })?;
        let Some(raw_host) = parsed.host_str() else {
            return Err(HostError::InvalidUrl {
                url: redacted,
                reason: "URL has no host".to_owned(),
            });
        };
        let host = normalize_github_host(raw_host);
        match parsed.scheme() {
            "https" => {}
            "http" if self.allow_loopback_http && is_loopback_host(&host) => {}
            _ => return Err(HostError::InsecureScheme { url: redacted }),
        }
        if !self.is_allowed(&host) {
            return Err(HostError::HostNotAllowed { host });
        }
        Ok(parsed)
    }
}

/// Returns `true` when `url` is a plain `http://` URL targeting a loopback
/// host (`127.0.0.1`, `localhost`, or `::1`).
#[must_use]
pub fn is_loopback_http_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    parsed.scheme() == "http"
        && parsed
            .host_str()
            .map(normalize_github_host)
            .is_some_and(|host| is_loopback_host(&host))
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn redact_url_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if let Some((authority, suffix)) = rest.split_at_checked(authority_end) {
        if let Some((_, host_port)) = authority.rsplit_once('@') {
            return format!("{scheme}://{host_port}{suffix}");
        }
        let has_non_port_colon_in_authority = !authority.starts_with('[')
            && authority
                .split_once(':')
                .is_some_and(|(user, pass_prefix)| {
                    !user.is_empty()
                        && (pass_prefix.is_empty()
                            || !pass_prefix.bytes().all(|b| b.is_ascii_digit()))
                });
        if has_non_port_colon_in_authority && let Some((_, after)) = rest.rsplit_once('@') {
            return format!("{scheme}://{after}");
        }
    }
    url.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_default_allows_github_and_api_and_normalizes_ssh() {
        let hosts = AllowedHosts::github_default();
        assert_eq!(
            hosts.validate_host("ssh.github.com"),
            Ok("github.com".to_owned())
        );
        let _ = hosts
            .validate_url("https://api.github.com")
            .expect("api.github.com must be allowed");
        assert!(matches!(
            hosts.validate_url("http://api.github.com"),
            Err(HostError::InsecureScheme { url: _ })
        ));
        assert!(matches!(
            hosts.validate_url("https://attacker.example.test/api/v3"),
            Err(HostError::HostNotAllowed { host: _ })
        ));
    }

    #[test]
    fn loopback_http_opt_in_only_allows_loopback() {
        let hosts = AllowedHosts::new(["127.0.0.1", "github.com"]).allow_insecure_loopback_http();
        let _ = hosts
            .validate_url("http://127.0.0.1:8080/api")
            .expect("loopback HTTP must be allowed when opted in");
        assert!(matches!(
            hosts.validate_url("http://github.com/api"),
            Err(HostError::InsecureScheme { url: _ })
        ));
    }
}
