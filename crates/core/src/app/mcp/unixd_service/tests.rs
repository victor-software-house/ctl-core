use insta::assert_snapshot;
use rstest::rstest;

use super::*;

#[rstest]
#[case::bundled_sm_app_service(
    ServiceMechanism::BundledSmAppService,
    "sm_app_service",
    r#""sm_app_service""#
)]
#[case::launch_agent(ServiceMechanism::LaunchAgent, "launchd", r#""launchd""#)]
#[case::systemd_user(ServiceMechanism::SystemdUser, "systemd-user", r#""systemd-user""#)]
fn service_mechanism_labels_and_json_match_canonical_wire_names(
    #[case] mechanism: ServiceMechanism,
    #[case] expected_label: &str,
    #[case] expected_json: &str,
) {
    assert_eq!(mechanism.as_str(), expected_label);
    let json = serde_json::to_string(&mechanism).expect("serialize ServiceMechanism");
    assert_eq!(json, expected_json);
}

#[rstest]
fn default_platform_mechanism_matches_target_os() {
    let expected = if cfg!(target_os = "macos") {
        ServiceMechanism::LaunchAgent
    } else {
        ServiceMechanism::SystemdUser
    };
    assert_eq!(default_platform_mechanism(), expected);
}

#[rstest]
fn install_and_uninstall_reports_present_expected_fields() {
    let installed = McpServiceInstall {
        label: "toy-mcp-v1".to_owned(),
        socket_path: PathBuf::from("/tmp/toy/toy-mcp.sock"),
        socket_name: "mcp".to_owned(),
        mechanism: ServiceMechanism::SystemdUser,
        status: "installed".to_owned(),
    };
    assert_snapshot!(
        installed.present().to_markdown(),
        @"
        | field | value |
        | --- | --- |
        | label | toy-mcp-v1 |
        | mechanism | systemd-user |
        | status | installed |
        | socket_name | mcp |
        | socket_path | /tmp/toy/toy-mcp.sock |
        "
    );

    let removed = McpServiceUninstall {
        label: "toy-mcp-v1".to_owned(),
        socket_path: PathBuf::from("/tmp/toy/toy-mcp.sock"),
        mechanism: ServiceMechanism::LaunchAgent,
    };
    assert_snapshot!(
        removed.present().to_markdown(),
        @"
        | field | value |
        | --- | --- |
        | label | toy-mcp-v1 |
        | mechanism | launchd |
        | socket_path | /tmp/toy/toy-mcp.sock |
        "
    );
}

#[rstest]
fn map_install_error_distinguishes_approval_required_from_service_errors() {
    let approval = map_install_error(InstallError::ApprovalRequired {
        label: "com.example.mcp".to_owned(),
    });
    assert!(
        matches!(approval, McpTransportError::ApprovalRequired { ref label } if label == "com.example.mcp"),
        "got {approval:?}"
    );

    let invalid = map_install_error(InstallError::InvalidUnitValue("Label".to_owned()));
    assert!(
        matches!(
            invalid,
            McpTransportError::Service(InstallError::InvalidUnitValue(_))
        ),
        "got {invalid:?}"
    );
}

#[rstest]
fn install_service_rejects_invalid_service_label_before_touching_host() {
    let config = McpDaemonConfig::builder()
        .runtime_dir("/tmp/ctl-core-unit")
        .service_name("invalid label with spaces")
        .build();
    let error = install_service("toy", Path::new("/usr/local/bin/toy"), &config)
        .expect_err("invalid unit label fails validation");
    assert!(
        matches!(error, McpTransportError::Service(_)),
        "expected Service error, got {error:?}"
    );
}
