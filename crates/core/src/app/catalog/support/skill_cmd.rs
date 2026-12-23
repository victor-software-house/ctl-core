//! Built-in `<cli> skill` subcommand parsing, format dispatch, and error
//! suggestions.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::process::ExitCode;

use clap::{Arg, ArgAction, Command, CommandFactory, Parser};

use super::{USAGE_EXIT, builtin_sub_argv, copy_version, try_emit_builtin_help};
use crate::app::error_body::similarity;
use crate::app::{App, CommandError};
use crate::catalog::skill::SkillDoc;
use crate::color::ColorMode;
use crate::document::Document;
use crate::format::PRETTY;
use crate::parser;
use crate::view::{self, View};

#[derive(Clone, Copy, Eq, PartialEq)]
enum SkillRenderFormat {
    Markdown,
    Pretty,
}

pub(in crate::app) fn try_run_skill<C>(
    app: &App<C>,
    command: &Command,
    raw: &[OsString],
    words: &[String],
) -> Option<ExitCode>
where
    C: Parser + CommandFactory,
{
    if !app.skill_enabled.is_enabled()
        || words.get(1).map(String::as_str) != Some("skill")
        || command.find_subcommand("skill").is_some()
    {
        return None;
    }
    let skill_cmd = build_skill_command(&app.bin, command);
    let (sub_raw, sub_words) = builtin_sub_argv(&app.bin, "skill", raw);
    let raw_view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
    if let Some(code) = try_emit_builtin_help(app, &skill_cmd, &sub_words, &raw_view) {
        return Some(code);
    }
    let parse_cmd = parser::apply_defaults(skill_cmd.clone());
    let matches = match parse_cmd.try_get_matches_from(&sub_raw) {
        Ok(matches) => matches,
        Err(error) => {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Never));
            return Some(app.clap_error(&error, &view, &sub_words, &skill_cmd, None));
        }
    };
    let catalog = app.catalog();
    let format_choice = matches.get_one::<String>("format").map(String::as_str);
    let skill_format = match format_choice {
        Some("pretty") => SkillRenderFormat::Pretty,
        Some("markdown") | None => SkillRenderFormat::Markdown,
        Some(_) => {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
            let error = anyhow::Error::new(
                CommandError::new("unsupported skill format; use `pretty` or `markdown`")
                    .exit_code(USAGE_EXIT)
                    .code("usage"),
            );
            return Some(app.failed(&view, &error));
        }
    };
    let rendered = if matches.get_flag("stub") {
        app.skill_doc.render_stub(&catalog)
    } else if matches.get_flag("topics") {
        let doc = app.skill_doc.topics_index_document(&catalog);
        render_skill_doc(app, &doc, skill_format)
    } else if matches.get_flag("full") {
        if matches.get_flag("frontmatter") {
            app.skill_doc.render_full_with_frontmatter(&catalog)
        } else {
            let doc = app.skill_doc.full_document(&catalog);
            render_skill_doc(app, &doc, skill_format)
        }
    } else if let Some(topic) = matches.get_one::<String>("topic") {
        let Some(doc) = app.skill_doc.topic_document(&catalog, topic) else {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
            let message = unknown_topic_message(&app.bin, topic, &app.skill_doc);
            let error = anyhow::Error::new(
                CommandError::new(message)
                    .exit_code(USAGE_EXIT)
                    .code("usage"),
            );
            return Some(app.failed(&view, &error));
        };
        render_skill_doc(app, &doc, skill_format)
    } else if matches.get_flag("frontmatter") {
        app.skill_doc.render_guide_with_frontmatter(&catalog)
    } else {
        let doc = app.skill_doc.guide_document(&catalog);
        render_skill_doc(app, &doc, skill_format)
    };
    Some(app.written(
        view::pager::write_paged(rendered.as_bytes()),
        ExitCode::SUCCESS,
    ))
}

fn render_skill_doc<C>(app: &App<C>, document: &Document, format: SkillRenderFormat) -> String {
    match format {
        SkillRenderFormat::Pretty => {
            let view = app.configured_view(View::new(&PRETTY, ColorMode::Auto));
            view.render_options()
                .render_for(ctl_term::Stream::Stdout, document)
        }
        SkillRenderFormat::Markdown => document.to_markdown(),
    }
}

fn build_skill_command(bin: &str, root: &Command) -> Command {
    copy_version(
        Command::new("skill")
            .bin_name(format!("{bin} skill"))
            .about("Print the progressive agent skill guide or a deep-dive topic")
            .arg(
                Arg::new("topic")
                    .value_name("TOPIC")
                    .help("Deep-dive topic slug to print")
                    .conflicts_with_all(["stub", "frontmatter", "full", "topics"]),
            )
            .arg(
                Arg::new("stub")
                    .long("stub")
                    .help("Emit the portable Tier 1 SKILL.md stub with agentskills.io frontmatter")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["frontmatter", "full", "topics"]),
            )
            .arg(
                Arg::new("frontmatter")
                    .long("frontmatter")
                    .help("Prepend agentskills.io YAML frontmatter to the live guide")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "topics"]),
            )
            .arg(
                Arg::new("full")
                    .long("full")
                    .help("Emit the live guide expanded with per-command inputs and every topic")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "topics"]),
            )
            .arg(
                Arg::new("topics")
                    .long("topics")
                    .help("List available deep-dive skill topics")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["stub", "frontmatter", "full"]),
            )
            .arg(
                Arg::new("format")
                    .short('f')
                    .long("format")
                    .value_name("FORMAT")
                    .help("Render format (`pretty` or `markdown`)")
                    .value_parser(["pretty", "markdown"])
                    .conflicts_with_all(["stub", "frontmatter"]),
            ),
        root,
    )
}

fn unknown_topic_message(bin: &str, query: &str, doc: &SkillDoc) -> String {
    let suggestions = doc.suggest_topics(query);
    let mut message = if suggestions.is_empty() {
        format!("unknown skill topic `{query}`")
    } else {
        format!(
            "unknown skill topic `{query}`; did you mean {}?",
            similarity::format_backtick_suggestions(&suggestions)
        )
    };
    if doc.topics().is_empty() {
        let _ = write!(message, "; `{bin}` registers no deep-dive topics");
    } else {
        let names: Vec<&str> = doc.topics().iter().map(|item| item.slug.as_str()).collect();
        let _ = write!(message, " (available: {})", names.join(", "));
    }
    message
}
