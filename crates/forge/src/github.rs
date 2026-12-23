//! GitHub REST (`2026-03-10`) and GraphQL client built over `ctl-forge`'s
//! host allowlist, HTTPS enforcement, `TokenResolver`, and redirect-free HTTP
//! client.

#[cfg(feature = "github-rest")]
pub mod generated;

#[cfg(feature = "github-graphql")]
pub mod graphql;

use std::time::Duration;
use std::{env, fmt};

use bon::Builder;
use reqwest::Client as HttpClient;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderName};
use thiserror::Error;

use crate::auth::{AuthError, SensitiveHeader, Token, TokenResolver};
use crate::hosts::{AllowedHosts, HostError, normalize_github_host};
use crate::http::{DEFAULT_HTTP_TIMEOUT, HttpError, build_redirect_free_client, insert_header};

/// Default pinned GitHub REST API version header (`X-GitHub-Api-Version`).
pub const DEFAULT_API_VERSION: &str = "2026-03-10";

/// Default public GitHub web host.
pub const DEFAULT_HOST: &str = "github.com";

/// Default public GitHub REST API base URL.
pub const DEFAULT_API_BASE_URL: &str = "https://api.github.com";

/// Default public GitHub GraphQL endpoint.
pub const DEFAULT_GRAPHQL_URL: &str = "https://api.github.com/graphql";

/// GitHub Smart HTTP username paired with a personal/installation access token.
pub const GIT_HTTP_USERNAME: &str = "x-access-token";

/// Returns the `(username, secret)` pair GitHub expects for Smart HTTP Basic
/// authentication (`x-access-token:<token>`).
#[must_use]
pub fn git_http_credentials(token: &Token) -> (&'static str, &str) {
    (GIT_HTTP_USERNAME, token.expose())
}

fn default_host() -> String {
    DEFAULT_HOST.to_owned()
}

fn default_api_version() -> String {
    DEFAULT_API_VERSION.to_owned()
}

fn default_user_agent() -> String {
    format!("ctl-forge/{}", env!("CARGO_PKG_VERSION"))
}

fn default_token_resolver() -> TokenResolver {
    TokenResolver::github_defaults(DEFAULT_HOST, ["repo"], "ctl-forge")
}

/// Configuration for [`GitHubClient`].
#[derive(Debug, Clone, Builder)]
#[builder(derive(Debug))]
pub struct GitHubConfig {
    /// Target GitHub host (defaults to `github.com`; `ssh.github.com`
    /// normalizes to `github.com`).
    #[builder(default = default_host(), into)]
    pub host: String,
    /// Optional explicit REST API base URL. When unset, falls back to
    /// `GITHUB_API_URL`, then `https://api.github.com` for `github.com` or
    /// `https://<host>/api/v3` for enterprise hosts.
    #[builder(into)]
    pub api_base_url: Option<String>,
    /// Optional explicit GraphQL endpoint URL. When unset, derives
    /// `https://api.github.com/graphql` for `github.com`,
    /// `<api_base_url>/graphql` when `api_base_url` is set, or
    /// `https://<host>/api/graphql` for enterprise hosts.
    #[builder(into)]
    pub graphql_url: Option<String>,
    /// Value sent in the `X-GitHub-Api-Version` header (defaults to
    /// [`DEFAULT_API_VERSION`]).
    #[builder(default = default_api_version(), into)]
    pub api_version: String,
    /// Host allowlist and HTTPS policy checked before token resolution or HTTP
    /// traffic.
    #[builder(default = AllowedHosts::github_default())]
    pub allowed_hosts: AllowedHosts,
    /// Credential resolver checked only after host and URL validation succeed.
    #[builder(default = default_token_resolver())]
    pub token_resolver: TokenResolver,
    /// HTTP `User-Agent` header value.
    #[builder(default = default_user_agent(), into)]
    pub user_agent: String,
    /// Per-request HTTP timeout.
    #[builder(default = DEFAULT_HTTP_TIMEOUT)]
    pub timeout: Duration,
}

impl Default for GitHubConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

/// Failures returned by [`GitHubClient`] construction and operations.
#[derive(Debug, Error)]
pub enum GitHubError {
    /// Target host or effective API/GraphQL base URL violated the allowlist or
    /// HTTPS policy (raised before token resolution).
    #[error(transparent)]
    Host(#[from] HostError),
    /// Resolving or formatting the GitHub token failed.
    #[error(transparent)]
    Auth(#[from] AuthError),
    /// Building the underlying HTTP client failed.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// Network transport error (URL stripped).
    #[error("GitHub API transport error during `{operation}`: {source}")]
    Transport {
        /// Operation label.
        operation: &'static str,
        /// URL-stripped `reqwest` error.
        #[source]
        source: reqwest::Error,
    },
    /// Non-success HTTP response (body redacted).
    #[error("GitHub API `{operation}` failed with HTTP {status}: {body}")]
    HttpStatus {
        /// Operation label.
        operation: &'static str,
        /// HTTP status code.
        status: u16,
        /// Secret-redacted response detail.
        body: String,
    },
    /// Response decoding or missing required field error (redacted).
    #[error("GitHub API `{operation}` response error: {message}")]
    Decode {
        /// Operation label.
        operation: &'static str,
        /// Secret-redacted diagnostic message.
        message: String,
    },
}

/// Authenticated GitHub API client sharing one redirect-free `reqwest::Client`.
#[derive(Clone)]
pub struct GitHubClient {
    host: String,
    api_base_url: String,
    graphql_url: String,
    token: Token,
    http: HttpClient,
    #[cfg(feature = "github-rest")]
    rest: generated::client::Client,
}

impl fmt::Debug for GitHubClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubClient")
            .field("host", &self.host)
            .field("api_base_url", &self.api_base_url)
            .field("graphql_url", &self.graphql_url)
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

impl GitHubClient {
    /// Validates the host and effective API/GraphQL URLs, resolves credentials,
    /// and constructs a redirect-free GitHub client.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError::Host`] before token lookup if the host or
    /// effective base URL is unlisted or cleartext HTTP (without explicit
    /// loopback opt-in), [`GitHubError::Auth`] if no token resolves, or
    /// [`GitHubError::Http`] if client construction fails.
    pub fn new(config: &GitHubConfig) -> Result<Self, GitHubError> {
        let env_api_url = env::var("GITHUB_API_URL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let env_graphql_url = env::var("GITHUB_GRAPHQL_URL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        Self::new_with_env_urls(config, env_api_url.as_deref(), env_graphql_url.as_deref())
    }

    /// Same as [`Self::new`], taking an explicit `GITHUB_API_URL` override
    /// value instead of reading the process environment.
    ///
    /// # Errors
    ///
    /// Same as [`Self::new`].
    pub fn new_with_env_api_url(
        config: &GitHubConfig,
        env_api_url: Option<&str>,
    ) -> Result<Self, GitHubError> {
        Self::new_with_env_urls(config, env_api_url, None)
    }

    /// Same as [`Self::new`], taking explicit `GITHUB_API_URL` and
    /// `GITHUB_GRAPHQL_URL` overrides instead of reading the process
    /// environment.
    ///
    /// # Errors
    ///
    /// Same as [`Self::new`].
    pub fn new_with_env_urls(
        config: &GitHubConfig,
        env_api_url: Option<&str>,
        env_graphql_url: Option<&str>,
    ) -> Result<Self, GitHubError> {
        // 1. Validate target host BEFORE resolving tokens or sending HTTP
        //    traffic.
        let host = config.allowed_hosts.validate_host(&config.host)?;

        // 2. Resolve and validate effective REST and GraphQL base URLs BEFORE
        //    token resolution.
        let custom_api_base = config
            .api_base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| env_api_url.map(str::trim).filter(|value| !value.is_empty()));
        let effective_api_base = custom_api_base.map_or_else(
            || default_api_base_for_host(&host),
            |raw| raw.trim_end_matches('/').to_owned(),
        );
        let validated_api = config.allowed_hosts.validate_url(&effective_api_base)?;
        let api_base_url = validated_api.as_str().trim_end_matches('/').to_owned();

        let effective_graphql = config
            .graphql_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                env_graphql_url
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
            .map_or_else(
                || default_graphql_url_for(&host, custom_api_base.map(|_| api_base_url.as_str())),
                |raw| raw.trim_end_matches('/').to_owned(),
            );
        let validated_graphql = config.allowed_hosts.validate_url(&effective_graphql)?;
        let graphql_url = validated_graphql.as_str().trim_end_matches('/').to_owned();

        // 3. Resolve token only after all URL and host checks pass.
        let token = config.token_resolver.resolve()?;

        let mut default_headers = HeaderMap::new();
        let _ = default_headers.insert(AUTHORIZATION, SensitiveHeader::bearer(&token)?);
        insert_header(&mut default_headers, ACCEPT, "application/vnd.github+json")?;
        insert_header(
            &mut default_headers,
            HeaderName::from_static("x-github-api-version"),
            &config.api_version,
        )?;

        let http = build_redirect_free_client(&config.user_agent, config.timeout, default_headers)?;

        #[cfg(feature = "github-rest")]
        let rest = generated::client::Client::with_client(&api_base_url, http.clone());

        Ok(Self {
            host,
            api_base_url,
            graphql_url,
            token,
            http,
            #[cfg(feature = "github-rest")]
            rest,
        })
    }

    /// Normalized target GitHub hostname.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Validated REST API base URL.
    #[must_use]
    pub fn api_base_url(&self) -> &str {
        &self.api_base_url
    }

    /// Validated GraphQL endpoint URL.
    #[must_use]
    pub fn graphql_url(&self) -> &str {
        &self.graphql_url
    }

    /// Resolved token (with redacted [`Debug`]).
    #[must_use]
    pub const fn token(&self) -> &Token {
        &self.token
    }

    /// Underlying authenticated, redirect-free `reqwest::Client`.
    #[must_use]
    pub const fn http_client(&self) -> &HttpClient {
        &self.http
    }

    /// Underlying `progeny`-generated typed GitHub REST client.
    #[cfg(feature = "github-rest")]
    #[must_use]
    pub const fn rest(&self) -> &generated::client::Client {
        &self.rest
    }

    #[cfg(any(
        feature = "github-git",
        feature = "github-repos",
        feature = "github-pulls",
        feature = "github-graphql"
    ))]
    pub(crate) fn redact_bytes(&self, bytes: &[u8]) -> String {
        let raw = String::from_utf8_lossy(bytes);
        self.token.redact(raw.trim())
    }

    #[cfg(any(
        feature = "github-git",
        feature = "github-repos",
        feature = "github-pulls",
        feature = "github-graphql"
    ))]
    pub(crate) fn redact_str(&self, text: &str) -> String {
        self.token.redact(text.trim())
    }

    #[cfg(any(
        feature = "github-git",
        feature = "github-repos",
        feature = "github-pulls"
    ))]
    async fn map_rest_error<E: fmt::Debug>(
        &self,
        operation: &'static str,
        err: generated::client::Error<E>,
    ) -> GitHubError {
        match err {
            generated::client::Error::Request(source) => GitHubError::Transport {
                operation,
                source: source.without_url(),
            },
            generated::client::Error::Declared(resp) => GitHubError::HttpStatus {
                operation,
                status: resp.status().as_u16(),
                body: self.redact_str(&format!("{:?}", resp.into_value())),
            },
            generated::client::Error::UnexpectedStatus(resp) => {
                let status = resp.status().as_u16();
                let body = match resp.bytes().await {
                    Ok(bytes) => self.redact_bytes(&bytes),
                    Err(read_err) => self.redact_str(&read_err.without_url().to_string()),
                };
                GitHubError::HttpStatus {
                    operation,
                    status,
                    body,
                }
            }
            other @ (generated::client::Error::BodyRead(_)
            | generated::client::Error::Decode(_)
            | generated::client::Error::HeaderDecode(_)
            | generated::client::Error::BodyTooLarge(_)
            | generated::client::Error::DegradedPage(_)
            | generated::client::Error::UnsendablePath {
                parameter: _,
                rendered: _,
            }) => GitHubError::Decode {
                operation,
                message: self.redact_str(&other.to_string()),
            },
        }
    }
}

fn default_api_base_for_host(host: &str) -> String {
    if normalize_github_host(host) == DEFAULT_HOST {
        DEFAULT_API_BASE_URL.to_owned()
    } else {
        format!("https://{host}/api/v3")
    }
}

fn default_graphql_url_for(host: &str, custom_api_base: Option<&str>) -> String {
    custom_api_base.map_or_else(
        || {
            if normalize_github_host(host) == DEFAULT_HOST {
                DEFAULT_GRAPHQL_URL.to_owned()
            } else {
                format!("https://{host}/api/graphql")
            }
        },
        |api_base_url| {
            let trimmed = api_base_url.trim_end_matches('/');
            let base = trimmed.strip_suffix("/v3").unwrap_or(trimmed);
            format!("{base}/graphql")
        },
    )
}

#[cfg(feature = "github-git")]
impl GitHubClient {
    /// Checks whether commit `sha` exists in `owner/repo` via
    /// `GET /repos/{owner}/{repo}/git/commits/{commit_sha}`.
    ///
    /// Returns `Ok(false)` on HTTP 404 or 409 (empty repository).
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on non-404/409 HTTP or transport failures.
    pub async fn commit_exists(
        &self,
        owner: &str,
        repo: &str,
        sha: &str,
    ) -> Result<bool, GitHubError> {
        let params = generated::client::GitGetCommitParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            commit_sha: sha.to_owned(),
        };
        match self.rest.git_get_commit(params).send().await {
            Ok(_) => Ok(true),
            Err(generated::client::Error::Declared(resp))
                if matches!(
                    resp.value(),
                    generated::client::GitGetCommitError::NotFound(_)
                        | generated::client::GitGetCommitError::Conflict(_)
                ) =>
            {
                Ok(false)
            }
            Err(err) => Err(self.map_rest_error("git_get_commit", err).await),
        }
    }

    /// Creates a Git reference (`refs/heads/...`) at `sha` via
    /// `POST /repos/{owner}/{repo}/git/refs`, returning the created ref name.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when GitHub rejects the ref creation or
    /// transport fails.
    pub async fn create_ref(
        &self,
        owner: &str,
        repo: &str,
        ref_name: &str,
        sha: &str,
    ) -> Result<String, GitHubError> {
        let params = generated::client::GitCreateRefParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            body: generated::types::PullRequestStackBase {
                ref_: ref_name.to_owned(),
                sha: sha.to_owned(),
            },
        };
        match self.rest.git_create_ref(params).send().await {
            Ok(ok) => Ok(ok
                .into_value()
                .body
                .ref_
                .unwrap_or_else(|| ref_name.to_owned())),
            Err(err) => Err(self.map_rest_error("git_create_ref", err).await),
        }
    }
}

#[cfg(feature = "github-repos")]
impl GitHubClient {
    /// Updates the repository's default branch via `PATCH
    /// /repos/{owner}/{repo}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when GitHub rejects the update or transport
    /// fails.
    pub async fn set_default_branch(
        &self,
        owner: &str,
        repo: &str,
        default_branch: &str,
    ) -> Result<(), GitHubError> {
        let body = generated::types::ReposUpdateBody {
            default_branch: Some(default_branch.to_owned()),
            ..Default::default()
        };
        let params = generated::client::ReposUpdateParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            body: Some(body),
        };
        match self.rest.repos_update(params).send().await {
            Ok(_) => Ok(()),
            Err(err) => Err(self.map_rest_error("repos_update", err).await),
        }
    }
}

/// Compact summary of a GitHub pull request returned by high-level helpers.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSummary {
    /// Pull request number.
    pub number: u64,
    /// Web URL (`html_url`).
    pub html_url: String,
    /// Head branch name (`head.ref`).
    pub head_ref: String,
    /// Head commit SHA (`head.sha`).
    pub head_sha: String,
    /// Base branch name (`base.ref`).
    pub base_ref: String,
}

/// Head branch metadata for a single pull request.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestHead {
    /// Pull request number.
    pub number: u64,
    /// Web URL (`html_url`).
    pub html_url: String,
    /// Head branch name (`head.ref`).
    pub head_ref: String,
    /// Head commit SHA (`head.sha`).
    pub head_sha: String,
    /// Head repository `owner/name` slug when present.
    pub head_repo_full_name: Option<String>,
}

/// Whether a newly opened pull request starts ready for review or as a draft.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestDraft {
    /// Open the pull request ready for review.
    #[default]
    Ready,
    /// Open the pull request as a draft.
    Draft,
}

/// Input parameters for [`GitHubClient::create_pr`].
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, Builder)]
#[builder(derive(Debug))]
pub struct CreatePullRequest<'a> {
    /// Repository owner.
    pub owner: &'a str,
    /// Repository name.
    pub repo: &'a str,
    /// Pull request title.
    pub title: &'a str,
    /// Head branch name.
    pub head: &'a str,
    /// Base branch name.
    pub base: &'a str,
    /// Optional pull request body markdown.
    pub body: Option<&'a str>,
    /// Whether to open as a draft pull request.
    #[builder(default)]
    pub draft: PullRequestDraft,
}

/// Input parameters for [`GitHubClient::update_pr`].
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, Builder)]
#[builder(derive(Debug))]
pub struct UpdatePullRequest<'a> {
    /// Repository owner.
    pub owner: &'a str,
    /// Repository name.
    pub repo: &'a str,
    /// Pull request number.
    pub number: u64,
    /// Optional updated title.
    pub title: Option<&'a str>,
    /// Optional updated body markdown.
    pub body: Option<&'a str>,
    /// Optional updated base branch.
    pub base: Option<&'a str>,
}

#[cfg(feature = "github-pulls")]
impl GitHubClient {
    /// Finds an open pull request in `owner/repo` whose head branch equals
    /// `head_branch` and whose head repository is the target repository itself
    /// (filtering out cross-repository fork PRs).
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn find_open_pr(
        &self,
        owner: &str,
        repo: &str,
        head_branch: &str,
        base_branch: Option<&str>,
    ) -> Result<Option<PullRequestSummary>, GitHubError> {
        let target_full_name = format!("{owner}/{repo}");
        let params = generated::client::PullsListParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            state: Some(generated::types::IssuesListState::Open),
            head: Some(format!("{owner}:{head_branch}")),
            base: base_branch.map(ToOwned::to_owned),
            sort: None,
            direction: None,
            per_page: Some(100),
            page: Some(1),
        };
        let list = match self.rest.pulls_list(params).send().await {
            Ok(resp) => resp.into_value().body,
            Err(err) => return Err(self.map_rest_error("pulls_list", err).await),
        };

        for pr in list {
            let Some(head) = pr.head.as_ref() else {
                continue;
            };
            let head_repo_matches = head
                .repo
                .as_ref()
                .and_then(|r| r.full_name.as_deref())
                .is_some_and(|full_name| full_name.eq_ignore_ascii_case(&target_full_name));
            if !head_repo_matches {
                continue;
            }
            if head.ref_.as_deref() != Some(head_branch) {
                continue;
            }
            let Some(number) = pr.number.and_then(|n| u64::try_from(n).ok()) else {
                continue;
            };
            return Ok(Some(PullRequestSummary {
                number,
                html_url: pr.html_url.unwrap_or_default(),
                head_ref: head.ref_.clone().unwrap_or_default(),
                head_sha: head.sha.clone().unwrap_or_default(),
                base_ref: pr.base.and_then(|b| b.ref_).unwrap_or_default(),
            }));
        }

        Ok(None)
    }

    /// Creates a pull request via `POST /repos/{owner}/{repo}/pulls`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn create_pr(
        &self,
        request: &CreatePullRequest<'_>,
    ) -> Result<PullRequestSummary, GitHubError> {
        let params = generated::client::PullsCreateParams {
            owner: request.owner.to_owned(),
            repo: request.repo.to_owned(),
            body: generated::types::PullsCreateBody {
                title: Some(request.title.to_owned()),
                head: request.head.to_owned(),
                base: request.base.to_owned(),
                body: request.body.map(ToOwned::to_owned),
                draft: Some(matches!(request.draft, PullRequestDraft::Draft)),
                head_repo: None,
                issue: None,
                maintainer_can_modify: None,
            },
        };
        let created = match self.rest.pulls_create(params).send().await {
            Ok(resp) => resp.into_value().body,
            Err(err) => return Err(self.map_rest_error("pulls_create", err).await),
        };
        pr_summary_from_full("pulls_create", created)
    }

    /// Updates a pull request via `PATCH
    /// /repos/{owner}/{repo}/pulls/{pull_number}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn update_pr(
        &self,
        request: &UpdatePullRequest<'_>,
    ) -> Result<PullRequestSummary, GitHubError> {
        let pull_number = i64::try_from(request.number).map_err(|err| GitHubError::Decode {
            operation: "pulls_update",
            message: format!(
                "pull request number {} exceeds i64::MAX: {err}",
                request.number
            ),
        })?;
        let params = generated::client::PullsUpdateParams {
            owner: request.owner.to_owned(),
            repo: request.repo.to_owned(),
            pull_number,
            body: Some(generated::types::PullsUpdateBody {
                title: request.title.map(ToOwned::to_owned),
                body: request.body.map(ToOwned::to_owned),
                base: request.base.map(ToOwned::to_owned),
                state: None,
                maintainer_can_modify: None,
            }),
        };
        let updated = match self.rest.pulls_update(params).send().await {
            Ok(resp) => resp.into_value(),
            Err(err) => return Err(self.map_rest_error("pulls_update", err).await),
        };
        pr_summary_from_full("pulls_update", updated)
    }

    /// Fetches head ref metadata for a pull request via
    /// `GET /repos/{owner}/{repo}/pulls/{pull_number}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn get_pr_head(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestHead, GitHubError> {
        let pull_number = i64::try_from(number).map_err(|err| GitHubError::Decode {
            operation: "pulls_get",
            message: format!("pull request number {number} exceeds i64::MAX: {err}"),
        })?;
        let params = generated::client::PullsGetParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            pull_number,
        };
        let pr = match self.rest.pulls_get(params).send().await {
            Ok(resp) => resp.into_value(),
            Err(err) => return Err(self.map_rest_error("pulls_get", err).await),
        };
        let head = pr.head.ok_or_else(|| GitHubError::Decode {
            operation: "pulls_get",
            message: "pull request response missing `head` object".to_owned(),
        })?;
        let parsed_number = pr
            .number
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(number);
        Ok(PullRequestHead {
            number: parsed_number,
            html_url: pr.html_url.unwrap_or_default(),
            head_ref: head.ref_.unwrap_or_default(),
            head_sha: head.sha.unwrap_or_default(),
            head_repo_full_name: head.repo.and_then(|r| r.full_name),
        })
    }
}

#[cfg(feature = "github-pulls")]
fn pr_summary_from_full(
    operation: &'static str,
    pr: generated::types::read::PullRequest,
) -> Result<PullRequestSummary, GitHubError> {
    let number = pr
        .number
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| GitHubError::Decode {
            operation,
            message: "pull request response missing valid `number`".to_owned(),
        })?;
    let head = pr.head.unwrap_or_default();
    let base = pr.base.unwrap_or_default();
    Ok(PullRequestSummary {
        number,
        html_url: pr.html_url.unwrap_or_default(),
        head_ref: head.ref_.unwrap_or_default(),
        head_sha: head.sha.unwrap_or_default(),
        base_ref: base.ref_.unwrap_or_default(),
    })
}
