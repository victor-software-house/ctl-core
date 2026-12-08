//! Tests for [`usage::HiddenCommands`] filtering and [`usage::take_with`].

use clap::{Command, Parser, Subcommand};
use ctl_core::usage;
use kdl::{KdlDocument, KdlValue};

fn hidden_command_tree() -> Command {
    Command::new("toy")
        .subcommand_required(true)
        .subcommand(Command::new("status").about("Show status"))
        .subcommand(
            Command::new("secret")
                .hide(true)
                .about("Hidden top-level command")
                .subcommand(Command::new("deep").about("Nested under hidden")),
        )
        .subcommand(
            Command::new("group")
                .about("Visible group")
                .subcommand(Command::new("show").about("Visible child"))
                .subcommand(Command::new("internal").hide(true).about("Hidden child")),
        )
}

fn cmd_names(document: &KdlDocument) -> Vec<String> {
    document
        .nodes()
        .iter()
        .filter(|node| node.name().value() == "cmd")
        .filter_map(|node| {
            node.entries()
                .first()?
                .value()
                .as_string()
                .map(str::to_owned)
        })
        .collect()
}

#[test]
fn hidden_commands_include_by_default_matches_spec() {
    let default_spec = usage::spec(hidden_command_tree(), "toy");
    let explicit_spec = usage::spec_with(
        hidden_command_tree(),
        "toy",
        usage::SpecOptions::new().hidden_commands(usage::HiddenCommands::Include),
    );
    assert_eq!(explicit_spec, default_spec);
    assert_eq!(
        usage::SpecOptions::new().hidden_commands_policy(),
        usage::HiddenCommands::Include
    );

    let document = KdlDocument::parse_v2(&explicit_spec).expect("include spec parses as KDL v2");
    assert_eq!(cmd_names(&document), vec!["status", "secret", "group"]);

    let secret = document
        .nodes()
        .iter()
        .find(|node| {
            node.name().value() == "cmd"
                && node
                    .entries()
                    .first()
                    .and_then(|entry| entry.value().as_string())
                    == Some("secret")
        })
        .expect("secret cmd exists");
    assert_eq!(secret.get("hide").and_then(KdlValue::as_bool), Some(true));
}

#[test]
fn hidden_commands_omit_drops_top_level_and_nested_hidden_subcommands() {
    let options = usage::SpecOptions::new().hidden_commands(usage::HiddenCommands::Omit);
    assert_eq!(
        options.hidden_commands_policy(),
        usage::HiddenCommands::Omit
    );

    let spec = usage::spec_with(hidden_command_tree(), "toy", options);
    let document = KdlDocument::parse_v2(&spec).expect("omit spec parses as KDL v2");
    assert_eq!(cmd_names(&document), vec!["status", "group"]);

    let group = document
        .nodes()
        .iter()
        .find(|node| {
            node.name().value() == "cmd"
                && node
                    .entries()
                    .first()
                    .and_then(|entry| entry.value().as_string())
                    == Some("group")
        })
        .expect("group cmd exists");
    let children = group.children().expect("group has children");
    assert_eq!(cmd_names(children), vec!["show"]);
}

#[test]
fn hidden_commands_omit_when_all_subcommands_hidden_drops_subcommand_settings() {
    let command = Command::new("toy")
        .subcommand_required(true)
        .disable_help_subcommand(true)
        .subcommand_help_heading("Actions")
        .subcommand_value_name("ACTION")
        .subcommand_negates_reqs(true)
        .args_conflicts_with_subcommands(true)
        .subcommand_precedence_over_arg(true)
        .subcommand(Command::new("secret").hide(true));
    let spec = usage::spec_with(
        command,
        "toy",
        usage::SpecOptions::new().hidden_commands(usage::HiddenCommands::Omit),
    );
    let document = KdlDocument::parse_v2(&spec).expect("all-hidden omit spec parses as KDL v2");
    assert!(cmd_names(&document).is_empty(), "all hidden cmds omitted");
    assert!(document.get("subcommand_required").is_none());
    assert!(document.get("disable_help_subcommand").is_none());
    assert!(document.get("subcommand_help_heading").is_none());
    assert!(document.get("subcommand_value_name").is_none());
    assert!(document.get("subcommand_negates_reqs").is_none());
    assert!(document.get("args_conflicts_with_subcommands").is_none());
    assert!(document.get("subcommand_precedence_over_arg").is_none());
}

#[test]
fn take_with_returns_none_without_flag_and_omits_hidden_when_requested() {
    #[derive(Parser)]
    #[command(name = "toy")]
    struct ToyCli {
        #[command(subcommand)]
        command: ToyCmd,
    }

    #[derive(Subcommand)]
    enum ToyCmd {
        Visible,
        #[command(hide = true)]
        Hidden,
    }

    assert!(
        usage::take_with::<ToyCli>(
            "toy",
            usage::SpecOptions::new().hidden_commands(usage::HiddenCommands::Omit),
        )
        .is_none()
    );
    assert!(usage::take::<ToyCli>("toy").is_none());
}
