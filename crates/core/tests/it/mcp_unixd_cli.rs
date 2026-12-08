//! Subprocess end-to-end integration tests for `<cli> mcp` CLI dispatch,
//! stdio bridging, service install/uninstall, and `SIGTERM` shutdown
//! (`feature = "mcp-unixd"`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio, exit};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use std::{env, str, thread};

use anyhow::{Context as _, Result};
use ctl_core::mcp::PROTOCOL_VERSION;
use ctl_core::mcp::unixd::{McpDaemonConfig, ServeMode};
use ctl_core::prelude::*;
use ctl_core::view::Reply;
use serde::Serialize;
use serde_json::{Value, json};
use unixd::Shutdown;
use unixd::os::socket::{SocketProbe, probe_socket};

use crate::common::mcp_sandbox::{ServiceSandbox, short_temp_dir};

const CHILD_MODE: &str = "CTL_CORE_MCP_CHILD_MODE";
const CHILD_ARG: &str = "CTL_CORE_MCP_CHILD_ARG";
const COLOR_ENVS: [&str; 5] = [
    "CLICOLOR",
    "CLICOLOR_FORCE",
    "FORCE_COLOR",
    "NO_COLOR",
    "COLORTERM",
];

#[derive(Parser)]
#[command(version = "0.9.0", about = "Subprocess unixd MCP CLI")]
struct SubCli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: SubCommand,
}

#[derive(Subcommand)]
enum SubCommand {
    /// Echo the caller tag and increment the hit counter.
    Status {
        /// Caller tag echoed back in the response.
        #[arg(long, default_value = "default")]
        caller: String,
    },
}

#[derive(Serialize)]
struct StatusPayload {
    caller: String,
    hits: usize,
}

impl Present for StatusPayload {
    fn present(&self) -> Document {
        Document::new().fields(
            Fields::new()
                .row("caller", self.caller.clone())
                .row("hits", self.hits.to_string()),
        )
    }
}

fn make_app() -> App<SubCli> {
    App::<SubCli>::new("toy").view(|cli| cli.output.view())
}

fn make_handler(
    hits: Arc<AtomicUsize>,
) -> impl Fn(SubCli) -> Result<Reply<'static>> + Send + Sync + 'static {
    move |cli| match cli.command {
        SubCommand::Status { caller } => {
            let count = hits.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(Reply::single(StatusPayload {
                caller,
                hits: count,
            }))
        }
    }
}

fn wait_until_live(socket: &Path, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if matches!(probe_socket(socket), Ok(SocketProbe::Live)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "socket {} did not become live within {timeout:?}",
            socket.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn exit_for(code: ExitCode) -> ! {
    exit(i32::from(code != ExitCode::SUCCESS))
}

fn spawn_child_test(
    test_name: &str,
    mode: &str,
    arg: &str,
    extra_env: &[(&str, &str)],
    stdin_payload: &[u8],
) -> Result<Output> {
    let exact = format!("mcp_unixd_cli::{test_name}");
    let mut cmd = Command::new(env::current_exe().context("current test binary")?);
    cmd.args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD_MODE, mode)
        .env(CHILD_ARG, arg)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in COLOR_ENVS {
        cmd.env_remove(name);
    }
    for (key, value) in extra_env {
        cmd.env(key, value);
    }
    let mut child = cmd.spawn().context("spawn mcp subprocess test")?;
    if !stdin_payload.is_empty() {
        let mut stdin = child.stdin.take().context("piped stdin")?;
        stdin
            .write_all(stdin_payload)
            .context("write payload to child stdin")?;
    }
    child.wait_with_output().context("wait for mcp subprocess")
}

fn extract_json_lines(raw: &[u8]) -> Result<Vec<Value>> {
    let text = str::from_utf8(raw).context("valid utf-8 stdout")?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let start = line.find('{')?;
            serde_json::from_str::<Value>(line[start..].trim()).ok()
        })
        .collect())
}

fn extract_json_object(raw: &[u8]) -> Result<Value> {
    let text = str::from_utf8(raw).context("valid utf-8 stdout")?;
    let start = text.find('{').context("json object start in stdout")?;
    let end = text.rfind('}').context("json object end in stdout")?;
    serde_json::from_str(&text[start..=end]).context("valid json object in stdout")
}

fn dispatch_bridge_child(mode: &str) -> ! {
    let arg = env::var(CHILD_ARG).unwrap_or_default();
    let hits = Arc::new(AtomicUsize::new(0));
    let code = match mode {
        "in_process" => make_app().run_mcp_from(["toy", "mcp", "--in-process"], make_handler(hits)),
        "stdio_bridge" => make_app().run_mcp_from(
            ["toy", "mcp", "--stdio", "--socket", &arg],
            make_handler(hits),
        ),
        "run_mcp_args" => make_app().run_mcp(make_handler(hits)),
        _ => ExitCode::FAILURE,
    };
    exit_for(code);
}

fn dispatch_install_child(mode: &str) -> ! {
    let rt = env::var(CHILD_ARG).unwrap_or_default();
    let hits = Arc::new(AtomicUsize::new(0));
    let code = match mode {
        "install" => make_app().run_mcp_from(
            [
                "toy",
                "mcp",
                "install",
                "--runtime-dir",
                &rt,
                "--program",
                "/usr/local/bin/toy",
                "--format",
                "json",
            ],
            make_handler(hits),
        ),
        "uninstall" => make_app().run_mcp_from(
            [
                "toy",
                "mcp",
                "uninstall",
                "--runtime-dir",
                &rt,
                "--format",
                "json",
            ],
            make_handler(hits),
        ),
        _ => ExitCode::FAILURE,
    };
    exit_for(code);
}

#[test]
fn run_mcp_subprocess_in_process_and_stdio_bridge() {
    const TEST: &str = "run_mcp_subprocess_in_process_and_stdio_bridge";
    if let Ok(mode) = env::var(CHILD_MODE) {
        dispatch_bridge_child(&mode);
    }

    let init = format!(
        "{}\n",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })
    );
    let in_proc =
        spawn_child_test(TEST, "in_process", "", &[], init.as_bytes()).expect("spawn in_process");
    assert!(
        in_proc.status.success(),
        "in-process mcp failed: {}",
        String::from_utf8_lossy(&in_proc.stderr)
    );
    let in_proc_msgs = extract_json_lines(&in_proc.stdout).expect("parse in_process stdout");
    let init_reply = in_proc_msgs
        .iter()
        .find(|msg| msg.get("id") == Some(&json!(1)))
        .expect("initialize response from in-process server");
    assert_eq!(
        init_reply["result"]["protocolVersion"],
        json!(PROTOCOL_VERSION),
        "in-process protocol version matches"
    );

    let dir = short_temp_dir();
    let config = McpDaemonConfig::builder().runtime_dir(dir.path()).build();
    let socket_path = config.resolve_socket_path("toy");
    let shutdown = Shutdown::new();
    let daemon_shutdown = shutdown.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let server = thread::spawn(move || {
        make_app().mcp_server(make_handler(hits)).serve_daemon(
            &config,
            ServeMode::Managed,
            &daemon_shutdown,
        )
    });
    wait_until_live(&socket_path, Duration::from_secs(5));

    let live_frames = format!(
        "{init}{}\n",
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "status", "arguments": { "caller": "sub" } },
        })
    );
    let sock_str = socket_path.to_str().expect("utf-8 socket path");
    let bridged = spawn_child_test(TEST, "stdio_bridge", sock_str, &[], live_frames.as_bytes())
        .expect("spawn stdio_bridge");
    assert!(
        bridged.status.success(),
        "stdio bridge failed: {}",
        String::from_utf8_lossy(&bridged.stderr)
    );
    let bridged_msgs = extract_json_lines(&bridged.stdout).expect("parse stdio_bridge stdout");
    let call_reply = bridged_msgs
        .iter()
        .find(|msg| msg.get("id") == Some(&json!(2)))
        .expect("tools/call response from live daemon");
    assert_eq!(
        call_reply["result"]["structuredContent"]["caller"],
        json!("sub"),
        "stdio bridge forwarded request to live daemon"
    );

    shutdown.request();
    server
        .join()
        .expect("daemon thread joined")
        .expect("daemon exited cleanly");

    let missing_sock = dir.path().join("absent.sock");
    let missing = spawn_child_test(
        TEST,
        "stdio_bridge",
        missing_sock.to_str().expect("utf-8 path"),
        &[],
        init.as_bytes(),
    )
    .expect("spawn missing stdio_bridge");
    assert!(
        !missing.status.success(),
        "stdio bridge to absent socket must fail"
    );

    let args_out = spawn_child_test(TEST, "run_mcp_args", "", &[], &[]).expect("spawn run_mcp");
    assert!(
        !args_out.status.success(),
        "App::run_mcp must reject harness argv (`--exact ...`)"
    );
    let args_stderr = String::from_utf8_lossy(&args_out.stderr);
    assert!(
        args_stderr.contains("--exact"),
        "App::run_mcp stderr should blame the forwarded `--exact` argument: {args_stderr}"
    );
}

#[test]
fn run_mcp_subprocess_install_and_uninstall_round_trip() {
    const TEST: &str = "run_mcp_subprocess_install_and_uninstall_round_trip";
    if let Ok(mode) = env::var(CHILD_MODE) {
        dispatch_install_child(&mode);
    }

    let sandbox = ServiceSandbox::new();
    let home_str = sandbox.home.to_str().expect("utf-8 home");
    let xdg_str = sandbox.xdg_config.to_str().expect("utf-8 xdg");
    let rt_str = sandbox.runtime_dir.to_str().expect("utf-8 rt");
    let path_str = sandbox.bin_dir.to_str().expect("utf-8 bin");
    let isolated_env = [
        ("HOME", home_str),
        ("XDG_CONFIG_HOME", xdg_str),
        ("XDG_RUNTIME_DIR", rt_str),
        ("PATH", path_str),
    ];

    let installed =
        spawn_child_test(TEST, "install", rt_str, &isolated_env, &[]).expect("spawn install");
    assert!(
        installed.status.success(),
        "mcp install failed: {}",
        String::from_utf8_lossy(&installed.stderr)
    );
    let install_json = extract_json_object(&installed.stdout).expect("parse install JSON");
    assert_eq!(
        install_json["status"],
        json!("installed"),
        "install JSON reports installed status"
    );
    assert_eq!(
        install_json["socket_name"],
        json!("mcp"),
        "install JSON reports mcp socket name"
    );

    let removed =
        spawn_child_test(TEST, "uninstall", rt_str, &isolated_env, &[]).expect("spawn uninstall");
    assert!(
        removed.status.success(),
        "mcp uninstall failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    let uninstall_json = extract_json_object(&removed.stdout).expect("parse uninstall JSON");
    assert!(
        uninstall_json["label"].is_string(),
        "uninstall JSON reports service label"
    );

    let bad_env = [
        ("HOME", "relative/home"),
        ("XDG_CONFIG_HOME", "relative/config"),
        ("XDG_RUNTIME_DIR", rt_str),
        ("PATH", path_str),
    ];
    let failed =
        spawn_child_test(TEST, "uninstall", rt_str, &bad_env, &[]).expect("spawn bad uninstall");
    assert!(
        !failed.status.success(),
        "mcp uninstall with relative config dir must fail"
    );
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn id(&self) -> Result<u32> {
        Ok(self.0.as_ref().context("child still owned")?.id())
    }

    fn wait_with_output(mut self) -> Result<Output> {
        self.0
            .take()
            .context("child still owned")?
            .wait_with_output()
            .context("wait for serve_sigterm child")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn serve_daemon_until_signal_exits_cleanly_on_sigterm() {
    const TEST: &str = "serve_daemon_until_signal_exits_cleanly_on_sigterm";
    if let Ok(mode) = env::var(CHILD_MODE)
        && mode == "serve_sigterm"
    {
        let sock = env::var(CHILD_ARG).expect("socket path arg");
        let hits = Arc::new(AtomicUsize::new(0));
        let code = make_app().run_mcp_from(
            [
                "toy",
                "mcp",
                "serve",
                "--managed",
                "--socket",
                &sock,
                "--idle-timeout",
                "30",
            ],
            make_handler(hits),
        );
        exit_for(code);
    }

    let dir = short_temp_dir();
    let sock_path: PathBuf = dir.path().join("toy-mcp.sock");
    let exact = format!("mcp_unixd_cli::{TEST}");
    let mut cmd = Command::new(env::current_exe().expect("current test binary"));
    cmd.args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD_MODE, "serve_sigterm")
        .env(CHILD_ARG, sock_path.to_str().expect("utf-8 socket path"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in COLOR_ENVS {
        cmd.env_remove(name);
    }
    let child = ChildGuard(Some(cmd.spawn().expect("spawn serve_sigterm child")));
    wait_until_live(&sock_path, Duration::from_secs(5));

    let pid = child.id().expect("child pid").to_string();
    let kill_status = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("send SIGTERM to mcp serve child");
    assert!(kill_status.success(), "kill -TERM exited cleanly");

    let output = child
        .wait_with_output()
        .expect("wait for serve_sigterm child");
    assert!(
        output.status.success(),
        "mcp serve did not exit cleanly on SIGTERM: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !sock_path.exists(),
        "mcp serve removed socket file on SIGTERM"
    );
}
