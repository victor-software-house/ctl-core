//! Single-daemon MCP transport over private `0600` Unix domain sockets backed
//! by [`unixd::mcp`] and [`unixd::service`].
//!
//! Ten concurrent stdio MCP clients share one idle-exiting daemon instead of
//! spawning ten in-process servers:
//!
//! - [`bridge_stdio`] forwards newline-delimited JSON-RPC frames on
//!   `stdin`/`stdout` to `<runtime-dir>/<tool>/<tool>-mcp.sock`, waking a
//!   socket-activated daemon on demand and exiting cleanly on `stdin` EOF
//!   without stopping the shared daemon.
//! - [`McpServer::serve_daemon`] adopts the named `mcp` listener from `launchd`
//!   or `systemd --user` (or binds a private `0600` socket under a verified
//!   kernel `flock` lock) and runs [`McpUdsServer`] with peer credential
//!   checks, memory-pressure reclamation, and idle exit.
//! - [`install_service`] and [`uninstall_service`] register or remove the
//!   platform socket-activated service (`SMAppService.agent` for signed macOS
//!   `.app` bundles, `LaunchAgent` plists, or `systemd --user` units).

use std::io::{self, BufRead, ErrorKind, Write};
use std::mem::DropGuard;
use std::os::fd::AsFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use bon::Builder;
use clap::{CommandFactory, Parser};
use serde_json::Value;
use thiserror::Error;
use unixd::mcp::{
    BridgeConfig, BridgeError, DEFAULT_BRIDGE_MAX_IN_FLIGHT, DEFAULT_SOCKET_SUFFIX, McpHandler,
    McpReply, McpRequestContext, McpServerConfig, McpUdsServer, SseEvent, run_stdio_bridge,
    stdio_bridge,
};
use unixd::os::events::{Event, EventKind, Interest, KernelSignal, Poller, Token};
use unixd::os::lock::{InstanceLock, LockError};
use unixd::os::private::{PathError, ensure_private_dir, remove_if_present};
use unixd::os::runtime::{MAX_SOCKET_PATH, RuntimeDir};
use unixd::os::socket::{SocketProbe, bind_private_socket, probe_socket};
use unixd::service::{self, DEFAULT_SOCKET_NAME, InstallError, InstallOptions, Service};
use unixd::{ActivationError, Protocol, Shutdown};

use super::McpServer;
#[cfg(target_os = "macos")]
pub use super::unixd_service::render_launchd_plist;
#[cfg(target_os = "linux")]
pub use super::unixd_service::render_systemd_unit_set;
pub use super::unixd_service::{
    McpServiceInstall, McpServiceUninstall, ServiceMechanism, install_service, uninstall_service,
};
use crate::view::Respond;

/// Default logical socket name adopted from `launchd`
/// (`launch_activate_socket`) or `systemd --user` (`LISTEN_FDNAMES`).
pub const DEFAULT_MCP_SOCKET_NAME: &str = "mcp";

/// Default connect timeout used by [`bridge_stdio`] when contacting the daemon
/// socket.
pub const DEFAULT_BRIDGE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

const SHUTDOWN_WAKE_TOKEN: Token = Token::new(1);

/// How [`McpServer::serve_daemon`] obtains its listening Unix socket.
///
/// Closed set: a daemon either adopts an activated service-manager descriptor
/// first or binds a managed socket directly.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ServeMode {
    /// Adopt the service-manager socket first (`launchd` / `systemd --user`)
    /// and fall back to binding a managed private socket when not
    /// socket-activated.
    #[default]
    Auto,
    /// Always bind a managed private `0600` socket under a verified kernel
    /// instance lock without consulting service-manager activation.
    Managed,
}

/// Configuration for the single-daemon MCP transport over `unixd`.
///
/// Construct with [`Self::new`] / [`Self::default`] for defaults or
/// [`Self::builder`] for typed compile-time-checked overrides.
#[derive(Clone, Debug, Eq, PartialEq, Builder)]
#[builder(derive(Debug))]
pub struct McpDaemonConfig {
    /// Explicit full Unix socket path instead of deriving
    /// `<runtime-dir>/<bin>/<bin>-mcp.sock`.
    #[builder(into)]
    socket_path: Option<PathBuf>,
    /// Explicit runtime root directory so the socket resolves to
    /// `<runtime_dir>/<bin>/<bin>-mcp.sock` (matching `unixd::mcp::McpRouter`).
    #[builder(into)]
    runtime_dir: Option<PathBuf>,
    /// Logical socket name used with `launch_activate_socket` and systemd
    /// `FileDescriptorName=` (defaults to [`DEFAULT_MCP_SOCKET_NAME`]).
    #[builder(into, default = String::from(DEFAULT_MCP_SOCKET_NAME))]
    socket_name: String,
    /// `unixd-service` name override (defaults to `<bin>-mcp`).
    #[builder(into)]
    service_name: Option<String>,
    /// Protocol version used in the `unixd-service` label.
    #[builder(default = Protocol::new(1))]
    protocol: Protocol,
    /// Underlying [`McpServerConfig`] controlling
    /// [`PeerPolicy`](unixd::PeerPolicy),
    /// [`HttpLimits`](unixd::mcp::HttpLimits), idle timeout, and session caps.
    #[builder(default = McpServerConfig::new())]
    server: McpServerConfig,
    /// Connect timeout used by [`bridge_stdio`] when contacting the daemon.
    #[builder(default = DEFAULT_BRIDGE_CONNECT_TIMEOUT)]
    bridge_connect_timeout: Duration,
    /// Maximum concurrent in-flight requests bridged per stdio session
    /// (values below `1` clamp to `1` in [`Self::bridge_config`]).
    #[builder(default = DEFAULT_BRIDGE_MAX_IN_FLIGHT)]
    bridge_max_in_flight: usize,
    /// `unixd-service` [`InstallOptions`] used by [`install_service`].
    #[builder(default = InstallOptions::new())]
    install_options: InstallOptions,
    /// Bundled agent plist name (`Contents/Library/LaunchAgents/<name>`) for
    /// macOS Developer ID signed `.app` bundles using
    /// `SMAppService.agent(plistName:)`.
    #[builder(into)]
    bundled_plist_name: Option<String>,
}

impl Default for McpDaemonConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl McpDaemonConfig {
    /// Defaults matching `unixd-mcp`'s `<runtime-dir>/<tool>/<tool>-mcp.sock`
    /// topology, logical socket name `"mcp"`,
    /// [`PeerPolicy::SameUid`](unixd::PeerPolicy::SameUid),
    /// and [`HttpLimits::default`](unixd::mcp::HttpLimits::default).
    #[must_use]
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// Explicit socket path override, if set.
    #[must_use]
    pub fn socket_path(&self) -> Option<&Path> {
        self.socket_path.as_deref()
    }

    /// Explicit runtime root override, if set.
    #[must_use]
    pub fn runtime_dir(&self) -> Option<&Path> {
        self.runtime_dir.as_deref()
    }

    /// Logical socket name adopted from the service manager.
    #[must_use]
    pub fn socket_name(&self) -> &str {
        &self.socket_name
    }

    /// Active [`McpServerConfig`].
    #[must_use]
    pub const fn server_config(&self) -> &McpServerConfig {
        &self.server
    }

    /// Active bundled macOS plist name, if configured.
    #[must_use]
    pub fn bundled_plist_name(&self) -> Option<&str> {
        self.bundled_plist_name.as_deref()
    }

    /// Resolve the MCP Unix socket path for `bin`:
    ///
    /// 1. [`Self::socket_path`] when set explicitly.
    /// 2. `<runtime_dir>/<bin>/<bin>-mcp.sock` when [`Self::runtime_dir`] is
    ///    set (matching [`unixd::mcp::McpRouter`]).
    /// 3. `<RuntimeDir::from_process(bin)>/<bin>-mcp.sock`, guaranteed safe
    ///    within the platform `sun_path` limit.
    #[must_use]
    pub fn resolve_socket_path(&self, bin: &str) -> PathBuf {
        if let Some(path) = &self.socket_path {
            return path.clone();
        }
        let socket_file = format!("{bin}{DEFAULT_SOCKET_SUFFIX}");
        if let Some(root) = &self.runtime_dir {
            return root.join(bin).join(socket_file);
        }
        RuntimeDir::from_process(bin).socket(&socket_file)
    }

    /// Build the [`Service`] identity used by [`install_service`] and
    /// [`uninstall_service`].
    #[must_use]
    pub fn service(&self, bin: &str) -> Service {
        let name = self
            .service_name
            .clone()
            .unwrap_or_else(|| format!("{bin}-mcp"));
        Service::new(name, self.protocol)
    }

    /// Build the [`BridgeConfig`] used by [`bridge_stdio`] and
    /// [`bridge_stdio_io`].
    #[must_use]
    pub fn bridge_config(&self, bin: &str) -> BridgeConfig {
        BridgeConfig::new(self.resolve_socket_path(bin))
            .with_limits(self.server.limits)
            .with_connect_timeout(self.bridge_connect_timeout)
            .with_max_in_flight(self.bridge_max_in_flight.max(1))
    }

    pub(super) fn resolved_install_options(&self, bin: &str) -> InstallOptions {
        let mut options = self.install_options.clone();
        let mcp_socket = self.resolve_socket_path(bin);
        if options.socket_name == self.socket_name {
            options.socket_name = if self.socket_name == DEFAULT_SOCKET_NAME {
                "primary".to_owned()
            } else {
                DEFAULT_SOCKET_NAME.to_owned()
            };
        }
        options
            .extra_sockets
            .insert(self.socket_name.clone(), mcp_socket);
        options
    }

    pub(super) fn override_socket_path(&mut self, path: PathBuf) {
        self.socket_path = Some(path);
    }

    pub(super) fn override_runtime_dir(&mut self, dir: PathBuf) {
        self.runtime_dir = Some(dir);
    }

    pub(super) const fn override_idle_timeout(&mut self, timeout: Duration) {
        self.server.limits.idle_timeout = timeout;
    }

    pub(super) fn override_bundled_plist_name(&mut self, plist_name: String) {
        self.bundled_plist_name = Some(plist_name);
    }
}

/// Failure returned by `unixd` MCP daemon, bridge, and service operations.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum McpTransportError {
    /// The resolved socket path exceeds the platform `sun_path` limit.
    #[error("socket path {} exceeds {limit} bytes", .path.display())]
    SocketPathTooLong {
        /// Path that exceeded the limit.
        path: PathBuf,
        /// Platform `sun_path` byte limit.
        limit: usize,
    },
    /// A socket or lock path failed private `0700` / `0600` user ownership
    /// checks.
    #[error("unsafe MCP path {}: {source}", .path.display())]
    UnsafePath {
        /// Path that failed validation.
        path: PathBuf,
        /// Underlying path validation failure.
        #[source]
        source: PathError,
    },
    /// Another daemon already holds the instance lock or live socket.
    #[error("MCP daemon is already running at {}", .path.display())]
    DaemonAlreadyRunning {
        /// Socket path owned by the active daemon.
        path: PathBuf,
    },
    /// Adopting a socket-activated listener failed.
    #[error("socket activation failed: {0}")]
    Activation(#[from] ActivationError),
    /// Bridging stdio JSON-RPC frames to the daemon socket failed.
    #[error("MCP stdio bridge failed: {0}")]
    Bridge(#[from] BridgeError),
    /// Installing, uninstalling, or rendering the platform service failed.
    #[error("MCP service operation failed: {0}")]
    Service(#[from] InstallError),
    /// macOS `SMAppService` requires user approval in System Settings → Login
    /// Items before the bundled agent can start.
    #[error("service `{label}` requires approval in macOS System Settings -> Login Items")]
    ApprovalRequired {
        /// Label or bundled plist identifier needing approval.
        label: String,
    },
    /// Underlying OS I/O error.
    #[error("{context}: {source}")]
    Io {
        /// Short operation context.
        context: &'static str,
        /// Underlying OS I/O error.
        #[source]
        source: io::Error,
    },
}

impl<C, F, T> McpHandler for McpServer<C, F, T>
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    fn handle_message(&self, message: &Value, _context: &McpRequestContext) -> McpReply {
        let outcome = Self::handle_message(self, message);
        if outcome.notifications.is_empty() {
            return outcome.response.map_or(McpReply::Accepted, McpReply::Json);
        }
        let mut events = Vec::with_capacity(
            outcome
                .notifications
                .len()
                .saturating_add(usize::from(outcome.response.is_some())),
        );
        for note in &outcome.notifications {
            if let Ok(event) = SseEvent::json(note) {
                events.push(event);
            }
        }
        if let Some(response) = &outcome.response {
            if let Ok(event) = SseEvent::json(response) {
                events.push(event);
            } else {
                return McpReply::Json(response.clone());
            }
        }
        McpReply::Sse(events)
    }
}

impl<C, F, T> McpServer<C, F, T>
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    /// Serve Streamable HTTP/1.1 + SSE MCP requests over an existing
    /// `UnixListener` until `shutdown` fires or the configured idle timeout
    /// elapses.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if configuring the listener or kernel event
    /// poller fails.
    pub fn serve_unixd(
        self,
        listener: &UnixListener,
        config: &McpServerConfig,
        shutdown: &Shutdown,
    ) -> io::Result<()> {
        McpUdsServer::new(self, config.clone()).serve(listener, shutdown)
    }

    /// Serve Streamable HTTP/1.1 + SSE MCP requests using socket activation
    /// ([`ServeMode::Auto`]) or a managed private `0600` Unix socket
    /// ([`ServeMode::Managed`]) until `shutdown` fires or idle timeout elapses.
    ///
    /// # Errors
    ///
    /// Returns [`McpTransportError`] if socket activation, private directory
    /// or lock acquisition, socket binding, or the server loop fails.
    pub fn serve_daemon(
        self,
        config: &McpDaemonConfig,
        mode: ServeMode,
        shutdown: &Shutdown,
    ) -> Result<(), McpTransportError> {
        if mode == ServeMode::Auto {
            match service::adopt_named_listeners(&[config.socket_name()]) {
                Ok(mut listeners) => {
                    if let Some(activated) = listeners.pop() {
                        return self
                            .serve_unixd(&activated.listener, config.server_config(), shutdown)
                            .map_err(|source| McpTransportError::Io {
                                context: "serving activated MCP socket",
                                source,
                            });
                    }
                }
                Err(source) => {
                    if !matches!(source, ActivationError::NotActivated) {
                        return Err(McpTransportError::Activation(source));
                    }
                }
            }
        }

        let socket_path = config.resolve_socket_path(&self.bin);
        if socket_path.as_os_str().len() > MAX_SOCKET_PATH {
            return Err(McpTransportError::SocketPathTooLong {
                path: socket_path,
                limit: MAX_SOCKET_PATH,
            });
        }
        let Some(parent) = socket_path.parent() else {
            return Err(McpTransportError::Io {
                context: "resolving MCP socket parent directory",
                source: io::Error::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "socket path {} has no parent directory",
                        socket_path.display()
                    ),
                ),
            });
        };
        ensure_private_dir(parent).map_err(|source| McpTransportError::UnsafePath {
            path: parent.to_path_buf(),
            source,
        })?;

        let lock_path = parent.join(format!("{}-mcp.lock", self.bin));
        let _lock = InstanceLock::try_acquire(&lock_path)
            .map_err(|error| map_lock_error(error, &socket_path, &lock_path))?;

        match probe_socket(&socket_path).map_err(|source| McpTransportError::UnsafePath {
            path: socket_path.clone(),
            source,
        })? {
            SocketProbe::Live => {
                return Err(McpTransportError::DaemonAlreadyRunning { path: socket_path });
            }
            SocketProbe::Stale => {
                remove_if_present(&socket_path).map_err(|source| McpTransportError::Io {
                    context: "removing stale MCP socket",
                    source,
                })?;
            }
            SocketProbe::Absent => {}
        }

        let listener =
            bind_private_socket(&socket_path).map_err(|source| McpTransportError::UnsafePath {
                path: socket_path.clone(),
                source,
            })?;
        let _cleanup = DropGuard::new(socket_path, |path| {
            let _ = remove_if_present(&path);
        });

        self.serve_unixd(&listener, config.server_config(), shutdown)
            .map_err(|source| McpTransportError::Io {
                context: "serving managed MCP socket",
                source,
            })
    }

    /// Run [`Self::serve_daemon`] until `SIGINT`, `SIGTERM`, or idle timeout.
    ///
    /// Signal handling uses `unixd`'s kernel `kqueue` (`EVFILT_SIGNAL`) on
    /// macOS and `signalfd(2)` on Linux. Signals are registered on the calling
    /// thread before spawning the daemon thread so every worker thread inherits
    /// the blocked signal mask on Linux (and process-wide `SIG_IGN` is active
    /// on macOS) before serving begins.
    ///
    /// # Errors
    ///
    /// Returns [`McpTransportError`] if signal registration or serving fails.
    pub fn serve_daemon_until_signal(
        self,
        config: &McpDaemonConfig,
        mode: ServeMode,
    ) -> Result<(), McpTransportError> {
        let shutdown = Shutdown::new();
        let (wake_read, wake_write) =
            UnixStream::pair().map_err(|source| McpTransportError::Io {
                context: "creating MCP signal wakeup pipe",
                source,
            })?;
        wake_read
            .set_nonblocking(true)
            .and_then(|()| wake_write.set_nonblocking(true))
            .map_err(|source| McpTransportError::Io {
                context: "configuring MCP signal wakeup pipe",
                source,
            })?;
        let mut poller =
            setup_signal_poller(&wake_read).map_err(|source| McpTransportError::Io {
                context: "watching termination signals",
                source,
            })?;
        let _wake_guard = shutdown.register_pipe(wake_write);

        thread::scope(|scope| {
            let server_shutdown = shutdown.clone();
            let server_handle = thread::Builder::new()
                .name("ctl-mcp-server".to_owned())
                .spawn_scoped(scope, move || {
                    let _signal_done = DropGuard::new(server_shutdown.clone(), |flag| {
                        flag.request();
                    });
                    self.serve_daemon(config, mode, &server_shutdown)
                })
                .map_err(|source| McpTransportError::Io {
                    context: "spawning MCP daemon server thread",
                    source,
                })?;

            let mut events: Vec<Event> = Vec::with_capacity(4);
            while !shutdown.is_requested() {
                events.clear();
                if poller.wait(&mut events, None).is_err() {
                    shutdown.request();
                    break;
                }
                for event in &events {
                    if event.token == SHUTDOWN_WAKE_TOKEN
                        || matches!(event.kind, EventKind::Signal(_))
                    {
                        shutdown.request();
                        break;
                    }
                }
            }

            server_handle.join().unwrap_or_else(|_| {
                Err(McpTransportError::Io {
                    context: "joining MCP daemon server thread",
                    source: io::Error::other("MCP daemon server thread panicked"),
                })
            })
        })
    }
}

/// Run the stateless stdio-to-UDS MCP bridge over process `stdin` and `stdout`
/// targeting `config.resolve_socket_path(bin)`.
///
/// Exits cleanly when `stdin` reaches EOF without terminating the shared
/// daemon.
///
/// # Errors
///
/// Returns [`McpTransportError::Bridge`] if reading `stdin`, connecting to the
/// daemon, or framing HTTP/SSE responses fails.
pub fn bridge_stdio(bin: &str, config: &McpDaemonConfig) -> Result<(), McpTransportError> {
    let bridge = config.bridge_config(bin);
    Ok(stdio_bridge(&bridge)?)
}

/// Run the stateless stdio-to-UDS MCP bridge over arbitrary `reader` and
/// `writer` streams (for deterministic tests and embedded callers).
///
/// # Errors
///
/// Returns [`McpTransportError::Bridge`] if reading, writing, connecting, or
/// HTTP/SSE framing fails.
pub fn bridge_stdio_io<R: BufRead, W: Write + Send + 'static>(
    bin: &str,
    config: &McpDaemonConfig,
    reader: R,
    writer: W,
) -> Result<(), McpTransportError> {
    let bridge = config.bridge_config(bin);
    Ok(run_stdio_bridge(&bridge, reader, writer)?)
}

fn map_lock_error(error: LockError, socket_path: &Path, lock_path: &Path) -> McpTransportError {
    match error {
        LockError::AlreadyHeld => McpTransportError::DaemonAlreadyRunning {
            path: socket_path.to_path_buf(),
        },
        LockError::UnsafePath => McpTransportError::UnsafePath {
            path: lock_path.to_path_buf(),
            source: PathError::UnsafePath,
        },
        LockError::Io(source) => McpTransportError::Io {
            context: "acquiring MCP daemon instance lock",
            source,
        },
        other => McpTransportError::Io {
            context: "acquiring MCP daemon instance lock",
            source: io::Error::other(other.to_string()),
        },
    }
}

fn setup_signal_poller(wake_read: &UnixStream) -> io::Result<Poller> {
    let mut poller = Poller::new()?;
    poller.register(wake_read.as_fd(), SHUTDOWN_WAKE_TOKEN, Interest::READ)?;
    poller.watch_signals(&[KernelSignal::Int, KernelSignal::Term])?;
    Ok(poller)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_config_defaults_overrides_and_install_options_cover_all_branches() {
        let mut config = McpDaemonConfig::default();
        assert_eq!(config, McpDaemonConfig::new());
        assert_eq!(config.socket_path(), None);
        assert_eq!(config.runtime_dir(), None);
        assert_eq!(config.socket_name(), DEFAULT_MCP_SOCKET_NAME);
        assert_eq!(config.bundled_plist_name(), None);
        assert!(
            config.resolve_socket_path("toy").ends_with("toy-mcp.sock"),
            "default socket path ends with <bin>-mcp.sock"
        );
        assert_eq!(config.service("toy").name(), "toy-mcp");
        assert!(config.server_config().limits.idle_timeout > Duration::ZERO);

        config.override_runtime_dir(PathBuf::from("/tmp/rt-unit"));
        assert_eq!(config.runtime_dir(), Some(Path::new("/tmp/rt-unit")));
        config.override_socket_path(PathBuf::from("/tmp/direct-unit.sock"));
        assert_eq!(
            config.socket_path(),
            Some(Path::new("/tmp/direct-unit.sock"))
        );
        config.override_idle_timeout(Duration::from_secs(7));
        assert_eq!(
            config.server_config().limits.idle_timeout,
            Duration::from_secs(7)
        );
        config.override_bundled_plist_name("com.example.unit.plist".to_owned());
        assert_eq!(config.bundled_plist_name(), Some("com.example.unit.plist"));

        let default_sock_cfg = McpDaemonConfig::builder()
            .runtime_dir("/tmp/rt-unit")
            .socket_name(DEFAULT_SOCKET_NAME)
            .build();
        let default_opts = default_sock_cfg.resolved_install_options("toy");
        assert_eq!(default_opts.socket_name, "primary");
        assert!(default_opts.extra_sockets.contains_key(DEFAULT_SOCKET_NAME));

        let custom_collision = McpDaemonConfig::builder()
            .runtime_dir("/tmp/rt-unit")
            .socket_name("custom")
            .install_options(InstallOptions::new().with_socket_name("custom"))
            .build();
        let custom_opts = custom_collision.resolved_install_options("toy");
        assert_eq!(custom_opts.socket_name, DEFAULT_SOCKET_NAME);
        assert!(custom_opts.extra_sockets.contains_key("custom"));
    }

    #[test]
    fn map_lock_error_translates_all_lock_error_variants() {
        let sock = Path::new("/tmp/toy-mcp.sock");
        let lock = Path::new("/tmp/toy-mcp.lock");

        let held = map_lock_error(LockError::AlreadyHeld, sock, lock);
        assert!(
            matches!(held, McpTransportError::DaemonAlreadyRunning { ref path } if path == sock),
            "got {held:?}"
        );

        let unsafe_path = map_lock_error(LockError::UnsafePath, sock, lock);
        assert!(
            matches!(
                unsafe_path,
                McpTransportError::UnsafePath { ref path, source: _ } if path == lock
            ),
            "got {unsafe_path:?}"
        );

        let io_err = map_lock_error(LockError::Io(io::Error::other("io failure")), sock, lock);
        assert!(
            matches!(
                io_err,
                McpTransportError::Io {
                    context: _,
                    source: _,
                }
            ),
            "got {io_err:?}"
        );
    }
}
