//! Redirect-free `reqwest::Client` construction and retry/rate-limit helpers.

use std::time::Duration;

use bon::Builder;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use thiserror::Error;

/// Default per-request HTTP timeout (30 seconds).
pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Failures building or configuring a shared forge HTTP client.
#[derive(Debug, Error)]
pub enum HttpError {
    /// Underlying `reqwest::ClientBuilder::build` failure.
    #[error("build forge HTTP client: {source}")]
    ClientBuild {
        /// Underlying `reqwest` error.
        #[source]
        source: reqwest::Error,
    },
    /// Invalid HTTP header name or value.
    #[error("invalid HTTP header `{name}`")]
    InvalidHeader {
        /// Header name that failed validation.
        name: String,
    },
}

/// Builds a `reqwest::Client` with `redirect::Policy::none()`, `user_agent`,
/// `timeout`, and `default_headers`.
///
/// # Errors
///
/// Returns [`HttpError::ClientBuild`] if TLS or client initialization fails.
pub fn build_redirect_free_client(
    user_agent: &str,
    timeout: Duration,
    default_headers: HeaderMap,
) -> Result<Client, HttpError> {
    Client::builder()
        .redirect(Policy::none())
        .user_agent(user_agent)
        .timeout(timeout)
        .default_headers(default_headers)
        .build()
        .map_err(|source| HttpError::ClientBuild { source })
}

/// Helper to insert a plain (non-sensitive) static header into a [`HeaderMap`].
///
/// # Errors
///
/// Returns [`HttpError::InvalidHeader`] when `value` contains invalid bytes.
pub fn insert_header(
    headers: &mut HeaderMap,
    name: HeaderName,
    value: &str,
) -> Result<(), HttpError> {
    #[expect(
        clippy::map_err_ignore,
        reason = "InvalidHeaderValue carries no structured cause beyond invalid byte position"
    )]
    let header_value = HeaderValue::from_str(value).map_err(|_| HttpError::InvalidHeader {
        name: name.as_str().to_owned(),
    })?;
    let _ = headers.insert(name, header_value);
    Ok(())
}

/// Retry and rate-limit backoff configuration for idempotent forge API calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Builder)]
#[builder(derive(Debug))]
pub struct RetryPolicy {
    /// Maximum number of retries after an initial transient failure.
    #[builder(default = 3)]
    pub max_retries: u32,
    /// Initial backoff delay doubled on each attempt when no `Retry-After`
    /// header is present.
    #[builder(default = Duration::from_millis(250))]
    pub base_delay: Duration,
    /// Upper bound on any single retry sleep duration.
    #[builder(default = Duration::from_secs(30))]
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl RetryPolicy {
    /// Returns whether `status` is a transient retryable HTTP status
    /// (`429`, `502`, `503`, `504`).
    #[must_use]
    pub const fn is_retryable_status(status: StatusCode) -> bool {
        matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        )
    }

    /// Computes the delay before retry `attempt` (0-indexed), honoring a
    /// numeric `Retry-After` header in seconds when present.
    #[must_use]
    pub fn delay_for(&self, attempt: u32, headers: &HeaderMap) -> Option<Duration> {
        if attempt >= self.max_retries {
            return None;
        }
        if let Some(retry_after) = headers
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|text| text.trim().parse::<u64>().ok())
        {
            return Some(Duration::from_secs(retry_after).min(self.max_delay));
        }
        let shift = attempt.min(16);
        let factor = 1_u32.checked_shl(shift).unwrap_or(u32::MAX);
        let computed = self.base_delay.saturating_mul(factor);
        Some(computed.min(self.max_delay))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_policy_honors_retry_after_and_caps_delay() {
        let policy = RetryPolicy::builder()
            .max_retries(2)
            .base_delay(Duration::from_millis(100))
            .max_delay(Duration::from_secs(5))
            .build();
        let mut headers = HeaderMap::new();
        assert_eq!(
            policy.delay_for(0, &headers),
            Some(Duration::from_millis(100))
        );
        assert_eq!(
            policy.delay_for(1, &headers),
            Some(Duration::from_millis(200))
        );
        assert_eq!(policy.delay_for(2, &headers), None);

        let _ = headers.insert(RETRY_AFTER, HeaderValue::from_static("12"));
        assert_eq!(policy.delay_for(0, &headers), Some(Duration::from_secs(5)));
    }
}
