//! Tool-agnostic token resolution, secret redaction, and sensitive HTTP
//! headers.

use std::fmt::{self, Write as _};
use std::process::Command;
use std::{env, io};

use bon::Builder;
use ctl_text::StrExt;
use reqwest::header::HeaderValue;
use thiserror::Error;

/// An in-memory authentication token whose [`Debug`] implementation never
/// prints its value.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// Wraps a non-empty secret string.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Trims `raw` and wraps it as a [`Token`] when non-blank, returning
    /// `None` when empty or whitespace-only.
    #[must_use]
    pub fn from_non_blank(raw: &str) -> Option<Self> {
        raw.non_blank().map(Self::new)
    }

    /// Exposes the raw token string for constructing authenticated requests.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Replaces any occurrence of this token inside `text` with `<redacted>`.
    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        if self.0.is_empty() {
            text.to_owned()
        } else {
            text.replace(&self.0, "<redacted>")
        }
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// Builds HTTP header values marked sensitive (`HeaderValue::set_sensitive`)
/// so transport diagnostics never log credentials.
#[derive(Debug, Clone, Copy)]
pub struct SensitiveHeader;

impl SensitiveHeader {
    /// Builds a sensitive `Authorization: Bearer <token>` header value.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidHeader`] if the token contains bytes
    /// forbidden in HTTP header values.
    pub fn bearer(token: &Token) -> Result<HeaderValue, AuthError> {
        Self::from_raw(&format!("Bearer {}", token.expose()))
    }

    /// Builds a sensitive header value from raw text.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidHeader`] if `raw` contains invalid
    /// HTTP header bytes.
    pub fn from_raw(raw: &str) -> Result<HeaderValue, AuthError> {
        #[expect(
            clippy::map_err_ignore,
            reason = "do not retain InvalidHeaderValue source that could reference secret bytes"
        )]
        let mut value = HeaderValue::from_str(raw).map_err(|_| AuthError::InvalidHeader)?;
        value.set_sensitive(true);
        Ok(value)
    }
}

/// Failures raised while resolving or formatting authentication credentials.
#[derive(Debug, Error)]
pub enum AuthError {
    /// No configured credential source produced a non-empty token.
    #[error("{message}")]
    MissingToken {
        /// Human-readable guidance including any pre-filled creation URL.
        message: String,
        /// Optional pre-filled classic token creation URL (for example on
        /// GitHub).
        creation_url: Option<String>,
    },
    /// Parsing the configured token command with `shell-words` failed.
    #[error("invalid token command syntax: {reason}")]
    InvalidCommand {
        /// Parse error detail.
        reason: String,
    },
    /// Spawning the configured token command failed.
    #[error("execute token command `{program}`: {source}")]
    CommandSpawn {
        /// Executable name (`argv[0]`).
        program: String,
        /// Underlying OS spawn error.
        #[source]
        source: io::Error,
    },
    /// The configured token command exited with a non-zero status.
    ///
    /// Raw stderr is neither stored nor formatted so secret-manager output
    /// never leaks into user-facing logs or debug formatting.
    #[error("token command `{program}` failed with status {status}")]
    CommandFailed {
        /// Executable name (`argv[0]`).
        program: String,
        /// Exit code, or `-1` if terminated by signal.
        status: i32,
    },
    /// The configured token command succeeded but produced empty stdout.
    #[error("token command `{program}` returned empty output")]
    EmptyCommandOutput {
        /// Executable name (`argv[0]`).
        program: String,
    },
    /// Token contains characters invalid in an HTTP header value.
    #[error("resolved token contains invalid HTTP header characters")]
    InvalidHeader,
}

/// Resolves forge API tokens in strict precedence order:
///
/// 1. Explicit in-memory token.
/// 2. Configured environment variables in order (empty strings count as unset).
/// 3. Optional token command parsed via `shell-words` and executed directly
///    without a shell; the trimmed first line of stdout is returned.
///
/// Never invokes `gh`, `fnox`, 1Password, or an OS keychain implicitly.
#[derive(Clone, Builder)]
#[builder(derive(Debug))]
pub struct TokenResolver {
    /// Highest-precedence explicit token value.
    #[builder(into)]
    explicit: Option<String>,
    /// Environment variable names checked in order when `explicit` is unset.
    #[builder(default)]
    env_vars: Vec<String>,
    /// Optional command string parsed with `shell-words` and run directly.
    #[builder(into)]
    command: Option<String>,
    /// Host used to format a pre-filled token creation URL on missing token.
    #[builder(into)]
    token_url_host: Option<String>,
    /// Scopes query parameter included in the pre-filled creation URL.
    #[builder(default)]
    token_url_scopes: Vec<String>,
    /// Description query parameter included in the pre-filled creation URL.
    #[builder(into)]
    token_url_description: Option<String>,
}

impl fmt::Debug for TokenResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenResolver")
            .field("explicit", &self.explicit.as_ref().map(|_| "<redacted>"))
            .field("env_vars", &self.env_vars)
            .field("command", &self.command.as_ref().map(|_| "<configured>"))
            .field("token_url_host", &self.token_url_host)
            .field("token_url_scopes", &self.token_url_scopes)
            .field("token_url_description", &self.token_url_description)
            .finish()
    }
}

impl TokenResolver {
    /// Creates a resolver pinned to an explicit in-memory token, bypassing env
    /// vars and command execution.
    #[must_use]
    pub fn fixed(token: impl Into<String>) -> Self {
        Self::builder().explicit(token).build()
    }

    /// Creates a resolver that checks only the listed environment variables.
    #[must_use]
    pub fn env_only<I, S>(vars: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::builder()
            .env_vars(vars.into_iter().map(Into::into).collect())
            .build()
    }

    /// Creates a resolver with standard GitHub defaults (`GITHUB_TOKEN`, then
    /// `GH_TOKEN`) and a pre-filled GitHub classic token creation URL.
    #[must_use]
    pub fn github_defaults(
        host: impl Into<String>,
        scopes: impl IntoIterator<Item = impl Into<String>>,
        description: impl Into<String>,
    ) -> Self {
        Self::builder()
            .env_vars(vec!["GITHUB_TOKEN".to_owned(), "GH_TOKEN".to_owned()])
            .token_url_host(host)
            .token_url_scopes(scopes.into_iter().map(Into::into).collect())
            .token_url_description(description)
            .build()
    }

    /// Resolves a token from explicit value or configured environment variables
    /// only, without executing any token command or consulting a cache.
    #[must_use]
    pub fn resolve_env(&self) -> Option<Token> {
        self.resolve_env_with(|key| env::var(key).ok())
    }

    /// Resolves a token from explicit value or caller-supplied environment
    /// lookup only, without executing any token command or consulting a cache.
    #[must_use]
    pub fn resolve_env_with<F>(&self, lookup_env: F) -> Option<Token>
    where
        F: Fn(&str) -> Option<String>,
    {
        self.explicit
            .as_deref()
            .and_then(Token::from_non_blank)
            .or_else(|| {
                self.env_vars
                    .iter()
                    .find_map(|var| lookup_env(var).as_deref().and_then(Token::from_non_blank))
            })
    }

    /// Returns the trimmed token command when configured, or `None` when unset
    /// or blank.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        self.command.as_deref().and_then(StrExt::non_blank)
    }

    /// Builds the missing-token [`AuthError`] describing the configured
    /// environment variables and pre-filled creation URL.
    #[must_use]
    pub fn missing_token_error(&self) -> AuthError {
        let creation_url = self.github_creation_url();
        let env_hint = if self.env_vars.is_empty() {
            "an authentication token".to_owned()
        } else {
            self.env_vars.join(" or ")
        };
        let message = creation_url.as_ref().map_or_else(
            || format!("missing forge authentication token; set {env_hint}"),
            |url| {
                format!("missing forge authentication token; set {env_hint} (create one at {url})")
            },
        );
        AuthError::MissingToken {
            message,
            creation_url,
        }
    }

    /// Resolves a token using process environment variables and direct command
    /// execution.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`] if no source yields a token or the configured
    /// token command fails.
    pub fn resolve(&self) -> Result<Token, AuthError> {
        self.resolve_with_env(|key| env::var(key).ok())
    }

    /// Resolves a token using a caller-supplied environment lookup function
    /// (ideal for deterministic unit tests without mutating process env).
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`] if no source yields a token or the configured
    /// token command fails.
    pub fn resolve_with_env<F>(&self, lookup_env: F) -> Result<Token, AuthError>
    where
        F: Fn(&str) -> Option<String>,
    {
        self.resolve_with_command(lookup_env, run_token_command)
    }

    /// Resolves a token by checking explicit and environment sources first,
    /// delegating to `run_command` only when those are absent and a command is
    /// configured.
    ///
    /// Callers can pair this with `ctl_core::cache::Cache` so command execution
    /// is cached independently from environment lookup.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`] when no source produces a token or `run_command`
    /// fails.
    pub fn resolve_with_command<E, R>(
        &self,
        lookup_env: E,
        run_command: R,
    ) -> Result<Token, AuthError>
    where
        E: Fn(&str) -> Option<String>,
        R: FnOnce(&str) -> Result<Token, AuthError>,
    {
        match (self.resolve_env_with(lookup_env), self.command()) {
            (Some(token), _) => Ok(token),
            (None, Some(cmd)) => run_command(cmd),
            (None, None) => Err(self.missing_token_error()),
        }
    }

    /// Formats the pre-filled GitHub classic token creation URL when a host is
    /// configured.
    #[must_use]
    pub fn github_creation_url(&self) -> Option<String> {
        let host = self.token_url_host.as_deref().and_then(StrExt::non_blank)?;
        let scopes = self.token_url_scopes.join(",");
        let mut query_parts = Vec::new();
        if !scopes.is_empty() {
            query_parts.push(format!("scopes={}", percent_encode_query(&scopes)));
        }
        if let Some(desc) = self
            .token_url_description
            .as_deref()
            .and_then(StrExt::non_blank)
        {
            query_parts.push(format!("description={}", percent_encode_query(desc)));
        }
        if query_parts.is_empty() {
            Some(format!("https://{host}/settings/tokens/new"))
        } else {
            Some(format!(
                "https://{host}/settings/tokens/new?{}",
                query_parts.join("&")
            ))
        }
    }
}

/// Executes a token command parsed via `shell-words` directly without a shell
/// and returns the trimmed first line of stdout as a redacted [`Token`].
///
/// # Errors
///
/// Returns [`AuthError::InvalidCommand`] on malformed syntax or empty command,
/// [`AuthError::CommandSpawn`] if spawning fails, [`AuthError::CommandFailed`]
/// on non-zero exit (without capturing stderr), or
/// [`AuthError::EmptyCommandOutput`] when stdout is empty.
pub fn run_token_command(command: &str) -> Result<Token, AuthError> {
    let words = shell_words::split(command).map_err(|err| AuthError::InvalidCommand {
        reason: err.to_string(),
    })?;
    let Some((program, args)) = words.split_first() else {
        return Err(AuthError::InvalidCommand {
            reason: "token command is empty".to_owned(),
        });
    };
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|source| AuthError::CommandSpawn {
            program: program.clone(),
            source,
        })?;
    if !output.status.success() {
        return Err(AuthError::CommandFailed {
            program: program.clone(),
            status: output.status.code().unwrap_or(-1),
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().next().map_or("", str::trim);
    if first_line.is_empty() {
        return Err(AuthError::EmptyCommandOutput {
            program: program.clone(),
        });
    }
    Ok(Token::new(first_line))
}

/// Percent-encodes query values while preserving unreserved characters and
/// commas (used in GitHub's `scopes=repo,workflow` parameter).
fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b',');
        if keep {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
