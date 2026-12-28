//! Integration tests for `ctl-forge`'s `cynic`-checked GraphQL client and
//! typed mutations, including error redaction and `RATE_LIMITED` detection.

#![cfg(feature = "github-graphql")]

use ctl_forge::{
    AllowedHosts, TokenResolver,
    github::{
        GitHubClient, GitHubConfig, GitHubError,
        graphql::{
            AutoMergeMethod, CreateCommitOnBranchRequest, EnablePullRequestAutoMergeRequest,
            GraphQlFileAddition,
        },
    },
};
use cynic::QueryBuilder as _;
use insta::assert_snapshot;
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

#[derive(cynic::QueryFragment, Debug)]
#[cynic(
    schema = "github",
    schema_module = "ctl_forge::github::graphql::schema",
    graphql_type = "Query"
)]
#[expect(dead_code, reason = "query fields only decoded on success")]
struct ViewerQuery {
    viewer: ViewerUser,
}

#[derive(cynic::QueryFragment, Debug)]
#[cynic(
    schema = "github",
    schema_module = "ctl_forge::github::graphql::schema",
    graphql_type = "User"
)]
#[expect(dead_code, reason = "query fields only decoded on success")]
struct ViewerUser {
    login: String,
}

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
    GitHubClient::new_with_env_api_url(&cfg, None).expect("client")
}

#[tokio::test]
async fn graphql_decode_error_redacts_secret() {
    let server = MockServer::start().await;
    let secret = "ghp_gql_decode_secret";

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("not-json {secret}")))
        .mount(&server)
        .await;

    let client = mock_client(&server.uri(), secret);
    let err = client
        .graphql(ViewerQuery::build(()))
        .await
        .expect_err("invalid JSON fails");
    assert!(matches!(
        err,
        GitHubError::Decode {
            operation: _,
            message: _,
        }
    ));
    assert!(!err.to_string().contains(secret));
}

#[tokio::test]
async fn graphql_typed_mutations_succeed() {
    let server = MockServer::start().await;
    let client = mock_client(&server.uri(), "ghp_gql_typed_secret");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "createCommitOnBranch": { "commit": { "oid": "1111111111111111111111111111111111111111" } } }
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let additions = [GraphQlFileAddition {
        path: "README.md".to_owned(),
        contents_base64: "aGkK".to_owned(),
    }];
    let deletions = ["OLD.md".to_owned()];
    let commit_req = CreateCommitOnBranchRequest::builder()
        .repository_name_with_owner("acme/app")
        .branch_name("verctl/release/main")
        .expected_head_oid("0000000000000000000000000000000000000000")
        .headline("chore(release): version packages")
        .body("details")
        .additions(&additions)
        .deletions(&deletions)
        .build();
    let oid = client
        .create_commit_on_branch(&commit_req)
        .await
        .expect("create_commit_on_branch");
    assert_eq!(oid, "1111111111111111111111111111111111111111");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "enablePullRequestAutoMerge": {
                    "pullRequest": { "autoMergeRequest": { "enabledAt": "2026-12-23T12:00:00Z" } }
                }
            }
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let enable_req = EnablePullRequestAutoMergeRequest::builder()
        .pull_request_id("PR_kwDO123")
        .merge_method(AutoMergeMethod::Squash)
        .commit_headline("chore: release (#1)")
        .commit_body("notes")
        .build();
    let enabled_at = client
        .enable_pull_request_auto_merge(&enable_req)
        .await
        .expect("enable_pull_request_auto_merge");
    assert_eq!(enabled_at, "2026-12-23T12:00:00Z");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "disablePullRequestAutoMerge": { "pullRequest": { "id": "PR_kwDO123" } } }
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let disabled_id = client
        .disable_pull_request_auto_merge("PR_kwDO123")
        .await
        .expect("disable_pull_request_auto_merge");
    assert_eq!(disabled_id, "PR_kwDO123");
}

#[tokio::test]
async fn graphql_partial_error_redacts_and_rate_limit_is_detected() {
    let server = MockServer::start().await;
    let secret = "ghp_gql_error_secret";
    let client = mock_client(&server.uri(), secret);

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "disablePullRequestAutoMerge": { "pullRequest": { "id": "PR_kwDO123" } } },
            "errors": [{ "message": format!("boom {secret}") }]
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let partial_err = client
        .disable_pull_request_auto_merge("PR_kwDO123")
        .await
        .expect_err("partial GraphQL errors must fail closed");
    assert!(!partial_err.is_rate_limited());
    assert_snapshot!(
        partial_err.to_string(),
        @"GitHub GraphQL `disablePullRequestAutoMerge` error: boom <redacted>"
    );

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{ "type": "RATE_LIMITED", "message": "API rate limit exceeded" }]
        })))
        .mount(&server)
        .await;

    let gql_rl = client
        .disable_pull_request_auto_merge("PR_kwDO123")
        .await
        .expect_err("GraphQL RATE_LIMITED fails");
    assert!(gql_rl.is_rate_limited());
    assert!(matches!(
        gql_rl,
        GitHubError::GraphQl {
            operation: "disablePullRequestAutoMerge",
            rate_limited: true,
            message: _,
        }
    ));
}
