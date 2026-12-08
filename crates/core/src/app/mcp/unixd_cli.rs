//! Built-in `<cli> mcp` command parser and dispatcher for `feature =
//! "mcp-unixd"`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use std::{env, result};

use anyhow::Result;
use clap::{
    Arg, ArgAction, ArgMatches, Args as _, Command, CommandFactory, FromArgMatches, Parser,
};

use super::unixd::{
    McpDaemonConfig, McpTransportError, ServeMode, bridge_stdio, install_service, uninstall_service,
};
use crate::app::{App, CommandError, error_body, requested_format};
use crate::flags::OutputArgs;
use crate::format::{FormatName, PRETTY};
use crate::view::{Present, Respond, View};
use crate::{help, parser};

pub(crate) fn run_mcp_dispatch<C, F, T>(app: App<C>, raw: Vec<OsString>, execute: F) -> ExitCode
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    let words: Vec<String> = raw
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let root = C::command();
    if !app.mcp.builtin_enabled.is_enabled()
        || words.get(1).map(String::as_str) != Some("mcp")
        || root.find_subcommand("mcp").is_some()
    {
        return app.run_from(raw, execute);
    }

    let mcp_cmd = build_mcp_command(&app, &root);
    let (sub_raw, sub_words) = mcp_sub_argv(&app.bin, &raw);

    let parsed = parser::parsed_output(mcp_cmd.clone(), &sub_raw);
    let named = parsed.matches.as_ref().and_then(|matches| {
        requested_format(&mcp_cmd, matches, &app.formats).unwrap_or(Some(FormatName::JSON))
    });
    let raw_request = View::requested(named, parsed.color);
    let raw_view = app.configured_view(
        app.resolve(&raw_request)
            .unwrap_or_else(|_| View::new(&PRETTY, parsed.color)),
    );
    match help::try_emit_grouped(&mcp_cmd, &sub_words, &raw_view.render_options(), &[]) {
        Ok(true) => return ExitCode::SUCCESS,
        Ok(false) => {}
        Err(error) => return app.written(Err(error), ExitCode::SUCCESS),
    }

    let error_view = app.parse_error_view(&sub_raw, &raw_request, parsed.color);
    let selected = parsed.matches.as_ref();
    let parse_cmd = parser::apply_defaults(mcp_cmd.clone());
    let matches = match parse_cmd.try_get_matches_from(&sub_raw) {
        Ok(matches) => matches,
        Err(error) => {
            return app.clap_error(&error, &error_view, &sub_words, &mcp_cmd, selected);
        }
    };

    dispatch_parsed_mcp(
        app,
        &mcp_cmd,
        &matches,
        &raw_view,
        &error_view,
        &sub_words,
        selected,
        execute,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal dispatch helper forwarding pre-parsed CLI state from run_mcp_dispatch"
)]
fn dispatch_parsed_mcp<C, F, T>(
    app: App<C>,
    mcp_cmd: &Command,
    matches: &ArgMatches,
    raw_view: &View,
    error_view: &View,
    sub_words: &[String],
    selected: Option<&ArgMatches>,
    execute: F,
) -> ExitCode
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    match matches.subcommand() {
        Some(("serve", sub)) => run_serve(app, sub, raw_view, execute),
        Some(("install", sub)) => run_install(
            &app, mcp_cmd, sub, raw_view, error_view, sub_words, selected,
        ),
        Some(("uninstall", sub)) => run_uninstall(
            &app, mcp_cmd, sub, raw_view, error_view, sub_words, selected,
        ),
        _ => run_client(app, matches, raw_view, execute),
    }
}

fn run_client<C, F, T>(app: App<C>, matches: &ArgMatches, raw_view: &View, execute: F) -> ExitCode
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    if matches.get_flag("in_process") {
        let bin = app.bin.clone();
        let server = app.mcp_server(execute);
        return match server.serve_stdio() {
            Ok(()) => ExitCode::SUCCESS,
            Err(source) => {
                let err = McpTransportError::Io {
                    context: "serving in-process stdio MCP",
                    source,
                };
                report_transport_error(&bin, raw_view, &err)
            }
        };
    }

    let config = apply_path_overrides(&app.mcp.daemon, matches);
    match bridge_stdio(&app.bin, &config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => app.failed(raw_view, &transport_anyhow(&error)),
    }
}

fn run_serve<C, F, T>(app: App<C>, sub: &ArgMatches, raw_view: &View, execute: F) -> ExitCode
where
    C: Parser + CommandFactory + 'static,
    F: Fn(C) -> Result<T> + Send + Sync + 'static,
    T: Respond + 'static,
{
    let mut config = apply_path_overrides(&app.mcp.daemon, sub);
    if let Some(&secs) = sub.get_one::<u64>("idle_timeout") {
        config.override_idle_timeout(Duration::from_secs(secs));
    }
    let mode = if sub.get_flag("managed") || sub.get_one::<PathBuf>("socket").is_some() {
        ServeMode::Managed
    } else {
        ServeMode::Auto
    };
    let bin = app.bin.clone();
    let server = app.mcp_server(execute);
    match server.serve_daemon_until_signal(&config, mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => report_transport_error(&bin, raw_view, &error),
    }
}

fn run_install<C>(
    app: &App<C>,
    mcp_cmd: &Command,
    sub: &ArgMatches,
    raw_view: &View,
    error_view: &View,
    sub_words: &[String],
    selected: Option<&ArgMatches>,
) -> ExitCode
where
    C: Parser + CommandFactory,
{
    let view = match resolve_sub_view(app, mcp_cmd, sub, raw_view, error_view, sub_words, selected)
    {
        Ok(view) => view,
        Err(code) => return code,
    };
    let config = apply_install_overrides(&app.mcp.daemon, sub);
    let program = match sub.get_one::<PathBuf>("program") {
        Some(path) => path.clone(),
        None => match env::current_exe() {
            Ok(path) => path,
            Err(source) => {
                return app.failed(
                    &view,
                    &transport_anyhow(&McpTransportError::Io {
                        context: "resolving current executable path",
                        source,
                    }),
                );
            }
        },
    };
    let result = install_service(&app.bin, &program, &config);
    render_service_result(app, &view, result)
}

fn run_uninstall<C>(
    app: &App<C>,
    mcp_cmd: &Command,
    sub: &ArgMatches,
    raw_view: &View,
    error_view: &View,
    sub_words: &[String],
    selected: Option<&ArgMatches>,
) -> ExitCode
where
    C: Parser + CommandFactory,
{
    let view = match resolve_sub_view(app, mcp_cmd, sub, raw_view, error_view, sub_words, selected)
    {
        Ok(view) => view,
        Err(code) => return code,
    };
    let config = apply_install_overrides(&app.mcp.daemon, sub);
    let result = uninstall_service(&app.bin, &config);
    render_service_result(app, &view, result)
}

fn render_service_result<C, R>(
    app: &App<C>,
    view: &View,
    result: result::Result<R, McpTransportError>,
) -> ExitCode
where
    R: Present,
{
    match result {
        Ok(report) => match view.show_paged(&report) {
            Ok(code) => code,
            Err(error) => app.written(Err(error), ExitCode::FAILURE),
        },
        Err(error) => app.failed(view, &transport_anyhow(&error)),
    }
}

fn resolve_sub_view<C>(
    app: &App<C>,
    mcp_cmd: &Command,
    sub: &ArgMatches,
    raw_view: &View,
    error_view: &View,
    sub_words: &[String],
    selected: Option<&ArgMatches>,
) -> Result<View, ExitCode>
where
    C: Parser + CommandFactory,
{
    let requested = requested_format(mcp_cmd, sub, &app.formats)
        .map_err(|error| app.clap_error(&error, error_view, sub_words, mcp_cmd, selected))?;
    let output_args = OutputArgs::from_arg_matches(sub)
        .map_err(|error| app.clap_error(&error, error_view, sub_words, mcp_cmd, selected))?;
    let view = app.configured_view(output_args.view().with_request(requested));
    app.resolve(&view)
        .map_err(|error| app.failed(raw_view, &anyhow::Error::new(error)))
}

fn apply_path_overrides(base: &McpDaemonConfig, matches: &ArgMatches) -> McpDaemonConfig {
    let mut config = base.clone();
    if let Some(socket) = matches.get_one::<PathBuf>("socket") {
        config.override_socket_path(socket.clone());
    }
    if let Some(dir) = matches.get_one::<PathBuf>("runtime_dir") {
        config.override_runtime_dir(dir.clone());
    }
    config
}

fn apply_install_overrides(base: &McpDaemonConfig, matches: &ArgMatches) -> McpDaemonConfig {
    let mut config = apply_path_overrides(base, matches);
    if let Some(plist) = matches.get_one::<String>("bundled_plist") {
        config.override_bundled_plist_name(plist.clone());
    }
    config
}

fn transport_anyhow(error: &McpTransportError) -> anyhow::Error {
    let kind = match error {
        McpTransportError::ApprovalRequired { label: _ } => "approval_required",
        McpTransportError::DaemonAlreadyRunning { path: _ } => "daemon_running",
        McpTransportError::SocketPathTooLong { path: _, limit: _ }
        | McpTransportError::UnsafePath { path: _, source: _ }
        | McpTransportError::Activation(_)
        | McpTransportError::Bridge(_)
        | McpTransportError::Service(_)
        | McpTransportError::Io {
            context: _,
            source: _,
        } => "transport",
    };
    let wrapped = CommandError::new(error.to_string()).kind(kind);
    anyhow::Error::new(wrapped)
}

fn report_transport_error(bin: &str, view: &View, error: &McpTransportError) -> ExitCode {
    let anyhow_err = transport_anyhow(error);
    let mut body = error_body::handler_error(bin, &anyhow_err);
    if let Some(failure) = CommandError::find(&anyhow_err)
        && let Some(kind) = failure.kind_name()
    {
        body = body.kind(kind);
    }
    let _ = view.write_error(&body);
    ExitCode::FAILURE
}

fn build_mcp_command<C>(app: &App<C>, root: &Command) -> Command {
    let mut cmd = Command::new("mcp")
        .bin_name(format!("{} mcp", app.bin))
        .about("Serve or bridge the Model Context Protocol (MCP) over a shared Unix socket")
        .arg(
            Arg::new("stdio")
                .long("stdio")
                .action(ArgAction::SetTrue)
                .conflicts_with("in_process")
                .help("Bridge stdin/stdout JSON-RPC to the shared MCP daemon socket (default)"),
        )
        .arg(
            Arg::new("in_process")
                .long("in-process")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["stdio", "socket", "runtime_dir"])
                .help("Run MCP directly in-process over stdin/stdout without opening any socket"),
        )
        .arg(socket_arg())
        .arg(runtime_dir_arg())
        .subcommand(build_serve_subcommand(&app.bin))
        .subcommand(build_install_subcommand(app))
        .subcommand(build_uninstall_subcommand(app));
    if let Some(version) = root.get_version() {
        cmd = cmd.version(version.to_owned());
    }
    if let Some(long_version) = root.get_long_version() {
        cmd = cmd.long_version(long_version.to_owned());
    }
    cmd
}

fn build_serve_subcommand(bin: &str) -> Command {
    Command::new("serve")
        .bin_name(format!("{bin} mcp serve"))
        .about("Run the shared Streamable HTTP MCP daemon on a private 0600 Unix socket")
        .arg(socket_arg())
        .arg(runtime_dir_arg())
        .arg(
            Arg::new("managed")
                .long("managed")
                .action(ArgAction::SetTrue)
                .help(
                    "Always bind a managed private socket instead of adopting a service-manager fd",
                ),
        )
        .arg(
            Arg::new("idle_timeout")
                .long("idle-timeout")
                .value_name("SECS")
                .value_parser(clap::value_parser!(u64))
                .help("Exit cleanly after SECS of zero active requests (0 disables idle exit)"),
        )
}

fn build_install_subcommand<C>(app: &App<C>) -> Command {
    let base = Command::new("install")
        .bin_name(format!("{} mcp install", app.bin))
        .about("Install the socket-activated MCP service (launchd / SMAppService / systemd --user)")
        .arg(socket_arg())
        .arg(runtime_dir_arg())
        .arg(
            Arg::new("program")
                .long("program")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Executable invoked by the service manager (defaults to current binary)"),
        )
        .arg(bundled_plist_arg());
    let base = OutputArgs::augment_args(base);
    app.formats.augment(base)
}

fn build_uninstall_subcommand<C>(app: &App<C>) -> Command {
    let base = Command::new("uninstall")
        .bin_name(format!("{} mcp uninstall", app.bin))
        .about("Uninstall the socket-activated MCP service and remove its socket")
        .arg(socket_arg())
        .arg(runtime_dir_arg())
        .arg(bundled_plist_arg());
    let base = OutputArgs::augment_args(base);
    app.formats.augment(base)
}

fn socket_arg() -> Arg {
    Arg::new("socket")
        .long("socket")
        .value_name("PATH")
        .value_parser(clap::value_parser!(PathBuf))
        .help("Explicit private Unix socket path")
}

fn runtime_dir_arg() -> Arg {
    Arg::new("runtime_dir")
        .long("runtime-dir")
        .value_name("DIR")
        .value_parser(clap::value_parser!(PathBuf))
        .help("Runtime root directory (<DIR>/<bin>/<bin>-mcp.sock)")
}

fn bundled_plist_arg() -> Arg {
    Arg::new("bundled_plist")
        .long("bundled-plist")
        .value_name("NAME")
        .help("macOS bundled agent plist name under Contents/Library/LaunchAgents/")
}

fn mcp_sub_argv(bin: &str, raw: &[OsString]) -> (Vec<OsString>, Vec<String>) {
    let mut sub_raw = Vec::with_capacity(raw.len().saturating_sub(1));
    sub_raw.push(OsString::from(format!("{bin} mcp")));
    sub_raw.extend(raw.iter().skip(2).cloned());
    let sub_words = sub_raw
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    (sub_raw, sub_words)
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::Path;

    use unixd::ActivationError;
    use unixd::mcp::BridgeError;
    use unixd::os::private::PathError;
    use unixd::service::InstallError;

    use super::*;
    use crate::color::ColorMode;
    use crate::format::JSON;

    #[test]
    fn transport_anyhow_assigns_structured_error_kinds_for_every_variant() {
        let cases = [
            (
                McpTransportError::ApprovalRequired {
                    label: "com.example.mcp".to_owned(),
                },
                "approval_required",
            ),
            (
                McpTransportError::DaemonAlreadyRunning {
                    path: PathBuf::from("/tmp/a.sock"),
                },
                "daemon_running",
            ),
            (
                McpTransportError::SocketPathTooLong {
                    path: PathBuf::from("/tmp/long.sock"),
                    limit: 100,
                },
                "transport",
            ),
            (
                McpTransportError::UnsafePath {
                    path: PathBuf::from("/tmp/bad"),
                    source: PathError::UnsafePath,
                },
                "transport",
            ),
            (
                McpTransportError::Activation(ActivationError::NotActivated),
                "transport",
            ),
            (
                McpTransportError::Bridge(BridgeError::Io(io::Error::from(
                    io::ErrorKind::NotFound,
                ))),
                "transport",
            ),
            (
                McpTransportError::Service(InstallError::InvalidUnitValue("Label".to_owned())),
                "transport",
            ),
            (
                McpTransportError::Io {
                    context: "testing",
                    source: io::Error::other("boom"),
                },
                "transport",
            ),
        ];

        for (error, expected_kind) in cases {
            let wrapped = transport_anyhow(&error);
            let found = CommandError::find(&wrapped).expect("wrapped error carries CommandError");
            assert_eq!(found.kind_name(), Some(expected_kind));
        }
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
}
