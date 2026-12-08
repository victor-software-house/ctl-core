use std::ffi::OsString;

use clap::{Args, CommandFactory, Parser, Subcommand};

use super::{EnvPrefix, env_name, env_under_flags};

#[derive(Parser)]
#[command(env_prefix = "TOYCTL_UNIT")]
struct Toy {
    #[arg(long, global = true)]
    format: Option<String>,
    #[arg(long)]
    no_color: bool,
    #[arg(long, hide = true)]
    secret: bool,
    #[arg(long, env = "OWN_NAME")]
    token: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Prepare(PrepareArgs),
    Group {
        #[command(subcommand)]
        command: Nested,
    },
}

#[derive(Args)]
struct PrepareArgs {
    #[arg(short = 'c', long)]
    config: Option<String>,
    path: Option<String>,
}

#[derive(Subcommand)]
enum Nested {
    Show {
        #[arg(long)]
        dry_run: bool,
    },
}

fn env_of(command: &clap::Command, id: &str) -> Option<String> {
    command
        .get_arguments()
        .find(|arg| arg.get_id() == id)
        .and_then(|arg| arg.get_env())
        .map(|name| name.to_string_lossy().into_owned())
}

#[test]
fn a_long_name_becomes_the_prefixed_variable() {
    assert_eq!(env_name("VERCTL", "dry-run"), "VERCTL_DRY_RUN");
    assert_eq!(env_name("QCTL", "config"), "QCTL_CONFIG");
}

#[test]
fn every_eligible_long_option_is_bound_at_every_depth() {
    let command = Toy::command();
    assert_eq!(
        env_of(&command, "format").as_deref(),
        Some("TOYCTL_UNIT_FORMAT")
    );
    let prepare = command.find_subcommand("prepare").unwrap();
    assert_eq!(
        env_of(prepare, "config").as_deref(),
        Some("TOYCTL_UNIT_CONFIG")
    );
    let show = command
        .find_subcommand("group")
        .and_then(|group| group.find_subcommand("show"))
        .unwrap();
    assert_eq!(
        env_of(show, "dry_run").as_deref(),
        Some("TOYCTL_UNIT_DRY_RUN")
    );
}

#[test]
fn negations_hidden_positional_and_declared_options_keep_their_shape() {
    let command = Toy::command();
    assert_eq!(env_of(&command, "no_color"), None);
    assert_eq!(env_of(&command, "secret"), None);
    assert_eq!(env_of(&command, "token").as_deref(), Some("OWN_NAME"));
    let prepare = command.find_subcommand("prepare").unwrap();
    assert_eq!(env_of(prepare, "path"), None);
}

#[test]
fn a_global_option_that_conflicts_with_a_group_parses() {
    let command = clap::Command::new("toy")
        .arg(
            clap::Arg::new("quiet")
                .long("quiet")
                .global(true)
                .action(clap::ArgAction::SetTrue)
                .conflicts_with("loud"),
        )
        .arg(
            clap::Arg::new("verbose")
                .long("verbose")
                .action(clap::ArgAction::SetTrue),
        )
        .group(clap::ArgGroup::new("loud").arg("verbose"))
        .env_prefix("TOYCTL_GROUP_UNIT");
    let raw = ["toy", "--quiet"].map(OsString::from);
    let matches = env_under_flags(command, &raw)
        .unwrap()
        .try_get_matches_from(&raw)
        .unwrap();
    assert!(matches.get_flag("quiet"));
}

#[test]
fn a_command_without_the_attribute_binds_nothing() {
    let command = clap::Command::new("bare").arg(clap::Arg::new("format").long("format"));
    assert_eq!(env_of(&command, "format"), None);
    let bound = command.env_prefix("BARE");
    assert_eq!(env_of(&bound, "format").as_deref(), Some("BARE_FORMAT"));
}
