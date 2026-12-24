//! Integration tests for single-daemon MCP transport over `unixd`
//! (`feature = "mcp-unixd"`).

use std::io::{self, Cursor, Write};
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{str, thread};

use anyhow::{Context as _, Result};
use ctl_core::mcp::PROTOCOL_VERSION;
#[cfg(target_os = "macos")]
use ctl_core::mcp::unixd::render_launchd_plist;
#[cfg(target_os = "linux")]
use ctl_core::mcp::unixd::render_systemd_unit_set;
use ctl_core::mcp::unixd::{
    DEFAULT_MCP_SOCKET_NAME, McpDaemonConfig, McpTransportError, ServeMode, bridge_stdio_io,
};
use ctl_core::prelude::*;
use ctl_core::view::{Records, Reply};
use ctl_text::StrExt;
use serde::Serialize;
use serde_json::{Value, json};
use tempfile::{Builder, TempDir};
use unixd::Shutdown;
use unixd::os::private::ensure_private_dir;
use unixd::os::runtime::MAX_SOCKET_PATH;
use unixd::os::socket::{SocketProbe, probe_socket};
#[cfg(target_os = "linux")]
use unixd::service::InstallOptions;

#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl SharedBuf {
    fn snapshot(&self) -> Vec<u8> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Parser)]
#[command(version = "0.9.0", about = "Demo unixd MCP CLI")]
struct DemoCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: DemoCommand,
}

#[derive(Subcommand)]
enum DemoCommand {
    /// Read current status and increment the daemon hit counter.
    Status {
        /// Caller tag echoed back in the payload.
        #[arg(long, default_value = "default")]
        caller: String,
    },
    /// Stream two progress events before returning the final response.
    Stream {
        /// Number of events to emit.
        #[arg(long, default_value_t = 2)]
        count: usize,
    },
}

#[derive(Serialize)]
struct StatusReport {
    caller: String,
    daemon_hits: usize,
}

impl Present for StatusReport {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("caller", self.caller.clone())
                .row("daemon_hits", self.daemon_hits.to_string()),
        )
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TickEvent {
    Start { total: usize },
    Tick { index: usize },
}

impl Present for TickEvent {
    fn present(&self) -> Document {
        match self {
            Self::Start { total } => {
                Document::new().fields(Fields::new().row("total", total.to_string()))
            }
            Self::Tick { index } => {
                Document::new().fields(Fields::new().row("index", index.to_string()))
            }
        }
    }
}

fn stopped_shutdown() -> Shutdown {
    let shutdown = Shutdown::new();
    shutdown.request();
    shutdown
}

fn short_temp_dir() -> Result<TempDir> {
    Builder::new()
        .prefix("cm-")
        .tempdir_in("/tmp")
        .context("create short tempdir in /tmp for unix socket")
}

fn wait_until_live(socket: &Path, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if matches!(probe_socket(socket), Ok(SocketProbe::Live)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "MCP daemon socket {} did not become live within {timeout:?}",
            socket.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn parse_ndjson(raw: &[u8]) -> Result<Vec<Value>> {
    let text = str::from_utf8(raw).context("bridge output is valid UTF-8")?;
    text.lines()
        .filter(|line| !line.is_blank())
        .map(|line| serde_json::from_str(line).context("bridge line is valid JSON-RPC"))
        .collect()
}

fn encode_frames(frames: &[Value]) -> String {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    input
}

fn find_by_id(messages: &[Value], id: u64) -> Result<&Value> {
    messages
        .iter()
        .find(|msg| msg.get("id") == Some(&json!(id)))
        .with_context(|| format!("missing JSON-RPC response id={id}"))
}

fn run_stdio_client_session(index: usize, config: &McpDaemonConfig) -> Result<()> {
    let caller = format!("client-{index}");
    let frames = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized", "params": {} }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "status", "arguments": { "caller": caller } },
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "stream",
                "arguments": { "count": 2 },
                "_meta": { "progressToken": format!("tok-{index}") },
            },
        }),
    ];
    let input = encode_frames(&frames);
    let out = SharedBuf::default();
    bridge_stdio_io("toy", config, Cursor::new(input.as_bytes()), out.clone())
        .context("stdio bridge succeeds and exits cleanly on stdin EOF")?;
    let messages = parse_ndjson(&out.snapshot())?;

    let protocol = &find_by_id(&messages, 1)?["result"]["protocolVersion"];
    anyhow::ensure!(
        protocol == PROTOCOL_VERSION,
        "unexpected initialize protocolVersion: {protocol}"
    );
    let tool_names: Vec<&str> = find_by_id(&messages, 2)?["result"]["tools"]
        .as_array()
        .context("tools array")?
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    anyhow::ensure!(
        tool_names == vec!["status", "stream"],
        "unexpected tool list: {tool_names:?}"
    );

    let status = find_by_id(&messages, 3)?;
    anyhow::ensure!(
        status["result"]["isError"] == json!(false),
        "status tool returned error: {status}"
    );
    let expected_caller = json!(format!("client-{index}"));
    anyhow::ensure!(
        status["result"]["structuredContent"]["caller"] == expected_caller,
        "unexpected caller: {status}"
    );

    let progress_count = messages
        .iter()
        .filter(|msg| msg.get("method") == Some(&json!("notifications/progress")))
        .count();
    anyhow::ensure!(
        progress_count == 3,
        "expected header + 2 ticks as SSE progress, got {progress_count}"
    );
    let stream_res = find_by_id(&messages, 4)?;
    anyhow::ensure!(
        stream_res["result"]["isError"] == json!(false),
        "stream tool returned error: {stream_res}"
    );
    Ok(())
}

fn make_app() -> App<DemoCli> {
    App::<DemoCli>::new("toy").view(|cli| cli.output.view())
}

fn make_handler(
    hits: Arc<AtomicUsize>,
) -> impl Fn(DemoCli) -> Result<Reply<'static>> + Send + Sync + 'static {
    move |cli| match cli.command {
        DemoCommand::Status { caller } => {
            let daemon_hits = hits.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(Reply::single(StatusReport {
                caller,
                daemon_hits,
            }))
        }
        DemoCommand::Stream { count } => {
            let iter = (0..count).map(|index| Ok(TickEvent::Tick { index }));
            Ok(Reply::from(Records::new(
                TickEvent::Start { total: count },
                iter,
            )))
        }
    }
}

#[test]
fn three_concurrent_stdio_clients_share_one_daemon_and_exit_cleanly_on_eof() {
    let dir = short_temp_dir().expect("tempdir");
    let config = McpDaemonConfig::builder().runtime_dir(dir.path()).build();
    let socket_path = config.resolve_socket_path("toy");
    assert_eq!(socket_path, dir.path().join("toy").join("toy-mcp.sock"));

    let hits = Arc::new(AtomicUsize::new(0));
    let shutdown = Shutdown::new();
    let daemon_config = config.clone();
    let daemon_shutdown = shutdown.clone();
    let daemon_hits = Arc::clone(&hits);

    let server_thread = thread::spawn(move || {
        make_app()
            .mcp_server(make_handler(daemon_hits))
            .serve_daemon(&daemon_config, ServeMode::Managed, &daemon_shutdown)
    });

    wait_until_live(&socket_path, Duration::from_secs(5));

    let clients: Vec<_> = (0..3)
        .map(|index| {
            let client_config = config.clone();
            thread::spawn(move || run_stdio_client_session(index, &client_config))
        })
        .collect();

    for handle in clients {
        handle
            .join()
            .expect("client bridge thread completed cleanly")
            .expect("client session assertions succeeded");
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        3,
        "all three concurrent stdio clients shared one daemon instance"
    );

    let follow_up = encode_frames(&[json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": {
            "name": "status",
            "arguments": { "caller": "after-eof" },
        },
    })]);
    let out = SharedBuf::default();
    bridge_stdio_io(
        "toy",
        &config,
        Cursor::new(follow_up.as_bytes()),
        out.clone(),
    )
    .expect("daemon stays alive after prior clients hit stdin EOF");
    let after = parse_ndjson(&out.snapshot()).expect("valid NDJSON after EOF");
    assert_eq!(after.len(), 1);
    assert_eq!(
        after[0]["result"]["structuredContent"]["daemon_hits"],
        json!(4)
    );

    shutdown.request();
    server_thread
        .join()
        .expect("daemon thread did not panic")
        .expect("daemon exited cleanly on shutdown");
    assert!(
        !socket_path.exists(),
        "managed daemon removes its socket file on exit"
    );
}

#[test]
fn daemon_config_builder_and_socket_resolution_match_router_topology() {
    let builder = McpDaemonConfig::builder()
        .runtime_dir("/tmp/mcp-rt")
        .service_name("custom-mcp")
        .bridge_max_in_flight(0)
        .bundled_plist_name("com.example.toy.mcp.plist");
    assert!(
        !format!("{builder:?}").is_empty(),
        "bon::Builder derives Debug for McpDaemonConfigBuilder"
    );
    let config = builder.build();
    assert_eq!(config.socket_name(), DEFAULT_MCP_SOCKET_NAME);
    assert_eq!(config.runtime_dir(), Some(Path::new("/tmp/mcp-rt")));
    assert_eq!(
        config.resolve_socket_path("toy"),
        PathBuf::from("/tmp/mcp-rt/toy/toy-mcp.sock")
    );
    assert_eq!(
        config.bundled_plist_name(),
        Some("com.example.toy.mcp.plist")
    );
    assert_eq!(config.service("toy").name(), "custom-mcp");
    assert_eq!(config.bridge_config("toy").max_in_flight, 1);

    let explicit = McpDaemonConfig::builder()
        .runtime_dir("/tmp/ignored")
        .socket_path("/tmp/direct.sock")
        .build();
    assert_eq!(
        explicit.resolve_socket_path("toy"),
        PathBuf::from("/tmp/direct.sock")
    );
}

#[test]
fn serve_daemon_recovers_stale_socket_and_rejects_live_lock_and_long_paths() {
    let dir = short_temp_dir().expect("tempdir");
    let sock_dir = dir.path().join("toy");
    ensure_private_dir(&sock_dir).expect("create private 0700 socket directory");
    let stale_path = sock_dir.join("toy-mcp.sock");

    let stale_listener = UnixListener::bind(&stale_path).expect("bind stale socket");
    drop(stale_listener);
    assert!(
        stale_path.exists(),
        "dropped listener leaves a stale socket inode"
    );

    let config = McpDaemonConfig::builder().socket_path(&stale_path).build();
    let shutdown = Shutdown::new();
    let daemon_config = config.clone();
    let daemon_shutdown = shutdown.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let daemon_hits = Arc::clone(&hits);

    let first = thread::spawn(move || {
        make_app()
            .mcp_server(make_handler(daemon_hits))
            .serve_daemon(&daemon_config, ServeMode::Managed, &daemon_shutdown)
    });
    wait_until_live(&stale_path, Duration::from_secs(5));

    let second_err = make_app()
        .mcp_server(make_handler(Arc::clone(&hits)))
        .serve_daemon(&config, ServeMode::Managed, &stopped_shutdown())
        .expect_err("second daemon on same socket fails with DaemonAlreadyRunning");
    assert!(
        matches!(
            second_err,
            McpTransportError::DaemonAlreadyRunning { path: _ }
        ),
        "expected DaemonAlreadyRunning, got {second_err:?}"
    );

    shutdown.request();
    first
        .join()
        .expect("first daemon thread joined")
        .expect("first daemon exited cleanly");

    let overlong = PathBuf::from(format!("/{}/toy-mcp.sock", "a".repeat(MAX_SOCKET_PATH + 8)));
    let long_cfg = McpDaemonConfig::builder().socket_path(overlong).build();
    let long_err = make_app()
        .mcp_server(make_handler(hits))
        .serve_daemon(&long_cfg, ServeMode::Managed, &stopped_shutdown())
        .expect_err("overlong socket path is refused before binding");
    assert!(
        matches!(
            long_err,
            McpTransportError::SocketPathTooLong { path: _, limit: _ }
        ),
        "expected SocketPathTooLong, got {long_err:?}"
    );
}

#[test]
fn app_run_mcp_from_dispatches_help_errors_and_cli_fallback() {
    let hits = Arc::new(AtomicUsize::new(0));

    let help_code =
        make_app().run_mcp_from(["toy", "mcp", "--help"], make_handler(Arc::clone(&hits)));
    assert_eq!(help_code, ExitCode::SUCCESS);
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let conflict_code = make_app().run_mcp_from(
        ["toy", "mcp", "--stdio", "--in-process"],
        make_handler(Arc::clone(&hits)),
    );
    assert_eq!(conflict_code, ExitCode::from(2));
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let normal_code = make_app().run_mcp_from(
        ["toy", "status", "--quiet", "--caller", "cli"],
        make_handler(Arc::clone(&hits)),
    );
    assert_eq!(normal_code, ExitCode::SUCCESS);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let disabled_code = make_app()
        .without_mcp()
        .run_mcp_from(["toy", "mcp", "--help"], make_handler(Arc::clone(&hits)));
    assert_eq!(disabled_code, ExitCode::from(2));
}

#[derive(Parser)]
#[command(version = "0.9.0")]
struct ShadowMcpCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: ShadowCommand,
}

#[derive(Subcommand)]
enum ShadowCommand {
    Mcp,
}

#[test]
fn serve_daemon_rejects_unowned_live_socket_empty_parent_unsafe_dir_and_missing_bridge() {
    let dir = short_temp_dir().expect("tempdir");
    let sock_dir = dir.path().join("live");
    ensure_private_dir(&sock_dir).expect("private dir");
    let live_path = sock_dir.join("toy-mcp.sock");
    let _foreign_listener = UnixListener::bind(&live_path).expect("bind live socket");

    let live_cfg = McpDaemonConfig::builder().socket_path(&live_path).build();
    let live_err = make_app()
        .mcp_server(make_handler(Arc::new(AtomicUsize::new(0))))
        .serve_daemon(&live_cfg, ServeMode::Managed, &stopped_shutdown())
        .expect_err("live socket without lock is rejected");
    assert!(
        matches!(
            live_err,
            McpTransportError::DaemonAlreadyRunning { path: _ }
        ),
        "expected DaemonAlreadyRunning, got {live_err:?}"
    );

    let empty_cfg = McpDaemonConfig::builder().socket_path("").build();
    let empty_err = make_app()
        .mcp_server(make_handler(Arc::new(AtomicUsize::new(0))))
        .serve_daemon(&empty_cfg, ServeMode::Managed, &stopped_shutdown())
        .expect_err("empty socket path has no parent directory");
    assert!(
        matches!(
            empty_err,
            McpTransportError::Io {
                context: _,
                source: _,
            }
        ),
        "expected Io error, got {empty_err:?}"
    );

    let real_target = short_temp_dir().expect("tempdir");
    let link_parent = dir.path().join("symlink-parent");
    symlink(real_target.path(), &link_parent).expect("create symlink parent directory");
    let unsafe_cfg = McpDaemonConfig::builder()
        .socket_path(link_parent.join("toy-mcp.sock"))
        .build();
    let unsafe_err = make_app()
        .mcp_server(make_handler(Arc::new(AtomicUsize::new(0))))
        .serve_daemon(&unsafe_cfg, ServeMode::Managed, &stopped_shutdown())
        .expect_err("symlink parent directory is rejected");
    assert!(
        matches!(
            unsafe_err,
            McpTransportError::UnsafePath { path: _, source: _ }
        ),
        "expected UnsafePath, got {unsafe_err:?}"
    );

    let missing_cfg = McpDaemonConfig::builder()
        .socket_path(dir.path().join("absent.sock"))
        .build();
    let req =
        encode_frames(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": {} })]);
    let bridge_err = bridge_stdio_io(
        "toy",
        &missing_cfg,
        Cursor::new(req.as_bytes()),
        SharedBuf::default(),
    )
    .expect_err("bridge to absent socket returns Bridge error");
    assert!(
        matches!(bridge_err, McpTransportError::Bridge(_)),
        "expected Bridge error, got {bridge_err:?}"
    );
}

#[test]
fn app_run_mcp_from_serves_idle_exit_and_reports_errors() {
    let dir = short_temp_dir().expect("tempdir");
    let hits = Arc::new(AtomicUsize::new(0));
    let rt = dir.path().to_str().expect("utf8 tempdir");

    // Auto serve falls back from NotActivated and exits cleanly after idle
    // timeout.
    let serve_code = make_app().mcp_daemon(McpDaemonConfig::new()).run_mcp_from(
        [
            "toy",
            "mcp",
            "serve",
            "--runtime-dir",
            rt,
            "--idle-timeout",
            "1",
        ],
        make_handler(Arc::clone(&hits)),
    );
    assert_eq!(serve_code, ExitCode::SUCCESS);

    let overlong = format!("/{}/toy-mcp.sock", "a".repeat(MAX_SOCKET_PATH + 8));
    let serve_err_code = make_app().run_mcp_from(
        ["toy", "mcp", "serve", "--managed", "--socket", &overlong],
        make_handler(Arc::clone(&hits)),
    );
    assert_eq!(serve_err_code, ExitCode::FAILURE);

    assert_eq!(
        make_app().run_mcp_from(["toy", "mcp", "--help"], make_handler(Arc::clone(&hits))),
        ExitCode::SUCCESS
    );
    assert_eq!(
        make_app().run_mcp_from(
            ["toy", "mcp", "--unknown-flag"],
            make_handler(Arc::clone(&hits)),
        ),
        ExitCode::from(2)
    );
}

#[rstest::rstest]
#[case::serve_help("serve")]
#[case::install_help("install")]
#[case::uninstall_help("uninstall")]
fn app_run_mcp_from_renders_subcommand_help(#[case] sub: &str) {
    let hits = Arc::new(AtomicUsize::new(0));
    assert_eq!(
        make_app().run_mcp_from(["toy", "mcp", sub, "--help"], make_handler(hits)),
        ExitCode::SUCCESS
    );
}

#[rstest::rstest]
#[case::install_bad_format("install")]
#[case::uninstall_bad_format("uninstall")]
fn app_run_mcp_from_rejects_bogus_format_on_service_subcommands(#[case] sub: &str) {
    let hits = Arc::new(AtomicUsize::new(0));
    assert_eq!(
        make_app().run_mcp_from(["toy", "mcp", sub, "--format", "bogus"], make_handler(hits)),
        ExitCode::from(2)
    );
}

#[test]
fn app_run_mcp_from_dispatches_install_uninstall_and_shadowing() {
    let dir = short_temp_dir().expect("tempdir");
    let hits = Arc::new(AtomicUsize::new(0));
    let rt = dir.path().to_str().expect("utf8 tempdir");

    let bad_label_cfg = McpDaemonConfig::builder()
        .service_name("invalid label")
        .build();
    assert_eq!(
        make_app().mcp_daemon(bad_label_cfg.clone()).run_mcp_from(
            [
                "toy",
                "mcp",
                "install",
                "--runtime-dir",
                rt,
                "--program",
                "/usr/local/bin/toy",
                "--format",
                "json",
            ],
            make_handler(Arc::clone(&hits)),
        ),
        ExitCode::FAILURE
    );
    assert_eq!(
        make_app().mcp_daemon(bad_label_cfg).run_mcp_from(
            [
                "toy",
                "mcp",
                "install",
                "--runtime-dir",
                rt,
                "--format",
                "json"
            ],
            make_handler(Arc::clone(&hits)),
        ),
        ExitCode::FAILURE
    );

    let shadow_hits = Arc::new(AtomicUsize::new(0));
    let shadow_counter = Arc::clone(&shadow_hits);
    let shadow_code = App::<ShadowMcpCli>::new("shadow")
        .view(|cli| cli.output.view())
        .run_mcp_from(["shadow", "mcp", "--quiet"], move |cli| {
            let ShadowCommand::Mcp = cli.command;
            shadow_counter.fetch_add(1, Ordering::SeqCst);
            Ok(Reply::single(StatusReport {
                caller: "shadow".to_owned(),
                daemon_hits: 1,
            }))
        });
    assert_eq!(shadow_code, ExitCode::SUCCESS);
    assert_eq!(shadow_hits.load(Ordering::SeqCst), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn systemd_unit_set_renders_named_mcp_socket_and_serve_args() {
    let config = McpDaemonConfig::builder()
        .runtime_dir("/run/user/1000")
        .build();
    let (sockets, service_unit) =
        render_systemd_unit_set("toy", Path::new("/usr/local/bin/toy"), &config)
            .expect("render systemd unit set");
    assert!(
        !sockets.is_empty(),
        "renders at least one socket unit for MCP"
    );
    let mcp_socket = sockets
        .iter()
        .find(|(_, body)| body.lines().any(|line| line == "FileDescriptorName=mcp"))
        .expect("renders named mcp FileDescriptorName socket unit");
    assert!(
        mcp_socket
            .1
            .lines()
            .any(|line| line == "ListenStream=/run/user/1000/toy/toy-mcp.sock"),
        "systemd socket unit listens on <runtime-dir>/<bin>/<bin>-mcp.sock: {}",
        mcp_socket.1
    );
    assert!(
        mcp_socket.1.lines().any(|line| line == "SocketMode=0600"),
        "systemd socket unit enforces 0600 mode: {}",
        mcp_socket.1
    );
    assert!(
        service_unit
            .lines()
            .any(|line| line == r#"ExecStart="/usr/local/bin/toy" "mcp" "serve""#),
        "systemd service unit invokes `<bin> mcp serve`: {service_unit}"
    );

    // Even when a caller overrides `InstallOptions::socket_name` to match the
    // MCP socket name, the MCP socket still binds at the resolved MCP path
    // without colliding with `Service::socket_path()`.
    let colliding = McpDaemonConfig::builder()
        .runtime_dir("/run/user/1000")
        .install_options(InstallOptions::new().with_socket_name("mcp"))
        .build();
    let (colliding_sockets, _) =
        render_systemd_unit_set("toy", Path::new("/usr/local/bin/toy"), &colliding)
            .expect("colliding install_options.socket_name still renders cleanly");
    let colliding_mcp = colliding_sockets
        .iter()
        .find(|(_, body)| body.lines().any(|line| line == "FileDescriptorName=mcp"))
        .expect("named mcp socket remains present");
    assert!(
        colliding_mcp
            .1
            .lines()
            .any(|line| line == "ListenStream=/run/user/1000/toy/toy-mcp.sock"),
        "named mcp socket always matches resolve_socket_path: {}",
        colliding_mcp.1
    );
}

#[cfg(target_os = "macos")]
#[test]
fn launchd_plist_renders_named_mcp_socket_and_serve_args() {
    let config = McpDaemonConfig::builder()
        .runtime_dir("/tmp/vsh-rt")
        .build();
    let plist = render_launchd_plist("toy", Path::new("/usr/local/bin/toy"), &config)
        .expect("render launchd plist");
    let lines: Vec<&str> = plist.lines().map(str::trim).collect();
    assert!(
        lines
            .iter()
            .any(|&line| line == "<string>/usr/local/bin/toy</string>"),
        "plist program argument contains binary path"
    );
    assert!(
        lines.iter().any(|&line| line == "<string>mcp</string>"),
        "plist arguments contain `mcp`"
    );
    assert!(
        lines.iter().any(|&line| line == "<string>serve</string>"),
        "plist arguments contain `serve`"
    );
    assert!(
        lines.iter().any(|&line| line == "<key>mcp</key>"),
        "plist declares named `mcp` socket"
    );
    assert!(
        lines
            .iter()
            .any(|&line| line == "<string>/tmp/vsh-rt/toy/toy-mcp.sock</string>"),
        "plist points to <runtime-dir>/<bin>/<bin>-mcp.sock"
    );
}
