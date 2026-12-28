//! Hostname normalization and URL credential redaction helpers.

/// Normalizes a hostname by trimming whitespace, stripping bracketed or plain
/// ports and trailing dots, and lowercasing ASCII characters.
#[must_use]
pub fn normalize_host(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_port = trimmed.strip_prefix('[').map_or_else(
        || match trimmed.split_once(':') {
            Some((host, rest)) if !rest.contains(':') => host,
            Some(_) | None => trimmed,
        },
        |rest| {
            rest.split_once(']')
                .map_or(trimmed, |(bracketed, _)| bracketed)
        },
    );
    without_port.trim_end_matches('.').to_ascii_lowercase()
}

/// Removes `userinfo@` credentials from `scheme://` URLs while preserving the
/// scheme, host, port, and path.
///
/// Strips any `@` inside the authority segment, and strips up to the last `@`
/// when the authority contains a non-port `user:` prefix (covering unencoded
/// `/`, `?`, or `#` inside `user:password@host`), while leaving `@` in
/// credential-free paths, queries, fragments, and `host:port/path@tag` URLs
/// untouched.
#[must_use]
pub fn redact_userinfo(url: &str) -> String {
    let redacted = url.split_once("://").and_then(|(scheme, rest)| {
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, suffix) = rest.split_at_checked(authority_end)?;
        match authority.rsplit_once('@') {
            Some((_, host_port)) => Some(format!("{scheme}://{host_port}{suffix}")),
            None if has_non_port_userinfo(authority) => rest
                .rsplit_once('@')
                .map(|(_, after)| format!("{scheme}://{after}")),
            None => None,
        }
    });
    redacted.unwrap_or_else(|| url.to_owned())
}

fn has_non_port_userinfo(authority: &str) -> bool {
    !authority.starts_with('[')
        && authority
            .split_once(':')
            .is_some_and(|(user, pass_prefix)| {
                !user.is_empty()
                    && (pass_prefix.is_empty()
                        || !pass_prefix.bytes().all(|byte| byte.is_ascii_digit()))
            })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{normalize_host, redact_userinfo};

    #[rstest]
    #[case::plain("GitHub.COM.", "github.com")]
    #[case::with_port("  Example.Test:443  ", "example.test")]
    #[case::ipv6_brackets("[::1]:8443", "::1")]
    #[case::bare_ipv6("::1", "::1")]
    fn normalizes_hosts(#[case] raw: &str, #[case] expected: &str) {
        assert_eq!(normalize_host(raw), expected);
    }

    #[rstest]
    #[case::plain("https://example.test/org/repo", "https://example.test/org/repo")]
    #[case::token(
        "https://x-token@example.test/org/repo",
        "https://example.test/org/repo"
    )]
    #[case::user_pass("https://u:p/w?q@example.test/r", "https://example.test/r")]
    #[case::path_at("https://example.test:443/pkg@1.0", "https://example.test:443/pkg@1.0")]
    fn redacts_url_userinfo(#[case] raw: &str, #[case] expected: &str) {
        assert_eq!(redact_userinfo(raw), expected);
    }
}
