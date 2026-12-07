//! Zero-dependency roff `man(1)` generation and interactive TTY `$PAGER`
//! routing integration tests.

#[cfg(all(unix, feature = "describe", feature = "skill"))]
use std::io::Read as _;
use std::process::{Command as Process, Output, exit};
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use std::process::{ExitStatus, Stdio};
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use std::sync::mpsc;
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use std::thread;
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use std::time::Duration;
use std::{env, iter};

use clap::ValueEnum;
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use ctl_core::catalog::skill::{SkillProse, render_skill};
use ctl_core::catalog::{CommandExample, CommandMeta, ErrorKindDoc};
use ctl_core::man::{render_all, render_command, render_group, render_root};
use ctl_core::prelude::*;
use indoc::indoc;
#[cfg(all(unix, feature = "describe", feature = "skill"))]
use pty_process::{Size, blocking};
use serde::Serialize;

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Fast,
    Full,
}

/// Manage widgets.
///
/// Manage widgets safely.
///
/// .leading dot and 'quote' with C:\path and --flag-name.
#[derive(Parser)]
#[command(version = "2.4.0")]
struct ManCli {
    #[command(flatten)]
    output: OutputArgs,
    /// Global config path.
    #[arg(long, short = 'g', global = true, env = "WIDGET_CONFIG")]
    config: Option<String>,
    #[command(subcommand)]
    command: ManCommand,
}

#[derive(Subcommand)]
enum ManCommand {
    /// Inspect status.
    Status,
    /// Manage items.
    Item {
        #[command(subcommand)]
        action: ItemCommand,
    },
    /// Hidden debug tool.
    #[command(hide = true)]
    Secret,
}

#[derive(Subcommand)]
enum ItemCommand {
    /// Create a new item.
    #[command(visible_alias = "new")]
    Create {
        /// Item name.
        name: String,
        /// Creation mode.
        #[arg(long, short = 'm', value_enum, default_value_t = Mode::Fast, env = "WIDGET_MODE")]
        mode: Mode,
    },
}

#[derive(Serialize)]
struct Done {
    ok: bool,
}

impl Present for Done {
    fn present(&self) -> Document {
        Document::new().fields(Fields::new().row("ok", self.ok.to_string()))
    }
}

fn man_app() -> App<ManCli> {
    App::<ManCli>::new("widget")
        .view(|cli| cli.output.view())
        .command_meta(
            CommandMeta::new(["item", "create"])
                .example(CommandExample::new(
                    "Create a full item",
                    indoc! {"
                        widget item create demo \\
                          --mode full
                    "},
                ))
                .error(ErrorKindDoc::new(
                    "conflict",
                    3,
                    "An item with that name already exists.",
                )),
        )
}

#[test]
fn root_man_page_renders_standard_sections_and_escapes_roff() {
    let catalog = man_app().catalog();
    let page = render_root(&catalog);

    assert_eq!(page.file_name, "widget.1");
    assert_eq!(page.title, "WIDGET");
    assert_eq!(page.section, 1);

    let sections: Vec<&str> = page
        .content
        .lines()
        .filter(|line| line.starts_with(".SH "))
        .collect();
    assert_eq!(
        sections,
        vec![
            ".SH NAME",
            ".SH SYNOPSIS",
            ".SH DESCRIPTION",
            ".SH OPTIONS",
            ".SH COMMANDS",
            ".SH ENVIRONMENT",
            ".SH EXIT STATUS",
            ".SH SEE ALSO",
        ]
    );
    let lines: Vec<&str> = page.content.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some(".TH \"WIDGET\" 1 \"\" \"widget 2.4.0\" \"User Commands\"")
    );
    let required_lines = [
        "widget \\- Manage widgets.",
        "\\fBwidget\\fR [\\fIOPTIONS\\fR] <\\fICOMMAND\\fR>",
        "\\&.leading dot and \\*(Aqquote\\*(Aq with C:\\\\path and \\-\\-flag\\-name.",
        "\\fB\\-g\\fR, \\fB\\-\\-config\\fR \\fICONFIG\\fR",
        "[env: WIDGET_CONFIG]",
        "\\fBstatus\\fR",
        "\\fBitem\\fR",
        "\\fBWIDGET_CONFIG\\fR",
        "\\fBwidget\\-status\\fR(1), \\fBwidget\\-item\\fR(1)",
    ];
    for expected in required_lines {
        assert!(
            lines.iter().any(|line| *line == expected),
            "missing line {expected:?} in: {}",
            page.content
        );
    }
    assert!(!lines.iter().any(|line| *line == "\\fBsecret\\fR"));
}

#[test]
fn command_group_and_render_all_emit_subpages() {
    let catalog = man_app().catalog();

    let Some(group) = catalog.group(&["item"]) else {
        panic!("item group missing");
    };
    let group_page = render_group(&catalog, group);
    assert_eq!(group_page.file_name, "widget-item.1");
    let group_lines: Vec<&str> = group_page.content.lines().collect();
    for expected in [
        ".SH GLOBAL OPTIONS",
        "\\fBcreate\\fR",
        "\\fBwidget\\fR(1), \\fBwidget\\-item\\-create\\fR(1)",
    ] {
        assert!(
            group_lines.iter().any(|line| *line == expected),
            "missing group line {expected:?} in: {}",
            group_page.content
        );
    }

    let Some(entry) = catalog.command(&["item", "create"]) else {
        panic!("item create missing");
    };
    let cmd_page = render_command(&catalog, entry);
    assert_eq!(cmd_page.file_name, "widget-item-create.1");
    let cmd_lines: Vec<&str> = cmd_page.content.lines().collect();
    for expected in [
        "\\fBwidget item create\\fR [\\fIOPTIONS\\fR] \\fINAME\\fR",
        "[default: fast] [possible values: fast, full] [env: WIDGET_MODE]",
        "widget item create demo \\\\",
        "  \\-\\-mode full",
        "\\fB3\\fR (\\fIconflict\\fR)",
        "\\fBwidget\\fR(1), \\fBwidget\\-item\\fR(1)",
    ] {
        assert!(
            cmd_lines.iter().any(|line| *line == expected),
            "missing command line {expected:?} in: {}",
            cmd_page.content
        );
    }

    let all = render_all(&catalog);
    let files: Vec<&str> = all.iter().map(|page| page.file_name.as_str()).collect();
    assert_eq!(
        files,
        vec![
            "widget.1",
            "widget-item.1",
            "widget-status.1",
            "widget-item-create.1",
        ]
    );
}

#[test]
fn without_man_disables_builtin_man_verb() {
    let code = man_app()
        .without_man()
        .run_from(["widget", "man"], |_| Ok(Done { ok: true }));
    assert_eq!(code, ExitCode::from(2));
}

/// Environment marker distinguishing a child process in subprocess tests.
const CHILD: &str = "CTL_CORE_MAN_PAGER_CHILD";
const START: &str = "<<<BEGIN>>>";
const END: &str = "<<<END>>>";

fn is_child(test: &str) -> bool {
    env::var_os(CHILD).as_deref() == Some(test.as_ref())
}

fn run_man_cli(args: &[&str]) -> ExitCode {
    man_app().run_from(iter::once("widget").chain(args.iter().copied()), |_| {
        Ok(Done { ok: true })
    })
}

fn extract_framed(output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .skip_while(|line| !line.ends_with(START))
        .skip(1)
        .take_while(|line| *line != END)
        .collect();
    let mut joined = lines.join("\n");
    joined.push('\n');
    joined
}

#[expect(
    clippy::expect_used,
    reason = "test helper failure is the calling test failing"
)]
fn spawn_piped(test: &str, vars: &[(&str, &str)]) -> Output {
    let exact = format!("man_and_pager::{test}");
    let mut cmd = Process::new(env::current_exe().expect("test binary"));
    cmd.args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .env("TERM", "xterm");
    for name in [
        "CLICOLOR",
        "CLICOLOR_FORCE",
        "FORCE_COLOR",
        "NO_COLOR",
        "COLORTERM",
        "PAGER",
    ] {
        cmd.env_remove(name);
    }
    for (k, v) in vars {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn piped child")
}

#[cfg(all(unix, feature = "describe", feature = "skill"))]
#[expect(
    clippy::expect_used,
    reason = "test helper failure is the calling test failing"
)]
fn spawn_on_pty(test: &str, vars: &[(&str, &str)]) -> (ExitStatus, String) {
    let (pty, pts) = blocking::open().unwrap_or_else(|error| panic!("open pty: {error}"));
    pty.resize(Size::new(24, 100))
        .unwrap_or_else(|error| panic!("resize pty: {error}"));
    let exact = format!("man_and_pager::{test}");
    let mut cmd = blocking::Command::new(env::current_exe().expect("test binary"))
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .env("TERM", "xterm")
        .stdin(Stdio::null());
    for name in [
        "CLICOLOR",
        "CLICOLOR_FORCE",
        "FORCE_COLOR",
        "NO_COLOR",
        "COLORTERM",
        "PAGER",
    ] {
        cmd = cmd.env_remove(name);
    }
    for (k, v) in vars {
        cmd = cmd.env(k, v);
    }
    let mut child = cmd
        .spawn(pts)
        .unwrap_or_else(|error| panic!("spawn pty child: {error}"));
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(read @ 1..) = (&pty).read(&mut chunk) {
            buf.extend_from_slice(&chunk[..read]);
        }
        let _ = tx.send(buf);
    });
    let status = child
        .wait()
        .unwrap_or_else(|error| panic!("wait pty child: {error}"));
    let bytes = rx
        .recv_timeout(Duration::from_secs(20))
        .unwrap_or_else(|error| panic!("read pty output: {error}"));
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[expect(
    clippy::print_stdout,
    reason = "framing markers isolate child output from the test harness banner"
)]
#[test]
fn builtin_man_subcommand_outputs_root_subpage_and_errors() {
    const TEST: &str = "builtin_man_subcommand_outputs_root_subpage_and_errors";
    if is_child(TEST) {
        let mode = env::var("MAN_SUBTEST").unwrap_or_default();
        println!("{START}");
        let code = match mode.as_str() {
            "root" => run_man_cli(&["man"]),
            "sub" => run_man_cli(&["man", "item", "create"]),
            "missing" => run_man_cli(&["man", "nonexistent"]),
            "hidden" => run_man_cli(&["man", "secret"]),
            _ => ExitCode::FAILURE,
        };
        println!("{END}");
        exit(if code == ExitCode::SUCCESS { 0 } else { 2 });
    }

    let catalog = man_app().catalog();

    let root = spawn_piped(TEST, &[("MAN_SUBTEST", "root")]);
    assert!(root.status.success());
    assert_eq!(
        extract_framed(&String::from_utf8_lossy(&root.stdout)),
        render_root(&catalog).content
    );

    let sub = spawn_piped(TEST, &[("MAN_SUBTEST", "sub")]);
    assert!(sub.status.success());
    let Some(entry) = catalog.command(&["item", "create"]) else {
        panic!("item create missing");
    };
    assert_eq!(
        extract_framed(&String::from_utf8_lossy(&sub.stdout)),
        render_command(&catalog, entry).content
    );

    let missing = spawn_piped(TEST, &[("MAN_SUBTEST", "missing")]);
    assert_eq!(missing.status.code(), Some(2));

    let hidden = spawn_piped(TEST, &[("MAN_SUBTEST", "hidden")]);
    assert_eq!(hidden.status.code(), Some(2));
}

#[cfg(all(unix, feature = "describe", feature = "skill"))]
#[expect(
    clippy::print_stdout,
    reason = "framing markers isolate child output from the test harness banner"
)]
#[test]
fn piped_skill_and_describe_bypass_pager() {
    const TEST: &str = "piped_skill_and_describe_bypass_pager";
    if is_child(TEST) {
        let verb = env::var("VERB").unwrap_or_default();
        println!("{START}");
        let code = run_man_cli(&[&verb]);
        println!("{END}");
        assert_eq!(code, ExitCode::SUCCESS);
        return;
    }

    let catalog = man_app().catalog();
    let expected_skill = render_skill(&catalog, &SkillProse::new());

    let skill = spawn_piped(TEST, &[("VERB", "skill"), ("PAGER", "tr a-z A-Z")]);
    assert!(skill.status.success());
    assert_eq!(
        extract_framed(&String::from_utf8_lossy(&skill.stdout)),
        expected_skill
    );

    let desc = spawn_piped(TEST, &[("VERB", "describe"), ("PAGER", "tr a-z A-Z")]);
    assert!(desc.status.success());
    let desc_lines: Vec<String> = extract_framed(&String::from_utf8_lossy(&desc.stdout))
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        desc_lines.first().map(String::as_str),
        Some("command\tabout\thints\trequired")
    );
}

#[cfg(all(unix, feature = "describe", feature = "skill"))]
#[expect(
    clippy::print_stdout,
    reason = "framing markers isolate child output from the test harness banner"
)]
#[test]
fn tty_skill_and_describe_pipe_through_pager_but_json_bypasses_it() {
    const TEST: &str = "tty_skill_and_describe_pipe_through_pager_but_json_bypasses_it";
    if is_child(TEST) {
        let mode = env::var("PAGER_CASE").unwrap_or_default();
        println!("{START}");
        let code = match mode.as_str() {
            "skill" => run_man_cli(&["skill"]),
            "describe" => run_man_cli(&["describe", "--color", "never"]),
            "describe_json" => run_man_cli(&["describe", "--format", "json"]),
            "fallback" => run_man_cli(&["skill"]),
            _ => ExitCode::FAILURE,
        };
        println!("{END}");
        assert_eq!(code, ExitCode::SUCCESS);
        return;
    }

    let catalog = man_app().catalog();
    let expected_skill = render_skill(&catalog, &SkillProse::new());

    let (status, skill_tty) =
        spawn_on_pty(TEST, &[("PAGER_CASE", "skill"), ("PAGER", "tr a-z A-Z")]);
    assert!(status.success(), "{skill_tty}");
    assert_eq!(
        extract_framed(&skill_tty),
        expected_skill.to_ascii_uppercase()
    );

    let (status, desc_tty) =
        spawn_on_pty(TEST, &[("PAGER_CASE", "describe"), ("PAGER", "tr a-z A-Z")]);
    assert!(status.success(), "{desc_tty}");
    let desc_body = extract_framed(&desc_tty);
    assert_eq!(desc_body, desc_body.to_ascii_uppercase());
    assert!(
        desc_body
            .lines()
            .any(|line| line.trim().starts_with("STATUS")),
        "{desc_body}"
    );

    let (status, json_tty) = spawn_on_pty(
        TEST,
        &[("PAGER_CASE", "describe_json"), ("PAGER", "tr a-z A-Z")],
    );
    assert!(status.success(), "{json_tty}");
    let parsed: serde_json::Value = serde_json::from_str(&extract_framed(&json_tty))
        .unwrap_or_else(|error| panic!("valid lowercase JSON: {error}"));
    assert_eq!(parsed["name"], "widget");

    let (status, fallback_tty) = spawn_on_pty(
        TEST,
        &[
            ("PAGER_CASE", "fallback"),
            ("PAGER", "ctl-core-nonexistent-pager-binary-test"),
        ],
    );
    assert!(status.success(), "{fallback_tty}");
    assert_eq!(extract_framed(&fallback_tty), expected_skill);
}

#[test]
fn escape_preserves_multiline_paragraphs() {
    let catalog = man_app().catalog();
    let page = render_root(&catalog);
    let expected_block = indoc! {r#"
        .SH DESCRIPTION
        Manage widgets.
        .PP
        Manage widgets safely.
        .PP
        \&.leading dot and \*(Aqquote\*(Aq with C:\\path and \-\-flag\-name.
    "#};
    assert!(
        page.content.contains(expected_block),
        "description block: {}",
        page.content
    );
}
