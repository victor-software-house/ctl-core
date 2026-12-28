//! The toy CLI whose `.text` size `check:size` holds to a budget at each
//! feature tier.
//!
//! One status command, built nine ways: `cli` parses and prints, `help` adds
//! ctl-core's help, `view` presents a document through a view, and `app` runs
//! the whole lifecycle. `usage` adds the app's answer to mise's
//! `--usage-spec`, `input` loads and validates across every format,
//! `input-toml` reads a TOML queue file with no YAML crate and no garde,
//! `input-json` reads a JSON one, and `input-jsonc` reads a JSONC one with no
//! parser crate and no garde. The budgets and the features of each tier are in
//! `[workspace.metadata.size]` of the root `Cargo.toml`.
//!
//! ```text
//! cargo build --release --package ctl-core --example size --no-default-features --features app
//! ```

#[cfg(all(feature = "mcp", not(feature = "mcp-unixd")))]
use std::env;
#[cfg(not(feature = "view"))]
use std::io::{self, Write as _};
#[cfg(all(
    feature = "app",
    any(
        feature = "input",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    )
))]
use std::path::Path;

#[cfg(feature = "diagnostics")]
use ctl_core::diagnostic::render_diagnostic;
#[cfg(feature = "forge-github")]
use ctl_core::forge::github::{GitHubClient, GitHubConfig};
#[cfg(feature = "git-push")]
use ctl_core::git::{AllowedHosts as GitAllowedHosts, parse_remote};
#[cfg(all(feature = "help", not(feature = "view")))]
use ctl_core::help;
#[cfg(all(
    feature = "app",
    any(
        feature = "input",
        feature = "input-json",
        feature = "input-jsonc",
        feature = "input-toml"
    )
))]
use ctl_core::input::{Input, InputError};
#[cfg(feature = "mcp-unixd")]
use ctl_core::mcp::unixd::McpDaemonConfig;
use ctl_core::prelude::*;

#[derive(Parser)]
#[command(version, about = "toy")]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show status.
    Status {
        /// Name to show.
        name: Option<String>,
    },
}

#[cfg(feature = "view")]
#[derive(serde::Serialize)]
struct Status {
    name: String,
    pending: usize,
}

#[cfg(feature = "view")]
impl Present for Status {
    fn present(&self) -> Document {
        Document::new()
            .fields(
                Fields::new()
                    .row("name", self.name.clone())
                    .row("pending", self.pending.to_string()),
            )
            .table(
                Table::new(["id", "title"])
                    .row(["T-1", "first row"])
                    .row(["T-2", "second row"]),
            )
    }
}

/// The queue file the `input` tier loads.
#[cfg(all(feature = "app", feature = "input"))]
#[derive(serde::Deserialize, garde::Validate)]
struct Queue {
    #[garde(length(min = 1))]
    prefix: String,
    #[garde(skip)]
    #[serde(default)]
    pending: Vec<String>,
}

/// The queue file the `input-toml` tier reads, with no validation.
#[cfg(all(feature = "app", feature = "input-toml", not(feature = "input")))]
#[derive(serde::Deserialize)]
struct Queue {
    #[serde(default)]
    pending: Vec<String>,
}

/// The queue file the `input-json` or `input-jsonc` tier reads, with no
/// validation.
#[cfg(all(
    feature = "app",
    any(feature = "input-json", feature = "input-jsonc"),
    not(any(feature = "input", feature = "input-toml"))
))]
#[derive(serde::Deserialize)]
struct Queue {
    #[serde(default)]
    pending: Vec<String>,
}

#[cfg(feature = "app")]
fn main() -> ExitCode {
    let app = App::<Cli>::new("toy").view(|cli| cli.output.view());
    #[cfg(feature = "usage")]
    let app = app.mounted_as("toy");
    let execute = |cli: Cli| {
        let Command::Status { name } = cli.command;
        #[cfg(any(
            feature = "input",
            feature = "input-json",
            feature = "input-jsonc",
            feature = "input-toml"
        ))]
        let pending = pending()?;
        #[cfg(not(any(
            feature = "input",
            feature = "input-json",
            feature = "input-jsonc",
            feature = "input-toml"
        )))]
        let pending = 1;
        #[cfg(feature = "diagnostics")]
        let _ = render_diagnostic(
            &Diagnostic::builder()
                .code("toy.status.invalid")
                .title("invalid status configuration")
                .source(
                    SourceText::builder()
                        .name("toy.toml")
                        .text("port = 0\n")
                        .build(),
                )
                .span(
                    LabeledSpan::builder()
                        .source("toy.toml")
                        .range(7..8)
                        .label("port must be positive")
                        .build(),
                )
                .help("set `port` to a value between 1 and 65535")
                .build(),
            DiagnosticRenderConfig::new(),
        );
        #[cfg(feature = "git-push")]
        let _ = (
            parse_remote("https://github.com/acme/app.git"),
            GitAllowedHosts::new(["github.com"]),
        );
        #[cfg(feature = "forge-github")]
        let _ = GitHubClient::new(&GitHubConfig::default());
        Ok(Status {
            name: name.unwrap_or_default(),
            pending,
        })
    };
    #[cfg(feature = "mcp-unixd")]
    {
        let daemon = McpDaemonConfig::builder().socket_name("mcp").build();
        app.mcp_daemon(daemon).run_mcp(execute)
    }
    #[cfg(all(feature = "mcp", not(feature = "mcp-unixd")))]
    {
        if env::var_os("TOY_MCP").is_some() {
            return app
                .mcp_server(execute)
                .serve_stdio()
                .map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS);
        }
        app.run(execute)
    }
    #[cfg(not(feature = "mcp"))]
    {
        app.run(execute)
    }
}

/// The number of pending rows in `tasks.yaml`.
#[cfg(all(feature = "app", feature = "input"))]
fn pending() -> Result<usize, InputError> {
    let queue: Queue = Input::read(Path::new("tasks.yaml"))?.load()?;
    Ok(queue.pending.len())
}

/// The number of pending rows in `tasks.toml`.
#[cfg(all(feature = "app", feature = "input-toml", not(feature = "input")))]
fn pending() -> Result<usize, InputError> {
    let queue: Queue = Input::open(Path::new("tasks.toml"))?.parse()?;
    Ok(queue.pending.len())
}

/// The number of pending rows in `tasks.json`.
#[cfg(all(
    feature = "app",
    feature = "input-json",
    not(any(feature = "input", feature = "input-toml"))
))]
fn pending() -> Result<usize, InputError> {
    let queue: Queue = Input::open(Path::new("tasks.json"))?.parse()?;
    Ok(queue.pending.len())
}

/// The number of pending rows in `tasks.jsonc`.
#[cfg(all(
    feature = "app",
    feature = "input-jsonc",
    not(any(feature = "input", feature = "input-toml", feature = "input-json"))
))]
fn pending() -> Result<usize, InputError> {
    let queue: Queue = Input::open(Path::new("tasks.jsonc"))?.parse()?;
    Ok(queue.pending.len())
}

#[cfg(all(feature = "view", not(feature = "app")))]
fn main() -> ExitCode {
    let cli = Cli::parse();
    let view = cli.output.view();
    let Command::Status { name } = cli.command;
    view.show(&Status {
        name: name.unwrap_or_default(),
        pending: 1,
    })
    .unwrap_or(ExitCode::FAILURE)
}

#[cfg(all(feature = "help", not(feature = "view")))]
fn main() -> ExitCode {
    if help::try_emit::<Cli>().unwrap_or(false) {
        return ExitCode::SUCCESS;
    }
    print_status()
}

#[cfg(not(any(feature = "help", feature = "view")))]
fn main() -> ExitCode {
    print_status()
}

/// Parses the command line and prints the name and the output format, for the
/// tiers below `view`.
#[cfg(not(feature = "view"))]
fn print_status() -> ExitCode {
    let cli = Cli::parse();
    let Command::Status { name } = cli.command;
    writeln!(
        io::stdout(),
        "{} {:?}",
        name.unwrap_or_default(),
        cli.output.format
    )
    .map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS)
}
