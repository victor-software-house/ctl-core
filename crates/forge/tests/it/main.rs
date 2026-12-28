//! Integration tests for `ctl-forge` host allowlist, token resolution,
//! generated GitHub REST helpers, blocking bridge, and `cynic` GraphQL client.

mod edge_cases;
mod graphql_ops;

use ctl_forge::{
    AllowedHosts, AuthError, HostError, Token, TokenResolver,
    github::{GitHubClient, GitHubConfig, GitHubError},
    run_token_command,
};

#[test]
fn token_resolver_precedence_url_and_redaction() {
    let resolver = TokenResolver::builder()
        .env_vars(vec!["GITHUB_TOKEN".to_owned(), "GH_TOKEN".to_owned()])
        .command("printf %s tok-cmd")
        .build();

    let tok = resolver
        .resolve_with_env(|key| match key {
            "GITHUB_TOKEN" => Some(String::new()),
            "GH_TOKEN" => Some("tok-2".to_owned()),
            _ => None,
        })
        .expect("env fallback");
    assert_eq!(tok.expose(), "tok-2");

    let tok_cmd = resolver
        .resolve_with_env(|_| None)
        .expect("command fallback");
    assert_eq!(tok_cmd.expose(), "tok-cmd");

    let missing_resolver =
        TokenResolver::github_defaults("github.com", ["repo", "workflow"], "forkctl");
    let err = missing_resolver
        .resolve_with_env(|_| None)
        .expect_err("missing token");
    assert!(matches!(
        err,
        AuthError::MissingToken {
            message: _,
            creation_url: Some(ref url),
        } if url == "https://github.com/settings/tokens/new?scopes=repo,workflow&description=forkctl"
    ));

    let secret = Token::new("ghp_super_secret_123");
    assert_eq!(format!("{secret:?}"), "Token(<redacted>)");
    assert_eq!(
        secret.redact("failed with ghp_super_secret_123 in body"),
        "failed with <redacted> in body"
    );
}

#[test]
fn token_resolver_separates_env_lookup_from_command_runner() {
    let resolver = TokenResolver::builder()
        .env_vars(vec!["GITHUB_TOKEN".to_owned()])
        .command("  printf %s tok-from-cmd  ")
        .build();

    assert_eq!(resolver.command(), Some("printf %s tok-from-cmd"));
    assert_eq!(
        resolver
            .resolve_env_with(|key| (key == "GITHUB_TOKEN").then(|| "tok-env".to_owned()))
            .as_ref()
            .map(Token::expose),
        Some("tok-env")
    );
    assert_eq!(resolver.resolve_env_with(|_| None), None);

    // When env is present, custom command runner is never called.
    let from_env = resolver
        .resolve_with_command(
            |key| (key == "GITHUB_TOKEN").then(|| "tok-env".to_owned()),
            |_| panic!("command runner must not run when env supplies a token"),
        )
        .expect("env wins over command");
    assert_eq!(from_env.expose(), "tok-env");

    // When env is absent, custom runner receives the trimmed command string.
    let mut seen = String::new();
    let from_runner = resolver
        .resolve_with_command(
            |_| None,
            |cmd| {
                seen = cmd.to_owned();
                run_token_command(cmd)
            },
        )
        .expect("command fallback");
    assert_eq!(seen, "printf %s tok-from-cmd");
    assert_eq!(from_runner.expose(), "tok-from-cmd");
}

#[test]
fn rejects_cleartext_and_unlisted_hosts_before_token_resolution() {
    // Deliberately configure a failing command so we prove token resolution
    // NEVER ran.
    let failing_resolver = TokenResolver::builder().command("false").build();

    // 1. Cleartext HTTP GITHUB_API_URL without loopback opt-in
    let cfg = GitHubConfig::builder()
        .token_resolver(failing_resolver.clone())
        .build();
    let err = GitHubClient::new_with_env_api_url(&cfg, Some("http://api.github.com"))
        .expect_err("cleartext GITHUB_API_URL must fail");
    assert!(matches!(
        err,
        GitHubError::Host(HostError::InsecureScheme { url: _ })
    ));

    // 2. Unlisted target host
    let cfg_unlisted = GitHubConfig::builder()
        .host("attacker.example.test")
        .token_resolver(failing_resolver.clone())
        .build();
    let err_unlisted = GitHubClient::new_with_env_api_url(&cfg_unlisted, None)
        .expect_err("unlisted host must fail");
    assert!(matches!(
        err_unlisted,
        GitHubError::Host(HostError::HostNotAllowed { host: _ })
    ));

    // 3. Unlisted GITHUB_API_URL host while target host is github.com
    let cfg_api = GitHubConfig::builder()
        .token_resolver(failing_resolver)
        .build();
    let err_api =
        GitHubClient::new_with_env_api_url(&cfg_api, Some("https://attacker.example.test/api/v3"))
            .expect_err("unlisted GITHUB_API_URL must fail");
    assert!(matches!(
        err_api,
        GitHubError::Host(HostError::HostNotAllowed { host: _ })
    ));
}

#[test]
fn derives_enterprise_api_v3_and_graphql_urls() {
    let cfg = GitHubConfig::builder()
        .host("git.corp.example")
        .allowed_hosts(AllowedHosts::github_default().with_extra("git.corp.example"))
        .token_resolver(TokenResolver::fixed("ghp_enterprise_tok"))
        .build();
    let client = GitHubClient::new_with_env_api_url(&cfg, None).expect("enterprise client");
    assert_eq!(client.host(), "git.corp.example");
    assert_eq!(client.api_base_url(), "https://git.corp.example/api/v3");
    assert_eq!(client.graphql_url(), "https://git.corp.example/api/graphql");
    assert!(!format!("{client:?}").contains("ghp_enterprise_tok"));
}

#[test]
fn allowed_hosts_with_url_and_loopback_graphql_isolation() {
    let hosts = AllowedHosts::github_default()
        .with_url("https://git.corp.example/api/v3")
        .with_url("http://127.0.0.1:4567")
        .with_url("http://attacker.example.test");
    hosts
        .validate_url("https://git.corp.example/api/v3")
        .expect("enterprise HTTPS allowed");
    hosts
        .validate_url("http://127.0.0.1:4567/graphql")
        .expect("loopback HTTP allowed");
    let err = hosts
        .validate_url("http://attacker.example.test")
        .expect_err("non-loopback HTTP rejected");
    assert!(matches!(err, HostError::InsecureScheme { url: _ }), "{err}");

    // Explicit loopback api_base_url must derive loopback graphql_url even when
    // GITHUB_GRAPHQL_URL is set to https://api.github.com/graphql in Actions.
    let cfg = GitHubConfig::builder()
        .api_base_url("http://127.0.0.1:4567")
        .allowed_hosts(AllowedHosts::github_default().with_url("http://127.0.0.1:4567"))
        .token_resolver(TokenResolver::fixed("ghp_test"))
        .build();
    let client =
        GitHubClient::new_with_env_urls(&cfg, None, Some("https://api.github.com/graphql"))
            .expect("loopback client");
    assert_eq!(client.graphql_url(), "http://127.0.0.1:4567/graphql");
}

#[test]
fn github_error_status_predicates_classify_responses() {
    let make = |status| GitHubError::HttpStatus {
        operation: "op",
        status,
        rate_limit_remaining: None,
        retry_after: None,
        body: String::new(),
    };
    assert!(make(404).is_not_found());
    assert!(!make(404).is_transient());
    assert!(make(403).is_forbidden());
    assert!(make(422).is_validation_failed());
    assert!(make(502).is_transient());
    assert!(make(429).is_transient());
    assert_eq!(make(404).status(), Some(404));
}

#[cfg(all(
    feature = "github-git",
    feature = "github-repos",
    feature = "github-pulls"
))]
mod rest_endpoints {
    use ctl_forge::github::{CreatePullRequest, DEFAULT_API_VERSION, UpdatePullRequest};
    use rstest::rstest;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path, query_param},
    };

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
        GitHubClient::new_with_env_api_url(&cfg, None).expect("mock GitHub client")
    }

    #[tokio::test]
    async fn commit_exists_create_ref_and_set_default_branch() {
        let server = MockServer::start().await;
        let token = "ghp_rest_test_secret";

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/git/commits/aaa111"))
            .and(header("authorization", format!("Bearer {token}")))
            .and(header("x-github-api-version", DEFAULT_API_VERSION))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "sha": "aaa111",
                "node_id": "C_1",
                "url": "https://api.github.com/repos/acme/app/git/commits/aaa111",
                "html_url": "https://github.com/acme/app/commit/aaa111",
                "message": "init"
            })))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/git/commits/missing"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "message": "Not Found"
            })))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/repos/acme/app/git/refs"))
            .and(header("authorization", format!("Bearer {token}")))
            .and(header("x-github-api-version", DEFAULT_API_VERSION))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "ref": "refs/heads/downstream",
                "node_id": "REF_1",
                "url": "https://api.github.com/repos/acme/app/git/refs/heads/downstream",
                "object": { "type": "commit", "sha": "aaa111", "url": "https://api.github.com/..." }
            })))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("PATCH"))
            .and(path("/repos/acme/app"))
            .and(header("authorization", format!("Bearer {token}")))
            .and(header("x-github-api-version", DEFAULT_API_VERSION))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": 1,
                "name": "app",
                "full_name": "acme/app",
                "default_branch": "downstream"
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = mock_client(&server.uri(), token);
        assert!(
            client
                .commit_exists("acme", "app", "aaa111")
                .await
                .expect("exists")
        );
        assert!(
            !client
                .commit_exists("acme", "app", "missing")
                .await
                .expect("missing")
        );
        let created = client
            .create_ref("acme", "app", "refs/heads/downstream", "aaa111")
            .await
            .expect("create_ref");
        assert_eq!(created, "refs/heads/downstream");
        client
            .set_default_branch("acme", "app", "downstream")
            .await
            .expect("set_default_branch");
    }

    #[tokio::test]
    async fn find_open_pr_filters_to_same_repository() {
        let server = MockServer::start().await;
        let token = "ghp_pr_test_secret";

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/pulls"))
            .and(query_param("state", "open"))
            .and(query_param("head", "acme:forkctl/proposal/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "number": 10,
                    "html_url": "https://github.com/acme/app/pull/10",
                    "head": {
                        "ref": "forkctl/proposal/main",
                        "sha": "forksha",
                        "repo": { "full_name": "external-user/app" }
                    },
                    "base": { "ref": "main", "sha": "basesha" }
                },
                {
                    "number": 42,
                    "html_url": "https://github.com/acme/app/pull/42",
                    "head": {
                        "ref": "forkctl/proposal/main",
                        "sha": "ownsha",
                        "repo": { "full_name": "acme/app" }
                    },
                    "base": { "ref": "main", "sha": "basesha" }
                }
            ])))
            .expect(1)
            .mount(&server)
            .await;

        let client = mock_client(&server.uri(), token);
        let found = client
            .find_open_pr("acme", "app", "forkctl/proposal/main", Some("main"))
            .await
            .expect("find_open_pr")
            .expect("same-repo PR must match");
        assert_eq!(found.number, 42);
        assert_eq!(found.head_sha, "ownsha");
    }

    #[tokio::test]
    async fn create_update_and_get_pr_head_roundtrip() {
        let server = MockServer::start().await;
        let token = "ghp_pr_test_secret";

        Mock::given(method("POST"))
            .and(path("/repos/acme/app/pulls"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "number": 43,
                "html_url": "https://github.com/acme/app/pull/43",
                "head": { "ref": "feat/x", "sha": "sha43", "repo": { "full_name": "acme/app" } },
                "base": { "ref": "main", "sha": "basesha" }
            })))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("PATCH"))
            .and(path("/repos/acme/app/pulls/43"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "number": 43,
                "html_url": "https://github.com/acme/app/pull/43",
                "head": { "ref": "feat/x", "sha": "sha43b", "repo": { "full_name": "acme/app" } },
                "base": { "ref": "main", "sha": "basesha" }
            })))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/pulls/43"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "number": 43,
                "html_url": "https://github.com/acme/app/pull/43",
                "head": { "ref": "feat/x", "sha": "sha43b", "repo": { "full_name": "acme/app" } },
                "base": { "ref": "main", "sha": "basesha" }
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = mock_client(&server.uri(), token);
        let created = client
            .create_pr(
                &CreatePullRequest::builder()
                    .owner("acme")
                    .repo("app")
                    .title("Proposal")
                    .head("feat/x")
                    .base("main")
                    .build(),
            )
            .await
            .expect("create_pr");
        assert_eq!(created.number, 43);

        let updated = client
            .update_pr(
                &UpdatePullRequest::builder()
                    .owner("acme")
                    .repo("app")
                    .number(43)
                    .title("Updated proposal")
                    .build(),
            )
            .await
            .expect("update_pr");
        assert_eq!(updated.head_sha, "sha43b");

        let head = client
            .get_pr_head("acme", "app", 43)
            .await
            .expect("get_pr_head");
        assert_eq!(head.head_ref, "feat/x");
        assert_eq!(head.head_repo_full_name.as_deref(), Some("acme/app"));
    }

    #[cfg(feature = "blocking")]
    #[test]
    fn blocking_runner_executes_async_client() {
        use ctl_forge::BlockingRunner;

        let runner = BlockingRunner::new().expect("runner");
        let ok = runner.block_on(async { 2 + 2 });
        assert_eq!(ok, 4);
    }

    #[tokio::test]
    async fn git_ref_helpers_preserve_slashes_in_multi_segment_paths() {
        use ctl_forge::github::RefUpdateMode;

        let server = MockServer::start().await;
        let sha = "1111111111111111111111111111111111111111";

        Mock::given(method("GET"))
            .and(path("/repos/acme/app/git/ref/tags/v1.0.0"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ref": "refs/tags/v1.0.0",
                "node_id": "R",
                "url": "https://api.github.com/repos/acme/app/git/refs/tags/v1.0.0",
                "object": {
                    "type": "commit",
                    "sha": sha,
                    "url": "https://api.github.com/repos/acme/app/git/commits/1111"
                }
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/repos/acme/app/git/refs/heads/verctl/release/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ref": "refs/heads/verctl/release/main"
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/repos/acme/app/git/refs/heads/verctl/release/main"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let cfg = GitHubConfig::builder()
            .api_base_url(server.uri())
            .allowed_hosts(AllowedHosts::github_default().with_url(&server.uri()))
            .token_resolver(TokenResolver::fixed("ghp_test"))
            .build();
        let client = GitHubClient::new(&cfg).expect("client");

        let got = client
            .get_ref("acme", "app", "tags/v1.0.0")
            .await
            .expect("get_ref");
        assert_eq!(got.ref_.as_deref(), Some("refs/tags/v1.0.0"));
        assert_eq!(got.object.and_then(|o| o.sha).as_deref(), Some(sha));

        client
            .update_ref(
                "acme",
                "app",
                "heads/verctl/release/main",
                sha,
                RefUpdateMode::Force,
            )
            .await
            .expect("update_ref");
        client
            .delete_ref("acme", "app", "heads/verctl/release/main")
            .await
            .expect("delete_ref");
    }

    #[rstest]
    #[case::owner_dot_dot("..", "app", "heads/main")]
    #[case::owner_slash("a/b", "app", "heads/main")]
    #[case::repo_dot("acme", ".", "heads/main")]
    #[case::ref_traversal("acme", "app", "heads/../../../../hooks/1")]
    #[case::ref_leading_slash("acme", "app", "/heads/main")]
    #[case::ref_empty_segment("acme", "app", "heads//main")]
    #[case::ref_empty("acme", "app", "")]
    #[case::ref_backslash("acme", "app", "heads\\main")]
    #[tokio::test]
    async fn git_ref_helpers_reject_traversal_and_malformed_segments(
        #[case] owner: &str,
        #[case] repo: &str,
        #[case] ref_path: &str,
    ) {
        use ctl_forge::github::RefUpdateMode;

        let server = MockServer::start().await;
        let cfg = GitHubConfig::builder()
            .api_base_url(server.uri())
            .allowed_hosts(AllowedHosts::github_default().with_url(&server.uri()))
            .token_resolver(TokenResolver::fixed("ghp_test"))
            .build();
        let client = GitHubClient::new(&cfg).expect("client");

        let get_err = client
            .get_ref(owner, repo, ref_path)
            .await
            .expect_err("get_ref must reject unsafe path segment");
        assert!(get_err.is_decode(), "{get_err:?}");
        assert_eq!(get_err.response_body(), None);

        let update_err = client
            .update_ref(
                owner,
                repo,
                ref_path,
                "1111111111111111111111111111111111111111",
                RefUpdateMode::Force,
            )
            .await
            .expect_err("update_ref must reject unsafe path segment");
        assert!(update_err.is_decode(), "{update_err:?}");

        let delete_err = client
            .delete_ref(owner, repo, ref_path)
            .await
            .expect_err("delete_ref must reject unsafe path segment");
        assert!(delete_err.is_decode(), "{delete_err:?}");

        assert!(
            server
                .received_requests()
                .await
                .expect("requests")
                .is_empty(),
            "rejected traversal must never issue an HTTP request"
        );
    }

    #[tokio::test]
    async fn git_ref_helpers_encode_percent_encoded_dot_segments_literally() {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/repos/acme/app/git/refs/heads/%252e%252e/hooks"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let cfg = GitHubConfig::builder()
            .api_base_url(server.uri())
            .allowed_hosts(AllowedHosts::github_default().with_url(&server.uri()))
            .token_resolver(TokenResolver::fixed("ghp_test"))
            .build();
        let client = GitHubClient::new(&cfg).expect("client");

        client
            .delete_ref("acme", "app", "heads/%2e%2e/hooks")
            .await
            .expect("percent signs are encoded to %25");
    }

    #[rstest]
    #[case::not_found(404, (false, true, false, false, false))]
    #[case::forbidden(403, (false, false, true, false, false))]
    #[case::validation(422, (false, false, false, true, false))]
    #[case::server_error(502, (false, false, false, false, true))]
    #[case::rate_limit(429, (true, false, false, false, true))]
    fn github_error_status_predicates_and_headers(
        #[case] status: u16,
        #[case] expected: (bool, bool, bool, bool, bool),
    ) {
        let (rate_limited, not_found, forbidden, validation_failed, transient) = expected;
        let err = GitHubError::HttpStatus {
            operation: "op",
            status,
            rate_limit_remaining: None,
            retry_after: None,
            body: "detail".to_owned(),
        };
        assert_eq!(err.status(), Some(status));
        assert_eq!(err.response_body(), Some("detail"));
        assert!(!err.is_decode());
        assert_eq!(err.is_rate_limited(), rate_limited);
        assert_eq!(err.is_not_found(), not_found);
        assert_eq!(err.is_forbidden(), forbidden);
        assert_eq!(err.is_validation_failed(), validation_failed);
        assert_eq!(err.is_transient(), transient);
    }

    #[test]
    fn rate_limit_header_parsers_extract_valid_values() {
        use ctl_forge::github::{parse_rate_limit_remaining, parse_retry_after};
        use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};

        let mut headers = HeaderMap::new();
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static(" 0 "));
        headers.insert(RETRY_AFTER, HeaderValue::from_static(" 60 "));
        assert_eq!(parse_rate_limit_remaining(&headers), Some(0));
        assert_eq!(parse_retry_after(&headers).as_deref(), Some("60"));

        let empty = HeaderMap::new();
        assert_eq!(parse_rate_limit_remaining(&empty), None);
        assert_eq!(parse_retry_after(&empty), None);
    }
}

#[cfg(feature = "github-graphql")]
mod graphql_tests {
    use ctl_forge::github::graphql::schema;
    use cynic::QueryBuilder as _;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path},
    };

    use super::*;

    #[derive(cynic::QueryFragment, Debug)]
    #[cynic(schema = "github", graphql_type = "Query")]
    struct ViewerQuery {
        viewer: Viewer,
    }

    #[derive(cynic::QueryFragment, Debug)]
    #[cynic(schema = "github", graphql_type = "User")]
    struct Viewer {
        login: String,
    }

    #[tokio::test]
    async fn executes_cynic_query_and_redacts_401_error() {
        let server = MockServer::start().await;
        let token = "ghp_graphql_secret_tok";

        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(header("authorization", format!("Bearer {token}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": { "viewer": { "login": "octocat" } }
            })))
            .expect(1)
            .mount(&server)
            .await;

        let cfg = GitHubConfig::builder()
            .api_base_url(server.uri())
            .allowed_hosts(
                AllowedHosts::github_default()
                    .with_extra("127.0.0.1")
                    .allow_insecure_loopback_http(),
            )
            .token_resolver(TokenResolver::fixed(token))
            .build();
        let client = GitHubClient::new_with_env_api_url(&cfg, None).expect("client");

        let resp = client
            .graphql(ViewerQuery::build(()))
            .await
            .expect("graphql query");
        assert_eq!(resp.data.expect("data").viewer.login, "octocat");

        // 401 echoing token must redact token
        let err_server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(
                ResponseTemplate::new(401).set_body_string(format!("bad credentials: {token}")),
            )
            .expect(1)
            .mount(&err_server)
            .await;

        let err_cfg = GitHubConfig::builder()
            .api_base_url(err_server.uri())
            .allowed_hosts(
                AllowedHosts::github_default()
                    .with_extra("127.0.0.1")
                    .allow_insecure_loopback_http(),
            )
            .token_resolver(TokenResolver::fixed(token))
            .build();
        let err_client = GitHubClient::new_with_env_api_url(&err_cfg, None).expect("err client");
        let err = err_client
            .graphql(ViewerQuery::build(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(
            err.to_string(),
            "GitHub API `graphql` failed with HTTP 401: bad credentials: <redacted>"
        );
    }
}
