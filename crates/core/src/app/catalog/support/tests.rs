use super::*;
use crate::catalog::Exposure;
#[cfg(feature = "usage")]
use crate::usage::{HiddenCommands, SpecOptions};

#[test]
fn cli_visibility_hides_commands_with_cli_false() {
    let mut command = Command::new("toy")
        .subcommand(Command::new("status"))
        .subcommand(Command::new("internal"));
    let meta = [CommandMeta::new(["internal"]).expose(Exposure::all().hide_from_cli())];
    apply_cli_visibility(&mut command, &meta);
    assert!(
        command
            .find_subcommand("internal")
            .expect("internal exists")
            .is_hide_set(),
        "hide_from_cli sets hide on subcommand"
    );
    assert!(
        !command
            .find_subcommand("status")
            .expect("status exists")
            .is_hide_set(),
        "status stays visible"
    );
}

#[cfg(feature = "usage")]
#[test]
fn usage_options_omits_hidden_and_exposure_hidden_subcommands() {
    let mut command = Command::new("toy")
        .subcommand(Command::new("status"))
        .subcommand(Command::new("secret").hide(true))
        .subcommand(Command::new("internal"));
    let app = App::<()>::new("toy")
        .command_meta(CommandMeta::new(["internal"]).expose(Exposure::all().hide_from_usage_spec()))
        .usage_options(SpecOptions::new().hidden_commands(HiddenCommands::Omit));
    apply_usage_visibility(&mut command, &app.command_meta);
    let rendered = (app.render_usage)(command, "toy");
    let cmds: Vec<&str> = rendered
        .lines()
        .filter_map(|line| line.strip_prefix("cmd "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert_eq!(cmds, vec!["status"]);
}
