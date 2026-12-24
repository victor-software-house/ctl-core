//! GitHub REST (`2026-03-10`) and GraphQL client built over `ctl-forge`'s
//! host allowlist, HTTPS enforcement, `TokenResolver`, and redirect-free HTTP
//! client.

#[cfg(feature = "github-rest")]
pub mod generated;

#[cfg(feature = "github-graphql")]
pub mod graphql;

#[cfg(any(
    feature = "github-git",
    feature = "github-repos",
    feature = "github-pulls"
))]
mod rest;

use std::time::Duration;
use std::{env, fmt};

use bon::Builder;
use ctl_text::StrExt;
#[cfg(feature = "github-rest")]
use generated::client::{Client as RestClient, Error as RestError};
use reqwest::Client as HttpClient;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderName, RETRY_AFTER};
#[cfg(feature = "github-git")]
pub use rest::RefUpdateMode;
#[cfg(feature = "github-pulls")]
pub use rest::{
    CreatePullRequest, PullRequestDraft, PullRequestHead, PullRequestSummary, UpdatePullRequest,
};
use thiserror::Error;

use crate::auth::{AuthError, SensitiveHeader, Token, TokenResolver};
use crate::hosts::{AllowedHosts, HostError, is_loopback_http_url, normalize_github_host};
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
    /// Optional explicit GraphQL endpoint URL. When unset, falls back to
    /// `GITHUB_GRAPHQL_URL`, then derives `https://api.github.com/graphql` for
    /// `github.com`, replaces a trailing `/api/v3` with `/api/graphql` (or
    /// appends `/graphql`) when `api_base_url` is set, or uses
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
        /// Parsed `x-ratelimit-remaining` response header when present.
        rate_limit_remaining: Option<u64>,
        /// Parsed `retry-after` response header when present and non-empty.
        retry_after: Option<String>,
        /// Secret-redacted response detail.
        body: String,
    },
    /// GraphQL endpoint returned one or more `errors` entries (redacted).
    #[error("GitHub GraphQL `{operation}` error: {message}")]
    GraphQl {
        /// Operation label.
        operation: &'static str,
        /// `true` when any GraphQL error reported `type: "RATE_LIMITED"` or
        /// `extensions.code: "RATE_LIMITED"`.
        rate_limited: bool,
        /// Secret-redacted joined GraphQL error message.
        message: String,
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

impl GitHubError {
    /// Returns `true` when this error represents a GitHub rate-limit refusal:
    /// HTTP 429, HTTP 403 with `x-ratelimit-remaining: 0`, a `retry-after`
    /// header, or a secondary rate-limit message, or a GraphQL `RATE_LIMITED`
    /// error.
    #[must_use]
    pub fn is_rate_limited(&self) -> bool {
        match self {
            Self::HttpStatus {
                operation: _,
                status: 429,
                rate_limit_remaining: _,
                retry_after: _,
                body: _,
            }
            | Self::HttpStatus {
                operation: _,
                status: 403,
                rate_limit_remaining: Some(0),
                retry_after: _,
                body: _,
            }
            | Self::HttpStatus {
                operation: _,
                status: 403,
                rate_limit_remaining: _,
                retry_after: Some(_),
                body: _,
            }
            | Self::GraphQl {
                operation: _,
                rate_limited: true,
                message: _,
            } => true,
            Self::HttpStatus {
                operation: _,
                status: 403,
                rate_limit_remaining: _,
                retry_after: None,
                body,
            } => body.to_ascii_lowercase().contains("secondary rate limit"),
            Self::Host(_)
            | Self::Auth(_)
            | Self::Http(_)
            | Self::Transport {
                operation: _,
                source: _,
            }
            | Self::HttpStatus {
                operation: _,
                status: _,
                rate_limit_remaining: _,
                retry_after: _,
                body: _,
            }
            | Self::GraphQl {
                operation: _,
                rate_limited: false,
                message: _,
            }
            | Self::Decode {
                operation: _,
                message: _,
            } => false,
        }
    }

    /// Returns the HTTP status code when this error came from an HTTP response.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::HttpStatus {
                operation: _,
                status,
                rate_limit_remaining: _,
                retry_after: _,
                body: _,
            } => Some(*status),
            Self::Host(_)
            | Self::Auth(_)
            | Self::Http(_)
            | Self::Transport {
                operation: _,
                source: _,
            }
            | Self::GraphQl {
                operation: _,
                rate_limited: _,
                message: _,
            }
            | Self::Decode {
                operation: _,
                message: _,
            } => None,
        }
    }

    /// Returns `true` when GitHub answered HTTP 404 Not Found.
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self.status(), Some(404))
    }

    /// Returns `true` when GitHub answered HTTP 403 Forbidden.
    #[must_use]
    pub const fn is_forbidden(&self) -> bool {
        matches!(self.status(), Some(403))
    }

    /// Returns `true` when GitHub answered HTTP 422 Unprocessable Entity.
    #[must_use]
    pub const fn is_validation_failed(&self) -> bool {
        matches!(self.status(), Some(422))
    }

    /// Returns the redacted HTTP response body when this error came from an
    /// HTTP response.
    #[must_use]
    pub fn response_body(&self) -> Option<&str> {
        match self {
            Self::HttpStatus {
                operation: _,
                status: _,
                rate_limit_remaining: _,
                retry_after: _,
                body,
            } => Some(body.as_str()),
            Self::Host(_)
            | Self::Auth(_)
            | Self::Http(_)
            | Self::Transport {
                operation: _,
                source: _,
            }
            | Self::GraphQl {
                operation: _,
                rate_limited: _,
                message: _,
            }
            | Self::Decode {
                operation: _,
                message: _,
            } => None,
        }
    }

    /// Returns `true` when the failure is a response decoding or invalid
    /// payload error.
    #[must_use]
    pub const fn is_decode(&self) -> bool {
        matches!(
            self,
            Self::Decode {
                operation: _,
                message: _,
            }
        )
    }

    /// Returns `true` when the failure is transient or unavailable: transport
    /// error, HTTP 5xx, or a GitHub rate-limit refusal.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        self.is_rate_limited()
            || matches!(self.status(), Some(500..=599))
            || matches!(
                self,
                Self::Transport {
                    operation: _,
                    source: _,
                }
            )
    }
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
    rest: RestClient,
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
            .and_then(|value| value.non_blank().map(ToOwned::to_owned));
        let env_graphql_url = env::var("GITHUB_GRAPHQL_URL")
            .ok()
            .and_then(|value| value.non_blank().map(ToOwned::to_owned));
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
        let explicit_api_base = config.api_base_url.as_deref().and_then(StrExt::non_blank);
        let custom_api_base = explicit_api_base.or_else(|| env_api_url.and_then(StrExt::non_blank));
        let effective_api_base = custom_api_base.map_or_else(
            || default_api_base_for_host(&host),
            |raw| raw.trim_end_matches('/').to_owned(),
        );
        let validated_api = config.allowed_hosts.validate_url(&effective_api_base)?;
        let api_base_url = validated_api.as_str().trim_end_matches('/').to_owned();

        let explicit_graphql = config.graphql_url.as_deref().and_then(StrExt::non_blank);
        let env_graphql = env_graphql_url.and_then(StrExt::non_blank);
        let api_is_loopback = is_loopback_http_url(&api_base_url);
        let chosen_graphql = explicit_graphql.or_else(|| {
            if explicit_api_base.is_some() {
                None
            } else if api_is_loopback {
                env_graphql.filter(|url| is_loopback_http_url(url))
            } else {
                env_graphql
            }
        });
        let effective_graphql = chosen_graphql.map_or_else(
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
        let rest = RestClient::with_client(&api_base_url, http.clone());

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
    pub const fn rest(&self) -> &RestClient {
        &self.rest
    }

    pub(crate) fn redact_bytes(&self, bytes: &[u8]) -> String {
        let raw = String::from_utf8_lossy(bytes);
        self.token.redact(raw.trim())
    }

    #[cfg(any(feature = "github-rest", feature = "github-graphql"))]
    pub(crate) fn redact_str(&self, text: &str) -> String {
        self.token.redact(text.trim())
    }

    /// Reads a raw `reqwest::Response`, converting transport failures and
    /// non-2xx responses into redacted [`GitHubError`] values with rate-limit
    /// headers preserved.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError::Transport`] when reading the response body fails
    /// or [`GitHubError::HttpStatus`] when the HTTP status is not 2xx.
    pub async fn read_response_bytes(
        &self,
        operation: &'static str,
        response: reqwest::Response,
    ) -> Result<Vec<u8>, GitHubError> {
        let status = response.status();
        let rate_limit_remaining = parse_rate_limit_remaining(response.headers());
        let retry_after = parse_retry_after(response.headers());
        let bytes = response
            .bytes()
            .await
            .map_err(|source| GitHubError::Transport {
                operation,
                source: source.without_url(),
            })?;
        if !status.is_success() {
            return Err(GitHubError::HttpStatus {
                operation,
                status: status.as_u16(),
                rate_limit_remaining,
                retry_after,
                body: self.redact_bytes(&bytes),
            });
        }
        Ok(bytes.to_vec())
    }

    /// Converts a `progeny`-generated REST error into [`GitHubError`],
    /// redacting credentials from every response body and preserving
    /// rate-limit headers and non-2xx HTTP status classification.
    #[cfg(feature = "github-rest")]
    pub async fn map_rest_error<E: fmt::Debug>(
        &self,
        operation: &'static str,
        err: RestError<E>,
    ) -> GitHubError {
        match err {
            RestError::Request(source) => GitHubError::Transport {
                operation,
                source: source.without_url(),
            },
            RestError::Declared(resp) => {
                let status = resp.status().as_u16();
                let rate_limit_remaining = parse_rate_limit_remaining(resp.headers());
                let retry_after = parse_retry_after(resp.headers());
                let raw = resp
                    .raw_body()
                    .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
                let detail = raw.unwrap_or_else(|| format!("{:?}", resp.into_value()));
                GitHubError::HttpStatus {
                    operation,
                    status,
                    rate_limit_remaining,
                    retry_after,
                    body: self.redact_str(&detail),
                }
            }
            RestError::UnexpectedStatus(resp) => {
                let status = resp.status().as_u16();
                let rate_limit_remaining = parse_rate_limit_remaining(resp.headers());
                let retry_after = parse_retry_after(resp.headers());
                let body = match resp.bytes().await {
                    Ok(bytes) => self.redact_bytes(&bytes),
                    Err(read_err) => self.redact_str(&read_err.without_url().to_string()),
                };
                GitHubError::HttpStatus {
                    operation,
                    status,
                    rate_limit_remaining,
                    retry_after,
                    body,
                }
            }
            RestError::Decode(err) if !err.status().is_success() => GitHubError::HttpStatus {
                operation,
                status: err.status().as_u16(),
                rate_limit_remaining: None,
                retry_after: None,
                body: self.redact_str(&err.to_string()),
            },
            other @ (RestError::BodyRead(_)
            | RestError::Decode(_)
            | RestError::HeaderDecode(_)
            | RestError::BodyTooLarge(_)
            | RestError::DegradedPage(_)
            | RestError::UnsendablePath {
                parameter: _,
                rendered: _,
            }) => GitHubError::Decode {
                operation,
                message: self.redact_str(&other.to_string()),
            },
        }
    }
}

/// Parses GitHub's `x-ratelimit-remaining` header when present and numeric.
#[must_use]
pub fn parse_rate_limit_remaining(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
}

/// Parses the HTTP `retry-after` header when present and non-empty.
#[must_use]
pub fn parse_retry_after(headers: &HeaderMap) -> Option<String> {
    headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(StrExt::non_blank)
        .map(ToOwned::to_owned)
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
            trimmed.strip_suffix("/api/v3").map_or_else(
                || format!("{trimmed}/graphql"),
                |root| format!("{root}/api/graphql"),
            )
        },
    )
}
