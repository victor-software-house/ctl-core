//! Platform socket-activated service installation, removal, and unit rendering
//! for [`super::unixd`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;
use unixd::os::private::remove_if_present;
#[cfg(target_os = "macos")]
use unixd::service::ServiceStatus;
use unixd::service::{self, InstallError, Service};

use super::unixd::{McpDaemonConfig, McpTransportError};
use crate::document::{Document, Fields};
use crate::view::Present;

/// Platform service mechanism used by [`install_service`] and
/// [`uninstall_service`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceMechanism {
    /// macOS `SMAppService.agent(plistName:)` bundled inside a signed `.app`.
    BundledSmAppService,
    /// macOS per-user `~/Library/LaunchAgents/<label>.plist`.
    LaunchAgent,
    /// Linux `systemd --user` socket and service units.
    SystemdUser,
}

impl ServiceMechanism {
    /// Short human-readable label for presentation output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BundledSmAppService => "sm_app_service",
            Self::LaunchAgent => "launchd",
            Self::SystemdUser => "systemd-user",
        }
    }
}

/// Structured result reported by [`install_service`] and `<cli> mcp install`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct McpServiceInstall {
    /// Service label or bundled plist identifier.
    pub label: String,
    /// Resolved MCP Unix domain socket path.
    pub socket_path: PathBuf,
    /// Logical named socket adopted by `<cli> mcp serve`.
    pub socket_name: String,
    /// Platform service manager mechanism used.
    pub mechanism: ServiceMechanism,
    /// Registration status (`"installed"`, `"enabled"`, or
    /// `"requires_approval"`).
    pub status: String,
}

impl Present for McpServiceInstall {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("label", self.label.clone())
                .row("mechanism", self.mechanism.as_str())
                .row("status", self.status.clone())
                .row("socket_name", self.socket_name.clone())
                .row("socket_path", self.socket_path.display().to_string()),
        )
    }
}

/// Structured result reported by [`uninstall_service`] and
/// `<cli> mcp uninstall`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct McpServiceUninstall {
    /// Service label or bundled plist identifier.
    pub label: String,
    /// Resolved MCP Unix domain socket path that was cleaned up.
    pub socket_path: PathBuf,
    /// Platform service manager mechanism used.
    pub mechanism: ServiceMechanism,
}

impl Present for McpServiceUninstall {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("label", self.label.clone())
                .row("mechanism", self.mechanism.as_str())
                .row("socket_path", self.socket_path.display().to_string()),
        )
    }
}

/// Install the platform socket-activated service pointing at
/// `<program> mcp serve`.
///
/// On macOS, when [`McpDaemonConfig::bundled_plist_name`] is configured, this
/// registers the bundled agent inside the signed `.app` via
/// `SMAppService.agent(plistName:)`; otherwise it installs a per-user
/// `LaunchAgent` plist (macOS) or `systemd --user` unit set (Linux).
///
/// # Errors
///
/// Returns [`McpTransportError::ApprovalRequired`] when macOS Login Items
/// approval is required, or [`McpTransportError::Service`] on unit install
/// failure.
pub fn install_service(
    bin: &str,
    program: &Path,
    config: &McpDaemonConfig,
) -> Result<McpServiceInstall, McpTransportError> {
    let socket_path = config.resolve_socket_path(bin);
    #[cfg(target_os = "macos")]
    if let Some(plist_name) = config.bundled_plist_name() {
        let status = service::register_bundled_agent(plist_name)?;
        if status == ServiceStatus::RequiresApproval {
            return Err(McpTransportError::ApprovalRequired {
                label: plist_name.to_owned(),
            });
        }
        return Ok(McpServiceInstall {
            label: plist_name.to_owned(),
            socket_path,
            socket_name: config.socket_name().to_owned(),
            mechanism: ServiceMechanism::BundledSmAppService,
            status: bundled_status_label(status).to_owned(),
        });
    }

    let svc = config.service(bin);
    let options = config.resolved_install_options(bin);
    let args = service_exec_args();
    service::install(&svc, program, &args, &options).map_err(map_install_error)?;
    Ok(McpServiceInstall {
        label: svc.label(),
        socket_path,
        socket_name: config.socket_name().to_owned(),
        mechanism: default_platform_mechanism(),
        status: "installed".to_owned(),
    })
}

/// Uninstall the platform socket-activated MCP service and remove any leftover
/// socket file. Succeeds if already uninstalled.
///
/// # Errors
///
/// Returns [`McpTransportError::Service`] or [`McpTransportError::Io`] if
/// unregistering or removing files fails.
pub fn uninstall_service(
    bin: &str,
    config: &McpDaemonConfig,
) -> Result<McpServiceUninstall, McpTransportError> {
    let socket_path = config.resolve_socket_path(bin);
    #[cfg(target_os = "macos")]
    if let Some(plist_name) = config.bundled_plist_name() {
        service::unregister_bundled_agent(plist_name)?;
        let _ = remove_if_present(&socket_path);
        return Ok(McpServiceUninstall {
            label: plist_name.to_owned(),
            socket_path,
            mechanism: ServiceMechanism::BundledSmAppService,
        });
    }

    let svc = config.service(bin);
    service::uninstall(&svc)?;
    remove_if_present(&socket_path).map_err(|source| McpTransportError::Io {
        context: "removing MCP socket",
        source,
    })?;
    Ok(McpServiceUninstall {
        label: svc.label(),
        socket_path,
        mechanism: default_platform_mechanism(),
    })
}

/// Render the Linux `systemd --user` socket units and service unit for
/// inspection or testing without touching `systemctl`.
///
/// # Errors
///
/// Returns [`McpTransportError::Service`] if rendering the units fails.
#[cfg(target_os = "linux")]
#[cfg_attr(docsrs, doc(cfg(target_os = "linux")))]
pub fn render_systemd_unit_set(
    bin: &str,
    program: &Path,
    config: &McpDaemonConfig,
) -> Result<(Vec<(String, String)>, String), McpTransportError> {
    let svc = config.service(bin);
    let primary = render_primary_socket(&svc, bin, config);
    let options = config.resolved_install_options(bin);
    let args = service_exec_args();
    Ok(service::render_systemd_unit_set(
        &svc, &primary, program, &args, &options,
    )?)
}

/// Render the macOS `LaunchAgent` XML property list for inspection or testing
/// without invoking `launchctl`.
///
/// # Errors
///
/// Returns [`McpTransportError::Service`] if encoding the property list fails.
#[cfg(target_os = "macos")]
#[cfg_attr(docsrs, doc(cfg(target_os = "macos")))]
pub fn render_launchd_plist(
    bin: &str,
    program: &Path,
    config: &McpDaemonConfig,
) -> Result<String, McpTransportError> {
    let svc = config.service(bin);
    let primary = render_primary_socket(&svc, bin, config);
    let options = config.resolved_install_options(bin);
    let args = service_exec_args();
    Ok(service::render_launchd_plist(
        &svc, &primary, program, &args, &options,
    )?)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn render_primary_socket(svc: &Service, bin: &str, config: &McpDaemonConfig) -> PathBuf {
    let mcp_socket = config.resolve_socket_path(bin);
    svc.socket_path().unwrap_or_else(|_| {
        mcp_socket.parent().map_or_else(
            || PathBuf::from(format!("{}.sock", svc.label())),
            |dir| dir.join(format!("{}.sock", svc.label())),
        )
    })
}

fn service_exec_args() -> [OsString; 2] {
    [OsString::from("mcp"), OsString::from("serve")]
}

const fn default_platform_mechanism() -> ServiceMechanism {
    if cfg!(target_os = "macos") {
        ServiceMechanism::LaunchAgent
    } else {
        ServiceMechanism::SystemdUser
    }
}

#[cfg(target_os = "macos")]
const fn bundled_status_label(status: ServiceStatus) -> &'static str {
    match status {
        ServiceStatus::Enabled => "enabled",
        ServiceStatus::RequiresApproval => "requires_approval",
        ServiceStatus::NotRegistered => "not_registered",
        ServiceStatus::NotFound => "not_found",
        _ => "unavailable",
    }
}

fn map_install_error(error: InstallError) -> McpTransportError {
    if let InstallError::ApprovalRequired { label } = error {
        McpTransportError::ApprovalRequired { label }
    } else {
        McpTransportError::Service(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_mechanism_labels_and_default_platform_match_target_os() {
        assert_eq!(
            ServiceMechanism::BundledSmAppService.as_str(),
            "sm_app_service"
        );
        assert_eq!(ServiceMechanism::LaunchAgent.as_str(), "launchd");
        assert_eq!(ServiceMechanism::SystemdUser.as_str(), "systemd-user");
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
}
