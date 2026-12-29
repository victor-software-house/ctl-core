use super::*;

#[test]
fn service_mechanism_labels_and_default_platform_match_target_os() {
    assert_eq!(
        ServiceMechanism::BundledSmAppService.as_str(),
        "sm_app_service"
    );
    assert_eq!(ServiceMechanism::LaunchAgent.as_str(), "launchd");
    assert_eq!(ServiceMechanism::SystemdUser.as_str(), "systemd-user");
    assert_eq!(
        serde_json::to_string(&ServiceMechanism::BundledSmAppService).unwrap(),
        r#""sm_app_service""#
    );
    assert_eq!(
        serde_json::to_string(&ServiceMechanism::LaunchAgent).unwrap(),
        r#""launchd""#
    );
    assert_eq!(
        serde_json::to_string(&ServiceMechanism::SystemdUser).unwrap(),
        r#""systemd-user""#
    );
    let expected = if cfg!(target_os = "macos") {
        ServiceMechanism::LaunchAgent
    } else {
        ServiceMechanism::SystemdUser
    };
    assert_eq!(default_platform_mechanism(), expected);
}

#[test]
fn install_and_uninstall_reports_present_expected_fields() {
    let installed = McpServiceInstall {
        label: "toy-mcp-v1".to_owned(),
        socket_path: PathBuf::from("/tmp/toy/toy-mcp.sock"),
        socket_name: "mcp".to_owned(),
        mechanism: ServiceMechanism::SystemdUser,
        status: "installed".to_owned(),
    };
    assert_eq!(
        installed.present(),
        Document::new().fields(
            Fields::new()
                .row("label", "toy-mcp-v1")
                .row("mechanism", "systemd-user")
                .row("status", "installed")
                .row("socket_name", "mcp")
                .row("socket_path", "/tmp/toy/toy-mcp.sock"),
        )
    );

    let removed = McpServiceUninstall {
        label: "toy-mcp-v1".to_owned(),
        socket_path: PathBuf::from("/tmp/toy/toy-mcp.sock"),
        mechanism: ServiceMechanism::LaunchAgent,
    };
    assert_eq!(
        removed.present(),
        Document::new().fields(
            Fields::new()
                .row("label", "toy-mcp-v1")
                .row("mechanism", "launchd")
                .row("socket_path", "/tmp/toy/toy-mcp.sock"),
        )
    );
}

#[test]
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

#[test]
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
