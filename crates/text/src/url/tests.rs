use rstest::rstest;

use super::{normalize_host, redact_userinfo};

#[rstest]
#[case::plain("GitHub.COM.", "github.com")]
#[case::trailing_dot_and_case("SSH.GITHUB.COM.", "ssh.github.com")]
#[case::with_port("  Example.Test:443  ", "example.test")]
#[case::host_with_port("GitHub.com:443", "github.com")]
#[case::ipv6_brackets("[::1]:8443", "::1")]
#[case::bare_ipv6("::1", "::1")]
fn normalizes_hosts(#[case] raw: &str, #[case] expected: &str) {
    assert_eq!(normalize_host(raw), expected);
}

#[rstest]
#[case::plain_https(
    "https://git.example.test/acme/app.git",
    "https://git.example.test/acme/app.git"
)]
#[case::basic_userinfo(
    "https://user:secret@git.example.test/acme/app.git",
    "https://git.example.test/acme/app.git"
)]
#[case::slash_query_fragment_in_password(
    "https://user:p/ss?x#y@git.example.test/acme/app.git",
    "https://git.example.test/acme/app.git"
)]
#[case::token_only_authority(
    "https://ghp_secret_tok@git.example.test/acme/app.git",
    "https://git.example.test/acme/app.git"
)]
#[case::at_in_query_preserved(
    "https://git.example.test/acme/app/issues?q=author@me",
    "https://git.example.test/acme/app/issues?q=author@me"
)]
#[case::at_in_path_preserved(
    "https://git.example.test/pkg@1.0",
    "https://git.example.test/pkg@1.0"
)]
#[case::port_and_at_in_path_preserved(
    "https://git.example.test:8443/pkg@1.0",
    "https://git.example.test:8443/pkg@1.0"
)]
#[case::colon_and_at_in_query_preserved(
    "https://git.example.test/x?q=a:b@c",
    "https://git.example.test/x?q=a:b@c"
)]
#[case::ipv6_port_and_at_in_path_preserved(
    "http://[::1]:8080/pkg@1.0",
    "http://[::1]:8080/pkg@1.0"
)]
#[case::scp_untouched("git@github.com:acme/app.git", "git@github.com:acme/app.git")]
fn redacts_url_userinfo(#[case] raw: &str, #[case] expected: &str) {
    assert_eq!(redact_userinfo(raw), expected);
}
