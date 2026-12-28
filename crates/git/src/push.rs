//! Pure-Rust Git Smart HTTP v1 `git-receive-pack` push client
//! (`gitprotocol-http(5)` and `gitprotocol-pack(5)`).

mod pack;
mod pkt;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bok::Builder;
use gix::ObjectId;
use reqwest::{
    StatusCode, Url,
    blocking::Client,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue, USER_AGENT},
    redirect::Policy,
};
use thiserror::Error;

use self::pkt::{PktLine, encode_pkt_line, parse_pkt_lines};
use crate::remote::{normalize_host, redact_userinfo};

/// Default per-request timeout for Smart HTTP push operations (5 minutes).
const DEFAULT_PUSH_TIMEOUT: Duration = Duration::from_secs(300);

fn default_user_agent() -> String {
    format!("ctl-git/{}", env!("CARGO_PKG_VERSION"))
}

/// HTTP authentication credentials for Smart HTTP `git-receive-pack`.
#[derive(Clone, PartialEq, Eq)]
pub enum HttpAuth {
    /// HTTP Basic authentication (`username:secret`), such as GitHub's
    /// `x-access-token:<token>`.
    Basic {
        /// Basic auth username.
        username: String,
        /// Basic auth password or token.
        secret: String,
    },
    /// HTTP Bearer token (`Authorization: Bearer <secret>`).
    Bearer(String),
}

impl HttpAuth {
    /// Constructs HTTP Basic credentials.
    #[must_use]
    pub fn basic(username: impl Into<String>, secret: impl Into<String>) -> Self {
        Self::Basic {
            username: username.into(),
            secret: secret.into(),
        }
    }

    /// Constructs HTTP Bearer credentials.
    #[must_use]
    pub fn bearer(secret: impl Into<String>) -> Self {
        Self::Bearer(secret.into())
    }

    fn secret(&self) -> &str {
        match self {
            Self::Basic {
                secret,
                username: _,
            }
            | Self::Bearer(secret) => secret.as_str(),
        }
    }

    fn authorization_header(&self) -> Result<HeaderValue, PushError> {
        let raw = match self {
            Self::Basic { username, secret } => {
                let encoded = STANDARD.encode(format!("{username}:{secret}"));
                format!("Basic {encoded}")
            }
            Self::Bearer(secret) => format!("Bearer {secret}"),
        };
        #[expect(
            clippy::map_err_ignore,
            reason = "do not retain InvalidHeaderValue source that could reference secret bytes"
        )]
        let mut header = HeaderValue::from_str(&raw).map_err(|_| PushError::InvalidAuthHeader)?;
        header.set_sensitive(true);
        Ok(header)
    }
}

impl fmt::Debug for HttpAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Basic {
                username,
                secret: _,
            } => f
                .debug_struct("Basic")
                .field("username", username)
                .field("secret", &"<redacted>")
                .finish(),
            Self::Bearer(_) => f.debug_tuple("Bearer").field(&"<redacted>").finish(),
        }
    }
}

/// Host allowlist and scheme policy enforced before ref discovery or attaching
/// credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedHosts {
    hosts: BTreeSet<String>,
    allow_loopback_http: bool,
}

impl AllowedHosts {
    /// Creates an allowlist from normalized hostnames. Plain `http://` is
    /// rejected unless [`Self::allow_insecure_loopback_http`] is enabled.
    #[must_use]
    pub fn new<I, S>(hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let normalized = hosts
            .into_iter()
            .map(|host| normalize_host(host.as_ref()))
            .filter(|host| !host.is_empty())
            .collect();
        Self {
            hosts: normalized,
            allow_loopback_http: false,
        }
    }

    /// Adds another allowed hostname.
    #[must_use]
    pub fn with_host(mut self, host: impl AsRef<str>) -> Self {
        let normalized = normalize_host(host.as_ref());
        if !normalized.is_empty() {
            self.hosts.insert(normalized);
        }
        self
    }

    /// Adds the host of `url` when it uses `https://`, or enables loopback
    /// `http://` when `url` points at a loopback address (`127.0.0.1`,
    /// `localhost`, `::1`). Non-loopback cleartext or unparsable URLs are
    /// ignored so [`Self::validate_url`] continues to reject them.
    #[must_use]
    pub fn with_url(self, url: &str) -> Self {
        let Some((parsed, host)) = Url::parse(url.trim()).ok().and_then(|parsed| {
            let host = normalize_host(parsed.host_str()?);
            (!host.is_empty()).then_some((parsed, host))
        }) else {
            return self;
        };
        match parsed.scheme() {
            "https" => self.with_host(&host),
            "http" if is_loopback_host(&host) => {
                self.with_host(&host).allow_insecure_loopback_http()
            }
            _ => self,
        }
    }

    /// Explicitly opts into plain `http://` for loopback hosts (`127.0.0.1`,
    /// `localhost`, `::1`) in local test harnesses. Non-loopback `http://`
    /// URLs remain rejected.
    #[must_use]
    pub const fn allow_insecure_loopback_http(mut self) -> Self {
        self.allow_loopback_http = true;
        self
    }

    /// Validates that `url` uses an permitted scheme (`https`, or `http` on
    /// loopback when explicitly enabled) and targets an allowlisted host.
    ///
    /// # Errors
    ///
    /// Returns [`PushError::InvalidUrl`], [`PushError::InsecureScheme`], or
    /// [`PushError::HostNotAllowed`] before any network I/O occurs.
    pub fn validate_url(&self, url: &str) -> Result<Url, PushError> {
        let redacted = redact_userinfo(url.trim());
        let parsed = Url::parse(url.trim()).map_err(|err| PushError::InvalidUrl {
            url: redacted.clone(),
            reason: err.to_string(),
        })?;
        let Some(raw_host) = parsed.host_str() else {
            return Err(PushError::InvalidUrl {
                url: redacted,
                reason: "URL has no host".to_owned(),
            });
        };
        let host = normalize_host(raw_host);
        match parsed.scheme() {
            "https" => {}
            "http" if self.allow_loopback_http && is_loopback_host(&host) => {}
            _ => return Err(PushError::InsecureScheme { url: redacted }),
        }
        if !self.hosts.contains(&host) {
            return Err(PushError::HostNotAllowed { host });
        }
        Ok(parsed)
    }
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// Exact compare-and-swap precondition on the remote ref before uploading a
/// packfile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lease {
    /// Push against whatever OID the server advertises (or null OID when
    /// absent).
    Unconditional,
    /// Require the remote ref to be absent; abort before upload if it exists.
    ExpectAbsent,
    /// Require the remote ref to match the given OID exactly; abort before
    /// upload if absent or at another OID.
    ExpectOid(ObjectId),
}

/// Result of a completed Smart HTTP push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    /// The remote ref was created or moved from `old_oid` to `new_oid`.
    Updated {
        /// Previous remote OID (null OID when the ref was newly created).
        old_oid: ObjectId,
        /// New remote OID.
        new_oid: ObjectId,
    },
    /// The remote ref already pointed at `oid`; no packfile was uploaded.
    AlreadyUpToDate {
        /// Matching OID already on the remote.
        oid: ObjectId,
    },
}

/// Parameters for [`push_ref`].
#[derive(Debug, Builder)]
pub struct PushRequest<'a> {
    /// Local `gix` repository holding `new_oid` and its objects.
    pub repo: &'a gix::Repository,
    /// Remote repository Smart HTTP base URL (for example
    /// `https://github.com/owner/repo.git`).
    pub remote_url: &'a str,
    /// Full Git ref name (for example `refs/heads/downstream`).
    pub ref_name: &'a str,
    /// Target commit object ID to push.
    pub new_oid: ObjectId,
    /// Exact ref lease checked against ref discovery and sent as `old_oid`.
    pub lease: Lease,
    /// HTTP authentication header credentials.
    pub auth: &'a HttpAuth,
    /// Caller-supplied host allowlist and HTTPS scheme policy.
    pub allowed_hosts: &'a AllowedHosts,
    /// HTTP `User-Agent` and `agent=` capability value.
    #[bok(default = default_user_agent())]
    pub user_agent: String,
    /// Per-request timeout.
    #[bok(default = DEFAULT_PUSH_TIMEOUT)]
    pub timeout: Duration,
}

/// Failures returned by [`push_ref`].
#[derive(Debug, Error)]
pub enum PushError {
    /// Remote URL could not be parsed or lacked a host.
    #[error("invalid Git remote URL `{url}`: {reason}")]
    InvalidUrl {
        /// Redacted remote URL.
        url: String,
        /// Parse error description.
        reason: String,
    },
    /// Remote URL used a disallowed or cleartext scheme.
    #[error("refusing insecure or unsupported Git push URL `{url}` (HTTPS required)")]
    InsecureScheme {
        /// Redacted remote URL.
        url: String,
    },
    /// Remote host is not present in the caller's [`AllowedHosts`].
    #[error("refusing Git push to host `{host}` outside the allowed host list")]
    HostNotAllowed {
        /// Normalized host that was rejected.
        host: String,
    },
    /// Authentication header contained characters invalid in HTTP headers.
    #[error("authentication credentials contain invalid HTTP header characters")]
    InvalidAuthHeader,
    /// Advertised remote ref did not match the caller's [`Lease`].
    #[error(
        "remote ref `{ref_name}` changed before push (expected {}, found {})",
        format_opt_oid(*expected),
        format_opt_oid(*actual)
    )]
    RemoteAdvanced {
        /// Ref name whose lease failed.
        ref_name: String,
        /// Expected OID (`None` for [`Lease::ExpectAbsent`]).
        expected: Option<ObjectId>,
        /// Advertised OID (`None` when the ref was absent).
        actual: Option<ObjectId>,
    },
    /// Building the blocking HTTP client failed.
    #[error("build HTTP client for git push: {source}")]
    HttpClient {
        /// Underlying `reqwest` client builder error.
        #[source]
        source: reqwest::Error,
    },
    /// HTTP request or response I/O failed (URL stripped).
    #[error("git push HTTP transport failed during {phase}: {source}")]
    Transport {
        /// Protocol step (`info/refs` or `git-receive-pack`).
        phase: &'static str,
        /// URL-stripped `reqwest` error.
        #[source]
        source: reqwest::Error,
    },
    /// Server returned a non-200 HTTP status (body redacted).
    #[error("git push {phase} failed with HTTP {status}: {body}")]
    HttpStatus {
        /// Protocol step (`info/refs` or `git-receive-pack`).
        phase: &'static str,
        /// HTTP status code.
        status: u16,
        /// Secret-redacted response body.
        body: String,
    },
    /// Smart HTTP pkt-line or sideband framing error (redacted).
    #[error("git push protocol error: {message}")]
    Protocol {
        /// Diagnostic message.
        message: String,
    },
    /// Local object walk or PACK v2 encoding failed.
    #[error("git push pack construction failed: {message}")]
    Pack {
        /// Diagnostic message.
        message: String,
    },
    /// Remote server reported unpack failure, band-3 error, or `ng` ref
    /// rejection (redacted).
    #[error("git push rejected by remote: {message}")]
    RemoteRejected {
        /// Secret-redacted rejection detail.
        message: String,
    },
}

fn format_opt_oid(oid: Option<ObjectId>) -> String {
    oid.map_or_else(|| "<absent>".to_owned(), |id| id.to_string())
}

/// Pushes `request.new_oid` to `request.ref_name` over Git Smart HTTP v1
/// (`git-receive-pack`) with exact lease verification, redirect blocking,
/// HTTPS and host allowlist enforcement, and secret redaction.
///
/// # Errors
///
/// Returns [`PushError`] when URL/host validation fails, the remote ref
/// violates `request.lease`, pack creation fails, HTTP transport fails, or the
/// remote rejects the push.
pub fn push_ref(request: &PushRequest<'_>) -> Result<PushOutcome, PushError> {
    let mut base_url = request.allowed_hosts.validate_url(request.remote_url)?;
    base_url.set_query(None);
    base_url.set_fragment(None);
    let _ = base_url.set_username("");
    let _ = base_url.set_password(None);
    let base_owned = base_url.as_str().trim_end_matches('/').to_owned();
    let base = base_owned.as_str();
    let auth_header = request.auth.authorization_header()?;
    let secret = request.auth.secret();

    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(request.timeout)
        .build()
        .map_err(|source| PushError::HttpClient { source })?;

    let advertisement = discover_refs(&client, base, &auth_header, &request.user_agent, secret)?;
    let null_oid = ObjectId::null(request.repo.object_hash());
    let actual_oid = advertisement
        .refs
        .get(request.ref_name)
        .copied()
        .filter(|oid| !oid.is_null());
    let old_oid = resolve_lease(request.lease, request.ref_name, actual_oid, null_oid)?;

    if old_oid == request.new_oid {
        return Ok(PushOutcome::AlreadyUpToDate {
            oid: request.new_oid,
        });
    }

    let sideband = negotiate_receive_sideband(&advertisement)?;
    let objects =
        pack::collect_push_objects(request.repo, request.new_oid, &advertisement.have_oids)?;
    let pack_bytes = pack::encode_pack_v2(&objects, request.repo.object_hash())?;

    let caps = ReceiveCaps {
        report_status: true,
        sideband,
    };
    let body = build_receive_pack_body(
        old_oid,
        request.new_oid,
        request.ref_name,
        caps,
        &request.user_agent,
        &pack_bytes,
    )?;

    send_receive_pack(&client, base, auth_header, request, body, caps.sideband)?;

    Ok(PushOutcome::Updated {
        old_oid,
        new_oid: request.new_oid,
    })
}

fn negotiate_receive_sideband(advertisement: &RefAdvertisement) -> Result<Sideband, PushError> {
    if !advertisement.capabilities.contains("report-status") {
        return Err(PushError::Protocol {
            message: "remote does not advertise `report-status`; cannot verify push".to_owned(),
        });
    }
    Ok(if advertisement.capabilities.contains("side-band-64k") {
        Sideband::Enabled
    } else {
        Sideband::Disabled
    })
}

fn send_receive_pack(
    client: &Client,
    base: &str,
    auth: HeaderValue,
    request: &PushRequest<'_>,
    body: Vec<u8>,
    sideband: Sideband,
) -> Result<(), PushError> {
    let secret = request.auth.secret();
    let receive_url = format!("{base}/git-receive-pack");
    let response = client
        .post(&receive_url)
        .header(AUTHORIZATION, auth)
        .header(USER_AGENT, &request.user_agent)
        .header(CONTENT_TYPE, "application/x-git-receive-pack-request")
        .header(ACCEPT, "application/x-git-receive-pack-result")
        .body(body)
        .send()
        .map_err(|err| PushError::Transport {
            phase: "POST git-receive-pack",
            source: err.without_url(),
        })?;

    let status = response.status();
    let bytes = response.bytes().map_err(|err| PushError::Transport {
        phase: "read git-receive-pack response",
        source: err.without_url(),
    })?;
    if status != StatusCode::OK {
        return Err(PushError::HttpStatus {
            phase: "POST git-receive-pack",
            status: status.as_u16(),
            body: sanitize_error_body(&bytes, secret),
        });
    }

    parse_receive_status(&bytes, request.ref_name, sideband, secret)
}

fn resolve_lease(
    lease: Lease,
    ref_name: &str,
    actual_oid: Option<ObjectId>,
    null_oid: ObjectId,
) -> Result<ObjectId, PushError> {
    match lease {
        Lease::Unconditional => Ok(actual_oid.unwrap_or(null_oid)),
        Lease::ExpectAbsent => {
            if let Some(found) = actual_oid {
                return Err(PushError::RemoteAdvanced {
                    ref_name: ref_name.to_owned(),
                    expected: None,
                    actual: Some(found),
                });
            }
            Ok(null_oid)
        }
        Lease::ExpectOid(expected) => {
            if actual_oid != Some(expected) {
                return Err(PushError::RemoteAdvanced {
                    ref_name: ref_name.to_owned(),
                    expected: Some(expected),
                    actual: actual_oid,
                });
            }
            Ok(expected)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sideband {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Copy)]
struct ReceiveCaps {
    report_status: bool,
    sideband: Sideband,
}

#[derive(Debug)]
struct RefAdvertisement {
    refs: BTreeMap<String, ObjectId>,
    have_oids: BTreeSet<ObjectId>,
    capabilities: BTreeSet<String>,
}

fn discover_refs(
    client: &Client,
    base: &str,
    auth: &HeaderValue,
    user_agent: &str,
    secret: &str,
) -> Result<RefAdvertisement, PushError> {
    let info_url = format!("{base}/info/refs?service=git-receive-pack");
    let response = client
        .get(&info_url)
        .header(AUTHORIZATION, auth.clone())
        .header(USER_AGENT, user_agent)
        .send()
        .map_err(|err| PushError::Transport {
            phase: "GET info/refs",
            source: err.without_url(),
        })?;

    let status = response.status();
    let bytes = response.bytes().map_err(|err| PushError::Transport {
        phase: "read info/refs response",
        source: err.without_url(),
    })?;
    if status != StatusCode::OK {
        return Err(PushError::HttpStatus {
            phase: "GET info/refs",
            status: status.as_u16(),
            body: sanitize_error_body(&bytes, secret),
        });
    }
    parse_ref_advertisement(&bytes, secret)
}

fn parse_ref_advertisement(body: &[u8], secret: &str) -> Result<RefAdvertisement, PushError> {
    let packets = parse_pkt_lines(body, secret)?;
    let mut iter = packets.into_iter().peekable();

    match iter.next() {
        Some(PktLine::Payload(line))
            if line.strip_suffix(b"\n").unwrap_or(&line) == b"# service=git-receive-pack" => {}
        other => {
            return Err(PushError::Protocol {
                message: sanitize_text(
                    &format!("unexpected git-receive-pack header: {other:?}"),
                    secret,
                ),
            });
        }
    }
    if matches!(iter.peek(), Some(PktLine::Flush)) {
        let _ = iter.next();
    }

    let mut refs = BTreeMap::new();
    let mut have_oids = BTreeSet::new();
    let mut capabilities = BTreeSet::new();
    let mut first_ref_line = true;

    for packet in iter {
        let PktLine::Payload(raw) = packet else {
            break;
        };
        let line = raw.strip_suffix(b"\n").unwrap_or(&raw);
        let (head, caps_bytes) = if first_ref_line {
            first_ref_line = false;
            line.iter()
                .position(|&byte| byte == 0)
                .and_then(|nul| line.split_at_checked(nul))
                .map_or((line, None), |(head, tail)| {
                    (head, tail.split_first().map(|(_, rest)| rest))
                })
        } else {
            (line, None)
        };
        if let Some(caps_raw) = caps_bytes {
            let caps_str = String::from_utf8_lossy(caps_raw);
            for cap in caps_str.split_whitespace() {
                capabilities.insert(cap.to_owned());
            }
        }
        let head_str = String::from_utf8_lossy(head);
        let Some((hex_oid, ref_name)) = head_str.split_once(' ') else {
            continue;
        };
        if ref_name == "capabilities^{}" {
            continue;
        }
        let oid = ObjectId::from_hex(hex_oid.as_bytes()).map_err(|err| PushError::Protocol {
            message: sanitize_text(
                &format!("invalid remote oid {hex_oid:?} for {ref_name}: {err}"),
                secret,
            ),
        })?;
        if !oid.is_null() {
            have_oids.insert(oid);
        }
        if ref_name != ".have" {
            refs.insert(ref_name.to_owned(), oid);
        }
    }

    Ok(RefAdvertisement {
        refs,
        have_oids,
        capabilities,
    })
}

fn build_receive_pack_body(
    old_oid: ObjectId,
    new_oid: ObjectId,
    ref_name: &str,
    receive_caps: ReceiveCaps,
    user_agent: &str,
    pack_bytes: &[u8],
) -> Result<Vec<u8>, PushError> {
    let mut caps = Vec::new();
    if receive_caps.report_status {
        caps.push("report-status".to_owned());
    }
    if receive_caps.sideband == Sideband::Enabled {
        caps.push("side-band-64k".to_owned());
    }
    caps.push(format!("agent={user_agent}"));
    let command = format!("{old_oid} {new_oid} {ref_name}\0{}\n", caps.join(" "));
    let mut body = Vec::with_capacity(command.len() + 8 + pack_bytes.len());
    encode_pkt_line(command.as_bytes(), &mut body)?;
    body.extend_from_slice(b"0000");
    body.extend_from_slice(pack_bytes);
    Ok(body)
}

fn parse_receive_status(
    body: &[u8],
    ref_name: &str,
    sideband: Sideband,
    secret: &str,
) -> Result<(), PushError> {
    let packets = parse_pkt_lines(body, secret)?;
    let mut status_stream = Vec::new();
    let mut remote_messages = Vec::new();

    if sideband == Sideband::Enabled {
        for packet in packets {
            let PktLine::Payload(frame) = packet else {
                continue;
            };
            let Some((&channel, payload)) = frame.split_first() else {
                continue;
            };
            match channel {
                1 => status_stream.extend_from_slice(payload),
                2 => {
                    let msg = sanitize_error_body(payload, secret);
                    if !msg.is_empty() {
                        remote_messages.push(msg);
                    }
                }
                3 => {
                    let err = sanitize_error_body(payload, secret);
                    return Err(PushError::RemoteRejected { message: err });
                }
                other => {
                    return Err(PushError::Protocol {
                        message: format!("unknown side-band channel {other}"),
                    });
                }
            }
        }
    } else {
        status_stream.extend_from_slice(body);
    }

    let inner = parse_pkt_lines(&status_stream, secret)?;
    let mut unpack_ok = false;
    let mut ref_ok = false;

    for packet in inner {
        let PktLine::Payload(raw) = packet else {
            continue;
        };
        let line = sanitize_error_body(raw.strip_suffix(b"\n").unwrap_or(&raw), secret);
        match line.split_once(' ') {
            Some(("unpack", "ok")) => unpack_ok = true,
            Some(("unpack", reason)) => {
                let extra = format_remote_messages(&remote_messages);
                return Err(PushError::RemoteRejected {
                    message: format!("unpack failed: {reason}{extra}"),
                });
            }
            Some(("ok", ok_ref)) if ok_ref == ref_name => ref_ok = true,
            Some(("ng", ng)) => {
                let extra = format_remote_messages(&remote_messages);
                return Err(PushError::RemoteRejected {
                    message: format!("{ng}{extra}"),
                });
            }
            _ => {}
        }
    }

    if !unpack_ok {
        return Err(PushError::RemoteRejected {
            message: format!(
                "remote did not report `unpack ok`{}",
                format_remote_messages(&remote_messages)
            ),
        });
    }
    if !ref_ok {
        return Err(PushError::RemoteRejected {
            message: format!(
                "remote did not confirm update of {ref_name}{}",
                format_remote_messages(&remote_messages)
            ),
        });
    }
    Ok(())
}

fn format_remote_messages(messages: &[String]) -> String {
    if messages.is_empty() {
        String::new()
    } else {
        format!(" (remote: {})", messages.join(" | "))
    }
}

fn sanitize_error_body(bytes: &[u8], secret: &str) -> String {
    let raw = String::from_utf8_lossy(bytes);
    sanitize_text(raw.trim(), secret)
}

pub(super) fn sanitize_text(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        text.to_owned()
    } else {
        text.replace(secret, "<redacted>")
    }
}
