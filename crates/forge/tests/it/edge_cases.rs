//! Parameterized `rstest` + `insta` integration tests covering `TokenResolver`
//! error paths, `SensitiveHeader`, `AllowedHosts` IPv6 and credential
//! redaction, `RetryPolicy`, `GitHubClient` URL derivation and error mapping,
//! and GraphQL decode redaction.

use std::time::Duration;

use ctl_forge::auth::SensitiveHeader;
use ctl_forge::github::{GitHubClient, GitHubConfig, GitHubError, git_http_credentials};
use ctl_forge::hosts::{normalize_github_host, normalize_host};
use ctl_forge::http::insert_header;
use ctl_forge::{AllowedHosts, AuthError, HostError, HttpError, RetryPolicy, Token, TokenResolver};
use insta::assert_snapshot;
use reqwest::StatusCode;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use rstest::rstest;

#[test]
fn token_and_sensitive_header_redaction_snapshots() {
    let empty_tok = Token::new("");
    assert_eq!(empty_tok.redact("untouched"), "untouched");

    let tok = Token::new("ghp_tok_abc");
    assert_eq!(
        git_http_credentials(&tok),
        ("x-access-token", "ghp_tok_abc")
    );

    let raw_hdr = SensitiveHeader::from_raw("Bearer ghp_tok_abc").expect("raw header");
    assert!(raw_hdr.is_sensitive());
    let bad = Token::new("bad\r\nvalue");
    assert!(matches!(
        SensitiveHeader::bearer(&bad),
        Err(AuthError::InvalidHeader)
    ));

    let resolver = TokenResolver::builder()
        .explicit("ghp_secret_dbg")
        .command("echo ghp_cmd_dbg")
        .build();
    assert_snapshot!(
        format!("{resolver:?}"),
        @r#"TokenResolver { explicit: Some("<redacted>"), env_vars: [], command: Some("<configured>"), token_url_host: None, token_url_scopes: [], token_url_description: None }"#
    );
}

#[rstest]
#[case::unterminated_quote("'unterminated", "invalid token command syntax:")]
#[case::comment_only(
    "# comment only",
    "invalid token command syntax: token command is empty"
)]
#[case::nonexistent_binary(
    "definitely_nonexistent_binary_ctl_forge_test_xyz",
    "execute token command `definitely_nonexistent_binary_ctl_forge_test_xyz`:"
)]
#[case::nonzero_exit_omits_stderr(
    "sh -c 'echo secret_boom >&2; exit 2'",
    "token command `sh` failed with status 2"
)]
#[case::empty_stdout("sh -c 'true'", "token command `sh` returned empty output")]
fn token_command_failures_report_safe_messages(#[case] cmd: &str, #[case] expected_prefix: &str) {
    let resolver = TokenResolver::builder().command(cmd).build();
    let err = resolver
        .resolve_with_env(|_| None)
        .expect_err("command must fail");
    let rendered = err.to_string();
    assert!(
        rendered.starts_with(expected_prefix),
        "unexpected error: {rendered}"
    );
    assert!(
        !format!("{rendered} {err:?}").contains("secret_boom"),
        "raw stderr must not appear in Display or Debug: {rendered} / {err:?}"
    );
}

#[rstest]
#[case::no_host(None, vec![], None, None)]
#[case::blank_host(Some("   "), vec![], None, None)]
#[case::host_only(
    Some("github.com"),
    vec![],
    None,
    Some("https://github.com/settings/tokens/new")
)]
#[case::encoded_scopes_and_description(
    Some("github.com"),
    vec!["repo"],
    Some("ctl forge/v1+test"),
    Some("https://github.com/settings/tokens/new?scopes=repo&description=ctl%20forge%2Fv1%2Btest")
)]
fn github_creation_url_formatting(
    #[case] host: Option<&str>,
    #[case] scopes: Vec<&str>,
    #[case] desc: Option<&str>,
    #[case] expected: Option<&str>,
) {
    let resolver = TokenResolver::builder()
        .maybe_token_url_host(host)
        .token_url_scopes(scopes.into_iter().map(ToOwned::to_owned).collect())
        .maybe_token_url_description(desc)
        .build();
    assert_eq!(resolver.github_creation_url().as_deref(), expected);
}

#[test]
fn token_resolver_env_only_and_blank_command_fallback() {
    let env_only = TokenResolver::env_only(["CUSTOM_FORGE_TOKEN"]);
    assert_eq!(
        env_only
            .resolve_with_env(|k| (k == "CUSTOM_FORGE_TOKEN").then(|| "tok_env".to_owned()))
            .expect("env_only")
            .expose(),
        "tok_env"
    );
    let blank_cmd = TokenResolver::builder().command("   ").build();
    let err = blank_cmd
        .resolve_with_env(|_| None)
        .expect_err("blank command counts as missing");
    assert_snapshot!(
        err.to_string(),
        @"missing forge authentication token; set an authentication token"
    );
}

#[rstest]
#[case::bracketed_ipv6("[::1]:8443", "::1")]
#[case::bare_ipv6("::1", "::1")]
#[case::ssh_github_alias("SSH.GITHUB.COM", "github.com")]
fn normalize_github_host_cases(#[case] raw: &str, #[case] expected: &str) {
    assert_eq!(normalize_github_host(raw), expected);
    if raw != "SSH.GITHUB.COM" {
        assert_eq!(normalize_host(raw), expected);
    }
}

#[test]
fn allowed_hosts_ipv6_redaction_and_invalid_urls() {
    let hosts = AllowedHosts::github_default()
        .with_extras(["git.corp.example", "localhost", "::1"])
        .allow_insecure_loopback_http();
    let _ = hosts
        .validate_host("git.corp.example")
        .expect("extra host allowed");
    let _ = hosts
        .validate_url("http://[::1]:8080/api")
        .expect("bare ::1 allowlist matches bracketed URL");

    let cred_err = hosts
        .validate_url("http://user:p/ss@api.github.com/repos")
        .expect_err("unencoded slash in password fails and still redacts credentials");
    assert_snapshot!(
        cred_err.to_string(),
        @"invalid forge URL `http://api.github.com/repos`: invalid port number"
    );

    let scheme_err = hosts
        .validate_url("http://user:pass@api.github.com/repos")
        .expect_err("cleartext HTTP fails and redacts credentials");
    assert_snapshot!(
        scheme_err.to_string(),
        @"refusing insecure or unsupported forge URL `http://api.github.com/repos` (HTTPS required)"
    );

    let path_at_err = hosts
        .validate_url("http://api.github.com:8080/repos/o/r/contents/a@b")
        .expect_err("cleartext HTTP preserves port and @ in path");
    assert_snapshot!(
        path_at_err.to_string(),
        @"refusing insecure or unsupported forge URL `http://api.github.com:8080/repos/o/r/contents/a@b` (HTTPS required)"
    );

    assert!(matches!(
        hosts.validate_host("   "),
        Err(HostError::HostNotAllowed { host: _ })
    ));
    assert!(matches!(
        hosts.validate_url("not-a-url"),
        Err(HostError::InvalidUrl { url: _, reason: _ })
    ));
    assert!(matches!(
        hosts.validate_url("mailto:nobody@example.com"),
        Err(HostError::InvalidUrl { url: _, reason: _ })
    ));

    let mut headers = HeaderMap::new();
    assert!(matches!(
        insert_header(
            &mut headers,
            HeaderName::from_static("x-test"),
            "bad\r\nval"
        ),
        Err(HttpError::InvalidHeader { name: _ })
    ));
}

#[rstest]
#[case::too_many_requests(StatusCode::TOO_MANY_REQUESTS, true)]
#[case::bad_gateway(StatusCode::BAD_GATEWAY, true)]
#[case::service_unavailable(StatusCode::SERVICE_UNAVAILABLE, true)]
#[case::gateway_timeout(StatusCode::GATEWAY_TIMEOUT, true)]
#[case::unauthorized(StatusCode::UNAUTHORIZED, false)]
#[case::ok(StatusCode::OK, false)]
fn retry_policy_classifies_status_codes(#[case] status: StatusCode, #[case] expected: bool) {
    assert_eq!(RetryPolicy::is_retryable_status(status), expected);
}

#[test]
fn retry_policy_backoff_caps_and_exhaustion() {
    let policy = RetryPolicy::default();
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("invalid"));
    assert_eq!(
        policy.delay_for(0, &headers),
        Some(Duration::from_millis(250))
    );
    assert_eq!(policy.delay_for(3, &headers), None);
}

#[rstest]
#[case::public_default(
    "github.com",
    None,
    None,
    "https://api.github.com",
    "https://api.github.com/graphql"
)]
#[case::ghes_default(
    "ghes.corp.example",
    None,
    None,
    "https://ghes.corp.example/api/v3",
    "https://ghes.corp.example/api/graphql"
)]
#[case::ghes_env_api_v3_strips_v3_for_graphql(
    "ghes.corp.example",
    Some("https://ghes.corp.example/api/v3"),
    None,
    "https://ghes.corp.example/api/v3",
    "https://ghes.corp.example/api/graphql"
)]
#[case::ghes_env_graphql_override(
    "ghes.corp.example",
    Some("https://ghes.corp.example/api/v3"),
    Some("https://ghes.corp.example/custom/graphql"),
    "https://ghes.corp.example/api/v3",
    "https://ghes.corp.example/custom/graphql"
)]
fn github_client_derives_rest_and_graphql_urls(
    #[case] host: &str,
    #[case] env_api: Option<&str>,
    #[case] env_graphql: Option<&str>,
    #[case] expected_api: &str,
    #[case] expected_graphql: &str,
) {
    let cfg = GitHubConfig::builder()
        .host(host)
        .allowed_hosts(AllowedHosts::github_default().with_extra("ghes.corp.example"))
        .token_resolver(TokenResolver::fixed("ghp_url_test"))
        .build();
    let client = GitHubClient::new_with_env_urls(&cfg, env_api, env_graphql).expect("client");
    assert_eq!(client.api_base_url(), expected_api);
    assert_eq!(client.graphql_url(), expected_graphql);
}

#[test]
fn github_config_default_and_blocking_debug() {
    let default_cfg = GitHubConfig::default();
    assert_eq!(default_cfg.host, "github.com");

    let cfg = GitHubConfig::builder()
        .token_resolver(TokenResolver::fixed("ghp_default_new"))
        .build();
    let client = GitHubClient::new(&cfg).expect("GitHubClient::new");
    assert_eq!(client.token().expose(), "ghp_default_new");

    #[cfg(feature = "blocking")]
    {
        use ctl_forge::BlockingRunner;

        let runner = BlockingRunner::new().expect("runner");
        assert!(format!("{runner:?}").starts_with("BlockingRunner {"));
    }
}

#[cfg(all(
    feature = "github-git",
    feature = "github-repos",
    feature = "github-pulls"
))]
mod rest_error_paths {
    use ctl_forge::github::{CreatePullRequest, PullRequestDraft, UpdatePullRequest};
    use insta::assert_snapshot;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[expect(
        clippy::expect_used,
        reason = "integration test helper unwraps loopback mock client setup"
    )]
    fn mock_client(uri: &str, token: &str) -> GitHubClient {
        let cfg = GitHubConfig::builder()
            .api_base_url(uri)
            .allowed_hosts(
                AllowedHosts::github_default()
                    .with_extra("127.0.0.1")
                    .allow_insecure_loopback_http(),
            )
            .token_resolver(TokenResolver::fixed(token))
            .build();
        GitHubClient::new_with_env_api_url(&cfg, None).expect("mock client")
    }

    #[tokio::test]
    async fn rest_git_and_repo_errors_redact_secrets() {
        let server = MockServer::start().await;
        let secret = "ghp_error_redaction_secret";

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/git/commits/emptyrepo"))
            .respond_with(ResponseTemplate::new(409).set_body_json(json!({
                "message": "Git Repository is empty."
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/git/commits/boom"))
            .respond_with(
                ResponseTemplate::new(500).set_body_string(format!("internal err {secret}")),
            )
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/repos/acme/app/git/refs"))
            .respond_with(ResponseTemplate::new(422).set_body_json(json!({
                "message": format!("Reference already exists ({secret})")
            })))
            .mount(&server)
            .await;

        Mock::given(method("PATCH"))
            .and(path("/repos/acme/app"))
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({
                "message": "Forbidden"
            })))
            .mount(&server)
            .await;

        let client = mock_client(&server.uri(), secret);
        let _ = client.rest();

        assert!(
            !client
                .commit_exists("acme", "app", "emptyrepo")
                .await
                .expect("409 empty repo returns Ok(false)")
        );

        let err_500 = client
            .commit_exists("acme", "app", "boom")
            .await
            .expect_err("500 fails");
        assert_snapshot!(
            err_500.to_string(),
            @"GitHub API `git_get_commit` failed with HTTP 500: internal err <redacted>"
        );

        let err_422 = client
            .create_ref("acme", "app", "refs/heads/main", "abc")
            .await
            .expect_err("422 fails");
        assert!(matches!(
            err_422,
            GitHubError::HttpStatus {
                operation: _,
                status: 422,
                rate_limit_remaining: None,
                retry_after: None,
                body: _,
            }
        ));
        assert!(!err_422.is_rate_limited());
        assert!(!err_422.to_string().contains(secret));

        let err_403 = client
            .set_default_branch("acme", "app", "downstream")
            .await
            .expect_err("403 fails");
        assert!(matches!(
            err_403,
            GitHubError::HttpStatus {
                operation: _,
                status: 403,
                rate_limit_remaining: None,
                retry_after: None,
                body: _,
            }
        ));
        assert!(!err_403.is_rate_limited());
    }

    #[tokio::test]
    async fn rest_get_default_branch_and_rate_limit_detection() {
        let server = MockServer::start().await;
        let client = mock_client(&server.uri(), "ghp_default_branch_secret");

        Mock::given(method("GET"))
            .and(path("/repos/acme/app"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "default_branch": "downstream" })),
            )
            .mount(&server)
            .await;
        assert_eq!(
            client
                .get_default_branch("acme", "app")
                .await
                .expect("get_default_branch")
                .as_deref(),
            Some("downstream")
        );

        Mock::given(method("GET"))
            .and(path("/repos/acme/rate-limited"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("x-ratelimit-remaining", "0")
                    .set_body_json(json!({ "message": "API rate limit exceeded" })),
            )
            .mount(&server)
            .await;
        let rl_err = client
            .get_default_branch("acme", "rate-limited")
            .await
            .expect_err("rate limited");
        assert!(rl_err.is_rate_limited());

        Mock::given(method("GET"))
            .and(path("/repos/acme/secondary-retry-after"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("x-ratelimit-remaining", "4999")
                    .insert_header("retry-after", "60")
                    .set_body_json(json!({ "message": "Forbidden" })),
            )
            .mount(&server)
            .await;
        let retry_after_err = client
            .get_default_branch("acme", "secondary-retry-after")
            .await
            .expect_err("secondary retry-after");
        assert!(retry_after_err.is_rate_limited());

        Mock::given(method("GET"))
            .and(path("/repos/acme/secondary-body"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("x-ratelimit-remaining", "4999")
                    .set_body_json(
                        json!({ "message": "You have exceeded a secondary rate limit." }),
                    ),
            )
            .mount(&server)
            .await;
        let secondary_body_err = client
            .get_default_branch("acme", "secondary-body")
            .await
            .expect_err("secondary body");
        assert!(secondary_body_err.is_rate_limited());

        Mock::given(method("GET"))
            .and(path("/repos/acme/too-many"))
            .respond_with(ResponseTemplate::new(429).set_body_string("slow down"))
            .mount(&server)
            .await;
        let err_429 = client
            .get_default_branch("acme", "too-many")
            .await
            .expect_err("429");
        assert!(err_429.is_rate_limited());
    }

    #[tokio::test]
    async fn rest_pr_errors_and_empty_search() {
        let server = MockServer::start().await;
        let secret = "ghp_pr_error_secret";

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/pulls"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/pulls/99"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "number": 99
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/repos/acme/app/pulls"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "html_url": "https://github.com/acme/app/pull/1"
            })))
            .mount(&server)
            .await;

        let client = mock_client(&server.uri(), secret);

        assert_eq!(
            client
                .find_open_pr("acme", "app", "nonexistent", None)
                .await
                .expect("empty list"),
            None
        );

        let err_head = client
            .get_pr_head("acme", "app", 99)
            .await
            .expect_err("missing head must fail");
        assert!(matches!(
            err_head,
            GitHubError::Decode {
                operation: _,
                message: _,
            }
        ));

        let err_create = client
            .create_pr(
                &CreatePullRequest::builder()
                    .owner("acme")
                    .repo("app")
                    .title("Draft")
                    .head("feat/d")
                    .base("main")
                    .draft(PullRequestDraft::Draft)
                    .build(),
            )
            .await
            .expect_err("missing number must fail");
        assert!(matches!(
            err_create,
            GitHubError::Decode {
                operation: _,
                message: _,
            }
        ));

        let err_overflow = client
            .update_pr(
                &UpdatePullRequest::builder()
                    .owner("acme")
                    .repo("app")
                    .number(u64::MAX)
                    .build(),
            )
            .await
            .expect_err("u64::MAX overflows i64");
        assert!(matches!(
            err_overflow,
            GitHubError::Decode {
                operation: _,
                message: _,
            }
        ));
    }
}
