//! Parameterized `rstest` + `insta` integration tests covering remote/repo
//! parsing, IPv6 normalization, credential redaction, incremental packs with
//! `have` closure and annotated tags, all `Lease` modes, and Smart HTTP
//! protocol errors.

use ctl_git::{
    RemoteError, RepoError, discover, head_oid, normalize_host, parse_remote, parse_slug,
    redact_userinfo, remote_url,
};
use rstest::rstest;

use super::common::{empty_temp_dir, init_unborn_repo};

#[rstest]
#[case::trailing_dot_and_case("SSH.GITHUB.COM.", "ssh.github.com")]
#[case::bracketed_ipv6_with_port("[::1]:8080", "::1")]
#[case::bare_ipv6_loopback("::1", "::1")]
#[case::host_with_port("GitHub.com:443", "github.com")]
fn normalize_host_handles_ipv6_ports_and_trailing_dots(#[case] raw: &str, #[case] expected: &str) {
    assert_eq!(normalize_host(raw), expected);
}

#[rstest]
#[case::http_with_port(
    "http://git.example.test:8080/acme/app/",
    "git.example.test",
    "acme/app",
    "https://git.example.test/acme/app.git"
)]
#[case::scp_without_git_suffix(
    "git@git.example.test:acme/app",
    "git.example.test",
    "acme/app",
    "https://git.example.test/acme/app.git"
)]
#[case::scp_with_at_in_repo_name(
    "git@git.example.test:acme/app@v2.git",
    "git.example.test",
    "acme/app@v2",
    "https://git.example.test/acme/app@v2.git"
)]
#[case::ssh_with_port(
    "ssh://git@git.example.test:2222/acme/app.git",
    "git.example.test",
    "acme/app",
    "https://git.example.test/acme/app.git"
)]
fn parse_remote_accepts_supported_url_forms(
    #[case] raw: &str,
    #[case] expected_host: &str,
    #[case] expected_slug: &str,
    #[case] expected_https: &str,
) {
    let parsed = parse_remote(raw).expect("valid remote");
    assert_eq!(parsed.host, expected_host);
    assert_eq!(parsed.slug(), expected_slug);
    assert_eq!(parsed.https_url(), expected_https);
}

#[rstest]
#[case::blank("   ", "unsupported Git remote URL ``")]
#[case::ftp_scheme(
    "ftp://git.example.test/acme/app",
    "unsupported Git remote URL `ftp://git.example.test/acme/app`"
)]
#[case::missing_repo_segment(
    "https://git.example.test/only-owner",
    "repository slug must be `owner/name`, got `https://git.example.test/only-owner`"
)]
#[case::slash_in_password_redacted_on_invalid_slug(
    "https://u:p/ss@git.example.test/acme/app",
    "repository slug must be `owner/name`, got `https://git.example.test/acme/app`"
)]
#[case::scp_secret_redacted_on_invalid_slug(
    "user:secret@git.example.test:only-owner",
    "repository slug must be `owner/name`, got `git.example.test:only-owner`"
)]
#[case::missing_host("https:///acme/app", "Git remote URL `https:///acme/app` has no host")]
#[case::missing_path(
    "https://git.example.test",
    "Git remote URL `https://git.example.test` has no repository path"
)]
fn parse_remote_rejects_invalid_inputs(#[case] raw: &str, #[case] expected_msg: &str) {
    let err = parse_remote(raw).expect_err("invalid remote");
    assert_eq!(err.to_string(), expected_msg);
}

#[rstest]
#[case::single_segment("invalid-slug")]
#[case::too_many_segments("a/b/c")]
fn parse_slug_rejects_malformed_slugs(#[case] raw: &str) {
    assert!(matches!(
        parse_slug(raw),
        Err(RemoteError::InvalidSlug { input: _ })
    ));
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
fn redact_userinfo_strips_credentials_without_corrupting_urls(
    #[case] raw: &str,
    #[case] expected: &str,
) {
    assert_eq!(redact_userinfo(raw), expected);
}

#[test]
fn repo_discovery_and_missing_remote_or_unborn_head_errors() {
    let empty_dir = empty_temp_dir();
    assert!(matches!(
        discover(empty_dir.path()),
        Err(RepoError::Discover { path: _, source: _ })
    ));

    let (_unborn_dir, repo) = init_unborn_repo();
    assert!(matches!(
        remote_url(&repo, "missing"),
        Err(RepoError::RemoteNotFound { name: _, source: _ })
    ));
    assert!(matches!(
        head_oid(&repo),
        Err(RepoError::HeadCommit { source: _ })
    ));
}

#[cfg(feature = "push")]
mod push_edge_cases {
    use ctl_git::push::{
        AllowedHosts, HttpAuth, Lease, PushError, PushOutcome, PushRequest, push_ref,
    };
    use insta::assert_snapshot;
    use rstest::rstest;
    use tokio::task::spawn_blocking;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::super::common::init_two_commit_and_tag_repo;

    fn pkt(payload: &[u8]) -> Vec<u8> {
        let len = payload.len() + 4;
        let mut out = format!("{len:04x}").into_bytes();
        out.extend_from_slice(payload);
        out
    }

    fn info_refs_body(refs: &[(&str, &str)], caps: &str) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt(b"# service=git-receive-pack\n"));
        body.extend_from_slice(b"0000");
        if refs.is_empty() {
            let zero = "0".repeat(40);
            body.extend_from_slice(&pkt(
                format!("{zero} capabilities^{{}}\0{caps}\n").as_bytes()
            ));
        } else {
            for (idx, (oid, name)) in refs.iter().enumerate() {
                if idx == 0 {
                    body.extend_from_slice(&pkt(format!("{oid} {name}\0{caps}\n").as_bytes()));
                } else {
                    body.extend_from_slice(&pkt(format!("{oid} {name}\n").as_bytes()));
                }
            }
        }
        body.extend_from_slice(b"0000");
        body
    }

    fn sideband_report(band1_lines: &[&str], progress: Option<&str>) -> Vec<u8> {
        let mut inner = Vec::new();
        for line in band1_lines {
            inner.extend_from_slice(&pkt(line.as_bytes()));
        }
        inner.extend_from_slice(b"0000");

        let mut body = Vec::new();
        if let Some(msg) = progress {
            let mut band2 = vec![2u8];
            band2.extend_from_slice(msg.as_bytes());
            body.extend_from_slice(&pkt(&band2));
        }
        let mut band1 = vec![1u8];
        band1.extend_from_slice(&inner);
        body.extend_from_slice(&pkt(&band1));
        body.extend_from_slice(b"0000");
        body
    }

    #[test]
    fn http_auth_debug_redacts_secrets_and_validates_ipv6_hosts() {
        let basic = HttpAuth::basic("x-access-token", "ghp_secret_basic");
        assert_snapshot!(
            format!("{basic:?}"),
            @r#"Basic { username: "x-access-token", secret: "<redacted>" }"#
        );
        let bearer = HttpAuth::bearer("ghp_secret_bearer");
        assert_snapshot!(format!("{bearer:?}"), @r#"Bearer("<redacted>")"#);

        let hosts = AllowedHosts::new(["github.com", "::1"])
            .with_host("git.corp.example")
            .allow_insecure_loopback_http();
        let parsed = hosts
            .validate_url("https://git.corp.example/acme/app.git")
            .expect("extra host allowed");
        assert_eq!(parsed.host_str(), Some("git.corp.example"));
        let ipv6 = hosts
            .validate_url("http://[::1]:8080/acme/app.git")
            .expect("bare ::1 allowlist matches bracketed URL");
        assert_eq!(ipv6.host_str(), Some("[::1]"));

        assert!(matches!(
            hosts.validate_url("not a valid url"),
            Err(PushError::InvalidUrl { url: _, reason: _ })
        ));
        assert!(matches!(
            hosts.validate_url("mailto:test@example.com"),
            Err(PushError::InvalidUrl { url: _, reason: _ })
        ));

        let (_dir, repo, oid, _, _) = init_two_commit_and_tag_repo();
        let bad_auth = HttpAuth::bearer("bad\r\nnewline");
        let req = PushRequest::builder()
            .repo(&repo)
            .remote_url("https://github.com/acme/app.git")
            .ref_name("refs/heads/main")
            .new_oid(oid)
            .lease(Lease::Unconditional)
            .auth(&bad_auth)
            .allowed_hosts(&hosts)
            .build();
        assert!(matches!(push_ref(&req), Err(PushError::InvalidAuthHeader)));
    }

    #[tokio::test]
    async fn incremental_expect_oid_and_already_up_to_date_and_expect_absent() {
        let server = MockServer::start().await;
        let (dir, repo, first_oid, second_oid, tag_oid) = init_two_commit_and_tag_repo();
        drop(repo);
        let repo_path = dir.path().to_path_buf();
        let first_hex = first_oid.to_string();

        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .and(header("authorization", "Bearer ghp_bearer_tok"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(info_refs_body(
                &[(&first_hex, "refs/heads/main")],
                "report-status side-band-64k",
            )))
            .expect(3)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(sideband_report(
                &["unpack ok\n", "ok refs/heads/main\n"],
                Some("counting objects\n"),
            )))
            .expect(1)
            .mount(&server)
            .await;

        let uri = format!("{}/acme/app.git", server.uri());
        let uri_up = uri.clone();
        let uri_tag = uri.clone();

        let (updated, same, absent_err) = spawn_blocking(move || {
            let repo = ctl_git::discover(&repo_path).expect("discover");
            let auth = HttpAuth::bearer("ghp_bearer_tok");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri)
                .ref_name("refs/heads/main")
                .new_oid(second_oid)
                .lease(Lease::ExpectOid(first_oid))
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let updated = push_ref(&req).expect("incremental update");

            let req_same = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri_up)
                .ref_name("refs/heads/main")
                .new_oid(first_oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let same = push_ref(&req_same).expect("already up to date");

            let req_absent = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri_tag)
                .ref_name("refs/heads/main")
                .new_oid(tag_oid)
                .lease(Lease::ExpectAbsent)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let absent_err = push_ref(&req_absent).expect_err("expect absent must fail");
            (updated, same, absent_err)
        })
        .await
        .expect("join");

        assert_eq!(
            updated,
            PushOutcome::Updated {
                old_oid: first_oid,
                new_oid: second_oid,
            }
        );
        assert_eq!(same, PushOutcome::AlreadyUpToDate { oid: first_oid });
        assert!(matches!(
            absent_err,
            PushError::RemoteAdvanced {
                ref_name: _,
                expected: None,
                actual: Some(actual),
            } if actual == first_oid
        ));
    }

    #[tokio::test]
    async fn pushes_annotated_tag_and_handles_plain_report_status_rejections() {
        let server = MockServer::start().await;
        let (dir, repo, _first_oid, _second_oid, tag_oid) = init_two_commit_and_tag_repo();
        drop(repo);
        let repo_path = dir.path().to_path_buf();

        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .respond_with(
                ResponseTemplate::new(200).set_body_bytes(info_refs_body(&[], "report-status")),
            )
            .expect(2)
            .mount(&server)
            .await;

        let mut ng_body = Vec::new();
        ng_body.extend_from_slice(&pkt(b"unpack ok\n"));
        ng_body.extend_from_slice(&pkt(b"ng refs/tags/v1.0.0 protected tag\n"));
        ng_body.extend_from_slice(b"0000");

        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(ng_body))
            .expect(1)
            .mount(&server)
            .await;

        let uri = format!("{}/acme/app.git", server.uri());
        let uri2 = uri.clone();
        let (err_ng, err_missing_lease) = spawn_blocking(move || {
            let repo = ctl_git::discover(&repo_path).expect("discover");
            let auth = HttpAuth::basic("x-access-token", "ghp_tag_secret");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri)
                .ref_name("refs/tags/v1.0.0")
                .new_oid(tag_oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let ng = push_ref(&req).expect_err("ng ref update must fail");

            let req_expect = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri2)
                .ref_name("refs/tags/v1.0.0")
                .new_oid(tag_oid)
                .lease(Lease::ExpectOid(tag_oid))
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            let missing_lease = push_ref(&req_expect).expect_err("missing ref fails ExpectOid");
            (ng, missing_lease)
        })
        .await
        .expect("join");

        assert_snapshot!(
            err_ng.to_string(),
            @"git push rejected by remote: refs/tags/v1.0.0 protected tag"
        );
        assert!(matches!(
            err_missing_lease,
            PushError::RemoteAdvanced {
                ref_name: _,
                expected: Some(exp),
                actual: None,
            } if exp == tag_oid
        ));
    }

    #[tokio::test]
    async fn post_http_500_redacts_secrets() {
        let secret = "ghp_post_error_secret";
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/acme/app.git/info/refs"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(info_refs_body(&[], "report-status side-band-64k")),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/acme/app.git/git-receive-pack"))
            .respond_with(
                ResponseTemplate::new(500).set_body_string(format!("server boom {secret}")),
            )
            .mount(&server)
            .await;

        let uri = format!("{}/acme/app.git", server.uri());
        let err = spawn_blocking(move || {
            let (_dir, repo, oid, _, _) = init_two_commit_and_tag_repo();
            let auth = HttpAuth::basic("x-access-token", secret);
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&uri)
                .ref_name("refs/heads/main")
                .new_oid(oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("HTTP 500 must fail")
        })
        .await
        .expect("join");
        assert_snapshot!(
            err.to_string(),
            @"git push POST git-receive-pack failed with HTTP 500: server boom <redacted>"
        );
    }

    #[derive(Clone, Copy)]
    enum ProtocolCase {
        BadHeader,
        BadRemoteOid,
        UnpackNgWithProgress,
        MissingRefOk,
        UnknownSideband,
        MissingReportStatusWithDirtyUrl,
    }

    #[rstest]
    #[case::bad_header(
        ProtocolCase::BadHeader,
        "git push protocol error: unexpected git-receive-pack header:"
    )]
    #[case::bad_remote_oid(
        ProtocolCase::BadRemoteOid,
        r#"git push protocol error: invalid remote oid "not-hex" for refs/heads/main:"#
    )]
    #[case::unpack_ng_with_progress(
        ProtocolCase::UnpackNgWithProgress,
        "git push rejected by remote: unpack failed: bad-pack (remote: hook hint)"
    )]
    #[case::missing_ref_ok(
        ProtocolCase::MissingRefOk,
        "git push rejected by remote: remote did not confirm update of refs/heads/main"
    )]
    #[case::unknown_sideband(
        ProtocolCase::UnknownSideband,
        "git push protocol error: unknown side-band channel 9"
    )]
    #[case::missing_report_status(
        ProtocolCase::MissingReportStatusWithDirtyUrl,
        "git push protocol error: remote does not advertise `report-status`; cannot verify push"
    )]
    #[tokio::test]
    async fn protocol_errors_are_rejected_cleanly(
        #[case] case: ProtocolCase,
        #[case] expected_prefix: &str,
    ) {
        let (dir, repo, first_oid, second_oid, _) = init_two_commit_and_tag_repo();
        drop(repo);
        let repo_path = dir.path().to_path_buf();
        let first_hex = first_oid.to_string();
        let second_hex = second_oid.to_string();
        let server = MockServer::start().await;

        match case {
            ProtocolCase::BadHeader => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(
                        ResponseTemplate::new(200)
                            .set_body_bytes(pkt(b"# service=git-upload-pack\n")),
                    )
                    .mount(&server)
                    .await;
            }
            ProtocolCase::BadRemoteOid => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(info_refs_body(
                        &[("not-hex", "refs/heads/main")],
                        "report-status side-band-64k",
                    )))
                    .mount(&server)
                    .await;
            }
            ProtocolCase::UnpackNgWithProgress => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(info_refs_body(
                        &[(&first_hex, "refs/heads/other"), (&second_hex, ".have")],
                        "report-status side-band-64k",
                    )))
                    .mount(&server)
                    .await;
                Mock::given(method("POST"))
                    .and(path("/acme/app.git/git-receive-pack"))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(sideband_report(
                        &["unpack bad-pack\n"],
                        Some("hook hint\n"),
                    )))
                    .mount(&server)
                    .await;
            }
            ProtocolCase::MissingRefOk => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(
                        ResponseTemplate::new(200)
                            .set_body_bytes(info_refs_body(&[], "report-status side-band-64k")),
                    )
                    .mount(&server)
                    .await;
                Mock::given(method("POST"))
                    .and(path("/acme/app.git/git-receive-pack"))
                    .respond_with(
                        ResponseTemplate::new(200).set_body_bytes(sideband_report(
                            &["unpack ok\n", "notice extra\n"],
                            None,
                        )),
                    )
                    .mount(&server)
                    .await;
            }
            ProtocolCase::UnknownSideband => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(
                        ResponseTemplate::new(200)
                            .set_body_bytes(info_refs_body(&[], "report-status side-band-64k")),
                    )
                    .mount(&server)
                    .await;
                let mut bad_band = pkt(&[9u8, b'x']);
                bad_band.extend_from_slice(b"0000");
                Mock::given(method("POST"))
                    .and(path("/acme/app.git/git-receive-pack"))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(bad_band))
                    .mount(&server)
                    .await;
            }
            ProtocolCase::MissingReportStatusWithDirtyUrl => {
                Mock::given(method("GET"))
                    .and(path("/acme/app.git/info/refs"))
                    .respond_with(
                        ResponseTemplate::new(200)
                            .set_body_bytes(info_refs_body(&[], "side-band-64k")),
                    )
                    .mount(&server)
                    .await;
            }
        }

        let remote_url = if matches!(case, ProtocolCase::MissingReportStatusWithDirtyUrl) {
            format!(
                "{}/acme/app.git?foo=1#frag",
                server.uri().replacen("http://", "http://u:p@", 1)
            )
        } else {
            format!("{}/acme/app.git", server.uri())
        };

        let err = spawn_blocking(move || {
            let repo = ctl_git::discover(&repo_path).expect("discover");
            let auth = HttpAuth::bearer("ghp_proto_secret");
            let hosts = AllowedHosts::new(["127.0.0.1"]).allow_insecure_loopback_http();
            let req = PushRequest::builder()
                .repo(&repo)
                .remote_url(&remote_url)
                .ref_name("refs/heads/main")
                .new_oid(first_oid)
                .lease(Lease::Unconditional)
                .auth(&auth)
                .allowed_hosts(&hosts)
                .build();
            push_ref(&req).expect_err("protocol error must fail")
        })
        .await
        .expect("join");

        let rendered = err.to_string();
        if matches!(case, ProtocolCase::BadHeader | ProtocolCase::BadRemoteOid) {
            assert!(
                rendered.starts_with(expected_prefix),
                "unexpected protocol message: {rendered}"
            );
        } else {
            assert_eq!(rendered, expected_prefix);
        }
    }
}

#[cfg(feature = "push")]
#[test]
fn allowed_hosts_with_url_permits_https_and_loopback_only() {
    use ctl_git::{AllowedHosts, PushError};
    use insta::assert_snapshot;

    let hosts = AllowedHosts::new(["github.com"])
        .with_url("https://ghe.example.com/acme/demo.git")
        .with_url("http://127.0.0.1:4242/acme/demo.git")
        .with_url("http://evil.example.com/acme/demo.git")
        .with_url("not a url");

    let ghe = hosts
        .validate_url("https://ghe.example.com/acme/demo.git")
        .expect("https enterprise host must be allowed");
    assert_eq!(ghe.host_str(), Some("ghe.example.com"));

    let loopback = hosts
        .validate_url("http://127.0.0.1:4242/acme/demo.git")
        .expect("loopback http host must be allowed");
    assert_eq!(loopback.host_str(), Some("127.0.0.1"));

    let err = hosts
        .validate_url("http://evil.example.com/acme/demo.git")
        .expect_err("non-loopback cleartext host must stay rejected");
    assert!(
        matches!(err, PushError::InsecureScheme { url: _ }),
        "{err:?}"
    );

    let advanced = PushError::RemoteAdvanced {
        ref_name: "refs/heads/main".into(),
        expected: None,
        actual: None,
    };
    assert_snapshot!(
        advanced.to_string(),
        @"remote ref `refs/heads/main` changed before push (expected <absent>, found <absent>)"
    );
}
