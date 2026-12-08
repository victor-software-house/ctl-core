use clap::{CommandFactory, Parser};

use super::{mount_directives, mount_line, spec, spec_bin};

#[derive(Parser)]
#[command(name = "toy")]
struct Toy {
    #[command(subcommand)]
    command: ToyCommand,
}

#[derive(clap::Subcommand)]
enum ToyCommand {
    Status,
    Check,
}

#[test]
fn spec_bin_reads_equals_and_bare() {
    assert_eq!(spec_bin(["--usage-spec"], "qctl").as_deref(), Some("qctl"));
    assert_eq!(spec_bin(["--usage-spec=q"], "qctl").as_deref(), Some("q"));
    assert_eq!(spec_bin(["status"], "qctl"), None);
    assert_eq!(spec_bin(["status", "--", "--usage-spec"], "qctl"), None);
    assert_eq!(
        spec_bin(["--usage-spec=q", "--", "status"], "qctl").as_deref(),
        Some("q")
    );
}

#[test]
fn spec_names_the_mounted_bin() {
    let text = spec(Toy::command(), "q");
    let missing: Vec<_> = ["name", "status"]
        .into_iter()
        .filter(|needle| !text.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {text}");
}

#[test]
fn mount_line_is_the_mise_bootstrap() {
    assert_eq!(
        mount_line("q"),
        r#"#USAGE mount "mise run --quiet q -- --usage-spec=q""#
    );
}

#[test]
fn mount_directives_end_with_the_mount_line() {
    let directives = mount_directives("q");
    assert_eq!(
        directives.lines().collect::<Vec<_>>(),
        [
            "#MISE raw=true",
            "#MISE raw_args=true",
            mount_line("q").as_str()
        ]
    );
}
