//! Integration tests for `ctl-git` repository inspection and Smart HTTP push.

mod common;
mod edge_cases;

use std::fs;
use std::path::Path;
use std::process::Command;

use ctl_git::{
    RemoteRepo, discover, head_oid, origin_url, parse_remote, parse_slug, redact_userinfo,
};
use tempfile::TempDir;

#[expect(
    clippy::expect_used,
    reason = "integration test fixture helper unwraps git and tempdir setup"
)]
fn init_temp_repo() -> (TempDir, gix::Repository, gix::ObjectId) {
    let dir = TempDir::new().expect("create tempdir");
    run_git(dir.path(), &["init", "-b", "main"]);
    run_git(dir.path(), &["config", "user.name", "Test User"]);
    run_git(dir.path(), &["config", "user.email", "test@example.test"]);
    run_git(
        dir.path(),
        &["remote", "add", "origin", "https://github.com/acme/app.git"],
    );
    fs::write(dir.path().join("README.md"), "hello world\n").expect("write README");
    run_git(dir.path(), &["add", "README.md"]);
    run_git(dir.path(), &["commit", "-m", "initial commit"]);
    let repo = discover(dir.path()).expect("discover repo");
    let oid = head_oid(&repo).expect("read head oid");
    (dir, repo, oid)
}

#[expect(
    clippy::expect_used,
    reason = "integration test fixture helper unwraps git command spawn"
)]
fn run_git(cwd: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn parses_and_inspects_local_repo() {
    let (_dir, repo, oid) = init_temp_repo();
    assert!(!oid.is_null(), "HEAD commit OID should be non-null");
    assert_eq!(
        origin_url(&repo).expect("origin url"),
        "https://github.com/acme/app.git"
    );
    assert_eq!(
        parse_remote("https://github.com/victor-software-house/ctl-core.git").expect("https"),
        RemoteRepo {
            host: "github.com".to_owned(),
            owner: "victor-software-house".to_owned(),
            name: "ctl-core".to_owned(),
        }
    );
    assert_eq!(
        parse_remote("ssh://git@git.example.test:2222/acme/app.git").expect("parse ssh"),
        RemoteRepo {
            host: "git.example.test".to_owned(),
            owner: "acme".to_owned(),
            name: "app".to_owned(),
        }
    );
    assert_eq!(
        parse_remote("git@GitHub.com:acme/app.git").expect("scp"),
        RemoteRepo {
            host: "github.com".to_owned(),
            owner: "acme".to_owned(),
            name: "app".to_owned(),
        }
    );
    assert_eq!(
        parse_remote("https://user:secret@git.example.test:8443/acme/app").expect("https port"),
        RemoteRepo {
            host: "git.example.test".to_owned(),
            owner: "acme".to_owned(),
            name: "app".to_owned(),
        }
    );
    assert_eq!(
        parse_slug("acme/app.git").expect("slug").as_slug(),
        "acme/app"
    );
    assert_eq!(
        redact_userinfo("https://user:secret@git.example.test/acme/app.git"),
        "https://git.example.test/acme/app.git"
    );
    assert_eq!(
        redact_userinfo("git@github.com:acme/app.git"),
        "git@github.com:acme/app.git"
    );
}

#[cfg(feature = "push")]
mod push_tests {
    use std::fmt::Write as _;

    use ctl_git::{AllowedHosts, HttpAuth, Lease, PushError, PushOutcome, PushRequest, push_ref};
    use gix::ObjectId;
    use tokio::task::spawn_blocking;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn pkt(line: &[u8]) -> Vec<u8> {
        let len = line.len() + 4;
        let mut out = Vec::with_capacity(len);
        let mut header = String::new();
        let _ = write!(header, "{len:04x}");
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(line);
        out
    }

    fn info_refs_body(refs: &[(&str, &str)]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt(b"# service=git-receive-pack\n"));
        body.extend_from_slice(b"0000");
        if refs.is_empty() {
            let zero = "0".repeat(40);
            body.extend_from_slice(&pkt(format!(
                "{zero} capabilities^{{}}\0report-status side-band-64k\n"
            )
            .as_bytes()));
        } else {
            for (idx, (oid, name)) in refs.iter().enumerate() {
                if idx == 0 {
                    body.extend_from_slice(&pkt(format!(
                        "{oid} {name}\0report-status side-band-64k\n"
                    )
                    .as_bytes()));
                } else {
                    body.extend_from_slice(&pkt(format!("{oid} {name}\n").as_bytes()));
                }
            }
        }
        body.extend_from_slice(b"0000");
        body
    }

    fn sideband_ok_body(ref_name: &str) -> Vec<u8> {
        let mut status_inner = Vec::new();
        status_inner.extend_from_slice(&pkt(b"unpack ok\n"));
        status_inner.extend_from_slice(&pkt(format!("ok {ref_name}\n").as_bytes()));
        status_inner.extend_from_slice(b"0000");

        let mut frame = vec![1_u8];
        frame.extend_from_slice(&status_inner);
        let mut body = pkt(&frame);
        body.extend_from_slice(b"0000");
        body
    }

    fn sideband_band3_error(message: &str) -> Vec<u8> {
        let mut frame = vec![3_u8];
        frame.extend_from_slice(message.as_bytes());
        let mut body = pkt(&frame);
        body.extend_from_slice(b"0000");
        body
    }

    #[test]
    fn rejects_cleartext_http_and_unlisted_hosts_before_network() {
        let (_dir, repo, oid) = init_temp_repo();
        let auth = HttpAuth::basic("x-access-token", "tok-secret-1");
        let hosts = AllowedHosts::new(["github.com"]);

        let req_http = PushRequest::builder()
            .repo(&repo)
            .remote_url("http://github.com/acme/app.git")
            .ref_name("refs/heads/main")
            .new_oid(oid)
            .lease(Lease::Unconditional)
            .auth(&auth)
            .allowed_hosts(&hosts)
            .build();
        assert!(
            matches!(
                push_ref(&req_http),
                Err(PushError::InsecureScheme { url: _ })
            ),
            "plain HTTP must be rejected before ref discovery"
        );

        let req_unlisted = PushRequest::builder()
            .repo(&repo)
            .remote_url("https://attacker.example.test/acme/app.git")
            .ref_name("refs/heads/main")
            .new_oid(oid)
            .lease(Lease::Unconditional)
            .auth(&auth)
            .allowed_hosts(&hosts)
            .build();
        assert!(
            matches!(
                push_ref(&req_unlisted),
                Err(PushError::HostNotAllowed { host: _ })
            ),
            "unlisted host must be rejected before ref discovery"
        );
    }

    #[tokio::test]
    async fn expect_absent_creates_missing_ref_with_valid_pack_v2() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .and(query_param("service", "git-receive-pack"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(info_refs_body(&[])))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(sideband_ok_body("refs/heads/downstream")),
            )
            .expect(1)
            .mount(&server)
            .await;

        let uri = format!("{}/acme/app.git", server.uri());
        let outcome = spawn_blocking(move || {
            let (_dir, repo, oid) = init_temp_repo();
            let auth = HttpAuth::basic("x-access-token", "tok-secret-create");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri)
                .ref_name("refs/heads/downstream")
                .new_oid(oid)
                .lease(Lease::ExpectAbsent)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let res = push_ref(&req).expect("push_ref should succeed");
            (res, oid)
        })
        .await
        .expect("join");

        let (res, oid) = outcome;
        assert!(matches!(
            res,
            PushOutcome::Updated {
                old_oid: _,
                new_oid
            } if new_oid == oid
        ));

        let received = server.received_requests().await.expect("requests");
        let post = &received[1];
        let body = &post.body;
        let zero = "0".repeat(40);
        let expected_prefix = format!("{zero} {oid} refs/heads/downstream\0");
        assert!(
            body.windows(expected_prefix.len())
                .any(|w| w == expected_prefix.as_bytes()),
            "POST body must send null old_oid for ExpectAbsent"
        );
        assert!(
            body.windows(8).any(|w| w == b"PACK\0\0\0\x02"),
            "POST body must carry a PACK v2 stream"
        );
    }

    #[tokio::test]
    async fn expect_oid_mismatch_aborts_before_post() {
        let server = MockServer::start().await;
        let oid_a = "1111111111111111111111111111111111111111";
        let oid_b = "2222222222222222222222222222222222222222";

        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .and(query_param("service", "git-receive-pack"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(info_refs_body(&[(oid_b, "refs/heads/proposal")])),
            )
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;

        let uri = format!("{}/acme/app.git", server.uri());
        let err = spawn_blocking(move || {
            let (_dir, repo, oid) = init_temp_repo();
            let auth = HttpAuth::bearer("tok-lease");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let expected = ObjectId::from_hex(oid_a.as_bytes()).expect("oid_a");
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri)
                .ref_name("refs/heads/proposal")
                .new_oid(oid)
                .lease(Lease::ExpectOid(expected))
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("lease mismatch must fail")
        })
        .await
        .expect("join");

        let expected_oid = ObjectId::from_hex(oid_a.as_bytes()).expect("oid_a");
        let actual_oid = ObjectId::from_hex(oid_b.as_bytes()).expect("oid_b");
        assert!(
            matches!(
                err,
                PushError::RemoteAdvanced {
                    ref ref_name,
                    expected: Some(exp),
                    actual: Some(act),
                } if ref_name == "refs/heads/proposal" && exp == expected_oid && act == actual_oid
            ),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn redacts_secret_on_http_401_and_band3() {
        let secret = "ghp_ultra_sensitive_token_value";

        let server_401 = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .respond_with(
                ResponseTemplate::new(401).set_body_string(format!("denied token {secret}")),
            )
            .mount(&server_401)
            .await;

        let uri_401 = format!("{}/acme/app.git", server_401.uri());
        let err_401 = spawn_blocking(move || {
            let (_dir, repo, oid) = init_temp_repo();
            let auth = HttpAuth::basic("x-access-token", secret);
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri_401)
                .ref_name("refs/heads/main")
                .new_oid(oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("401 must fail")
        })
        .await
        .expect("join");
        assert_eq!(
            err_401.to_string(),
            "git push GET info/refs failed with HTTP 401: denied token <redacted>"
        );

        let server_b3 = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(info_refs_body(&[])))
            .mount(&server_b3)
            .await;
        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(sideband_band3_error(&format!("hook failed for {secret}"))),
            )
            .mount(&server_b3)
            .await;

        let uri_b3 = format!("{}/acme/app.git", server_b3.uri());
        let err_b3 = spawn_blocking(move || {
            let (_dir, repo, oid) = init_temp_repo();
            let auth = HttpAuth::basic("x-access-token", secret);
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri_b3)
                .ref_name("refs/heads/main")
                .new_oid(oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("band-3 error must fail")
        })
        .await
        .expect("join");
        assert_eq!(
            err_b3.to_string(),
            "git push rejected by remote: hook failed for <redacted>"
        );
    }

    #[tokio::test]
    async fn blocks_http_redirects_during_push() {
        let server_302 = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("Location", "https://evil.example/leak"),
            )
            .mount(&server_302)
            .await;

        let uri_302 = format!("{}/acme/app.git", server_302.uri());
        let err_302 = spawn_blocking(move || {
            let (_dir, repo, oid) = init_temp_repo();
            let auth = HttpAuth::basic("x-access-token", "ghp_redirect_secret");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri_302)
                .ref_name("refs/heads/main")
                .new_oid(oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("redirect must not be followed")
        })
        .await
        .expect("join");
        assert!(matches!(
            err_302,
            PushError::HttpStatus {
                phase: _,
                status: 302,
                body: _,
            }
        ));
    }
}
