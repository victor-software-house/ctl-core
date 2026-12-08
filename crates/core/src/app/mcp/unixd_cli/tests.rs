use std::io;
use std::path::Path;

use unixd::ActivationError;
use unixd::mcp::BridgeError;
use unixd::os::private::PathError;
use unixd::service::InstallError;

use super::*;
use crate::color::ColorMode;
use crate::format::JSON;

#[rstest::rstest]
#[case::approval_required(
    McpTransportError::ApprovalRequired {
        label: "com.example.mcp".to_owned(),
    },
    "approval_required",
)]
#[case::daemon_running(
    McpTransportError::DaemonAlreadyRunning {
        path: PathBuf::from("/tmp/a.sock"),
    },
    "daemon_running",
)]
#[case::socket_path_too_long(
    McpTransportError::SocketPathTooLong {
        path: PathBuf::from("/tmp/long.sock"),
        limit: 100,
    },
    "transport",
)]
#[case::unsafe_path(
    McpTransportError::UnsafePath {
        path: PathBuf::from("/tmp/bad"),
        source: PathError::UnsafePath,
    },
    "transport",
)]
#[case::activation(
    McpTransportError::Activation(ActivationError::NotActivated),
    "transport"
)]
#[case::bridge(
    McpTransportError::Bridge(BridgeError::Io(io::Error::from(io::ErrorKind::NotFound,))),
    "transport"
)]
#[case::service(
    McpTransportError::Service(InstallError::InvalidUnitValue("Label".to_owned())),
    "transport",
)]
#[case::io(
    McpTransportError::Io {
        context: "testing",
        source: io::Error::other("boom"),
    },
    "transport",
)]
fn transport_anyhow_assigns_structured_error_kinds_for_every_variant(
    #[case]
    #[by_ref]
    error: &McpTransportError,
    #[case] expected_kind: &str,
) {
    let wrapped = transport_anyhow(error);
    let found = CommandError::find(&wrapped).expect("wrapped error carries CommandError");
    assert_eq!(found.code_name(), Some(expected_kind));
}

#[test]
fn report_transport_error_returns_failure_exit_code() {
    let view = View::new(&JSON, ColorMode::Never);
    let code = report_transport_error(
        "toy",
        &view,
        &McpTransportError::DaemonAlreadyRunning {
            path: PathBuf::from("/tmp/toy-mcp.sock"),
        },
    );
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn path_and_install_overrides_apply_cli_flags() {
    let cmd = Command::new("install")
        .arg(socket_arg())
        .arg(runtime_dir_arg())
        .arg(bundled_plist_arg());
    let matches = cmd
        .try_get_matches_from([
            "install",
            "--socket",
            "/tmp/override.sock",
            "--runtime-dir",
            "/tmp/rt",
            "--bundled-plist",
            "com.example.bundled.plist",
        ])
        .expect("parse install flags");

    let config = apply_install_overrides(&McpDaemonConfig::new(), &matches);
    assert_eq!(config.socket_path(), Some(Path::new("/tmp/override.sock")));
    assert_eq!(config.runtime_dir(), Some(Path::new("/tmp/rt")));
    assert_eq!(
        config.bundled_plist_name(),
        Some("com.example.bundled.plist")
    );
}
