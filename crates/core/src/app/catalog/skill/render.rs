//! Deterministic Markdown renderers for Tier 1 stubs, Tier 2 live guides,
//! Tier 3 topics, and `--full` expanded guides.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use indoc::formatdoc;
use serde_json::Value;

use super::{SkillDoc, SkillPart, SkillSentinel, SkillTopic};
use crate::catalog::{CommandCatalog, CommandEntry, ErrorKindDoc, format_hints, required_names};

/// Whether a Tier 2 guide begins with YAML frontmatter.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum FrontmatterInclusion {
    Omit,
    Include,
}

/// Whether command inputs are summarized compactly or expanded per command.
#[derive(Clone, Copy, Eq, PartialEq)]
enum CommandDetail {
    Compact,
    Expanded,
}

/// Render Tier 1 portable `SKILL.md` stub with independent `stub-version` and
/// zero binary version.
pub(crate) fn render_stub(catalog: &CommandCatalog, doc: &SkillDoc) -> String {
    let frontmatter = doc.frontmatter.resolve_for_render(
        &catalog.name,
        catalog.about.as_deref(),
        Some(&doc.stub_version),
    );
    let bin = &catalog.name;
    let mut out = String::new();
    frontmatter.write_yaml(&mut out);
    out.push('\n');
    let _ = writeln!(out, "# {}", frontmatter.name);
    out.push('\n');
    let intro = doc
        .stub_intro
        .as_deref()
        .unwrap_or(&frontmatter.description);
    let _ = writeln!(out, "{intro}");
    out.push('\n');
    let sentinel_prefix = stub_sentinel_prefix(bin, &doc.sentinel);
    let instructions = formatdoc! {
        r#"## Live guide

        Run `{bin} skill` directly with no pipe (`head`, `tail`, `grep`, `sed`, `awk`) to load the current CLI guide.
        The live guide is already progressively disclosed and token-budgeted; read it in full rather than slicing it.
        {sentinel_line}
        If your tool output is truncated, write to a temporary file and read it in chunks:

        ```sh
        {bin} skill > "${{TMPDIR:-/tmp}}/{bin}-skill.md"
        ```"#,
        sentinel_line = sentinel_prefix.map_or_else(
            String::new,
            |marker| format!("Verify the output ends with `{marker}` so you know nothing was truncated.")
        ),
    };
    out.push_str(instructions.trim_end());
    let _ = writeln!(out);
    let _ = writeln!(out);
    let _ = writeln!(out, "## Deep dives and exact schemas");
    out.push('\n');
    if !doc.topics.is_empty() {
        let _ = writeln!(
            out,
            "- Run `{bin} skill <topic>` (or `{bin} skill --topics`) for deep-dive reference guides."
        );
    }
    let _ = writeln!(
        out,
        "- Run `{bin} describe <command> --json` or `{bin} <command> --help` for exact flags, defaults, and input schemas."
    );

    if !doc.references.is_empty() {
        out.push('\n');
        let _ = writeln!(out, "## Offline references");
        out.push('\n');
        for reference in &doc.references {
            let _ = writeln!(out, "- [{}]({})", reference.title, reference.path);
        }
    }
    out
}

/// Render Tier 2 compact live guide.
pub(crate) fn render_guide(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
) -> String {
    render_guide_body(catalog, doc, frontmatter_mode, CommandDetail::Compact)
}

/// Render `--full` guide combining Tier 2, per-command input tables, and every
/// Tier 3 topic body.
pub(crate) fn render_full(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
) -> String {
    let mut out = render_guide_body(catalog, doc, frontmatter_mode, CommandDetail::Expanded);
    if !doc.topics.is_empty() {
        let sentinel = guide_sentinel(&catalog.name, catalog.version.as_deref(), &doc.sentinel);
        if let Some(marker) = &sentinel
            && let Some(stripped) = out.trim_end().strip_suffix(marker.as_str())
        {
            out = format!("{}\n", stripped.trim_end());
        }
        for topic in &doc.topics {
            out.push('\n');
            let _ = writeln!(out, "## Topic: {}", topic.slug);
            out.push('\n');
            let _ = writeln!(out, "{}", topic.summary);
            out.push('\n');
            out.push_str(topic.body.trim());
            out.push('\n');
        }
        if let Some(marker) = sentinel {
            out.push('\n');
            let _ = writeln!(out, "{marker}");
        }
    }
    out
}

/// Render one Tier 3 topic guide.
pub(crate) fn render_topic(catalog: &CommandCatalog, doc: &SkillDoc, topic: &SkillTopic) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {} skill: {}", catalog.name, topic.slug);
    out.push('\n');
    let _ = writeln!(out, "{}", topic.summary);
    out.push('\n');
    out.push_str(topic.body.trim());
    out.push('\n');
    if let Some(marker) = topic_sentinel(
        &catalog.name,
        topic.slug.as_str(),
        catalog.version.as_deref(),
        &doc.sentinel,
    ) {
        out.push('\n');
        let _ = writeln!(out, "{marker}");
    }
    out
}

/// Render the topic index for `<cli> skill --topics`.
pub(crate) fn render_topics_index(catalog: &CommandCatalog, doc: &SkillDoc) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {} skill topics", catalog.name);
    out.push('\n');
    if doc.topics.is_empty() {
        let _ = writeln!(out, "No deep-dive topics are registered.");
        return out;
    }
    write_topics_table(&mut out, &catalog.name, &doc.topics);
    out
}

fn render_guide_body(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
    detail: CommandDetail,
) -> String {
    let frontmatter =
        doc.frontmatter
            .resolve_for_render(&catalog.name, catalog.about.as_deref(), None);
    let mut out = String::new();
    if frontmatter_mode == FrontmatterInclusion::Include {
        frontmatter.write_yaml(&mut out);
        out.push('\n');
    }
    let _ = writeln!(out, "# {}", frontmatter.name);
    out.push('\n');
    let _ = writeln!(out, "{}", frontmatter.description);

    let commands: Vec<&CommandEntry> = catalog.skill_commands().collect();
    let mut placed_commands = false;
    let mut placed_examples = false;
    let mut placed_environment = false;
    let mut placed_errors = false;
    let mut placed_topics = false;

    for part in &doc.parts {
        match part {
            SkillPart::Markdown { heading, body } => {
                out.push('\n');
                let _ = writeln!(out, "## {heading}");
                out.push('\n');
                out.push_str(body.trim());
                out.push('\n');
            }
            SkillPart::Commands => {
                placed_commands = true;
                write_commands_section(&mut out, catalog, &commands, detail);
            }
            SkillPart::Examples => {
                placed_examples = true;
                write_examples_section(&mut out, doc, &commands);
            }
            SkillPart::Environment => {
                placed_environment = true;
                write_environment_section(&mut out, catalog);
            }
            SkillPart::Errors => {
                placed_errors = true;
                write_errors_section(&mut out, &commands);
            }
            SkillPart::Topics => {
                placed_topics = true;
                write_topics_section(&mut out, &catalog.name, &doc.topics);
            }
        }
    }

    if !placed_commands && !doc.omitted.commands {
        write_commands_section(&mut out, catalog, &commands, detail);
    }
    if !placed_examples && !doc.omitted.examples {
        write_examples_section(&mut out, doc, &commands);
    }
    if !placed_environment && !doc.omitted.environment {
        write_environment_section(&mut out, catalog);
    }
    if !placed_errors && !doc.omitted.errors {
        write_errors_section(&mut out, &commands);
    }
    if !placed_topics && !doc.omitted.topics {
        write_topics_section(&mut out, &catalog.name, &doc.topics);
    }

    if let Some(marker) = guide_sentinel(&catalog.name, catalog.version.as_deref(), &doc.sentinel) {
        out.push('\n');
        let _ = writeln!(out, "{marker}");
    }
    out
}

fn write_commands_section(
    out: &mut String,
    catalog: &CommandCatalog,
    commands: &[&CommandEntry],
    detail: CommandDetail,
) {
    out.push('\n');
    let _ = writeln!(out, "## Commands");
    out.push('\n');
    if commands.is_empty() {
        let _ = writeln!(out, "No public commands are registered.");
        return;
    }
    let has_aliases = commands
        .iter()
        .any(|entry| !entry.visible_aliases.is_empty());
    if has_aliases {
        let _ = writeln!(out, "| Command | Aliases | Summary | Hints |");
        let _ = writeln!(out, "| --- | --- | --- | --- |");
    } else {
        let _ = writeln!(out, "| Command | Summary | Hints |");
        let _ = writeln!(out, "| --- | --- | --- |");
    }
    for entry in commands {
        let summary = entry.about.as_deref().unwrap_or("");
        if has_aliases {
            let aliases = if entry.visible_aliases.is_empty() {
                "-".to_owned()
            } else {
                entry
                    .visible_aliases
                    .iter()
                    .map(|alias| format!("`{alias}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} |",
                entry.invocation(&catalog.name),
                aliases,
                escape_cell(summary),
                format_hints(entry.hints),
            );
        } else {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} |",
                entry.invocation(&catalog.name),
                escape_cell(summary),
                format_hints(entry.hints),
            );
        }
    }
    out.push('\n');
    let _ = writeln!(
        out,
        "Run `{} describe <command> --json` or `{} <command> --help` for exact flags, defaults, and input schemas.",
        catalog.name, catalog.name
    );
    if detail == CommandDetail::Expanded {
        write_expanded_inputs(out, &catalog.name, commands);
    }
}

fn write_expanded_inputs(out: &mut String, bin: &str, commands: &[&CommandEntry]) {
    let with_inputs: Vec<(&CommandEntry, &serde_json::Map<String, Value>)> = commands
        .iter()
        .filter_map(|entry| {
            let props = entry
                .input_schema
                .get("properties")
                .and_then(Value::as_object)?;
            (!props.is_empty()).then_some((*entry, props))
        })
        .collect();
    if with_inputs.is_empty() {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## Inputs");
    for (entry, props) in with_inputs {
        let required = required_names(&entry.input_schema);
        out.push('\n');
        let _ = writeln!(out, "### `{}`", entry.invocation(bin));
        out.push('\n');
        let _ = writeln!(out, "| Key | Type | Required | Details |");
        let _ = writeln!(out, "| --- | --- | --- | --- |");
        let sorted: BTreeMap<&String, &Value> = props.iter().collect();
        for (key, schema) in sorted {
            let kind = schema
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("string");
            let req = if required.contains(&key.as_str()) { "yes" } else { "no" };
            let details = format_property_details(schema);
            let _ = writeln!(
                out,
                "| `{key}` | `{kind}` | {req} | {} |",
                escape_cell(&details),
            );
        }
    }
}

fn format_property_details(schema: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(desc) = schema.get("description").and_then(Value::as_str) {
        parts.push(desc.to_owned());
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        let names: Vec<&str> = choices.iter().filter_map(Value::as_str).collect();
        if !names.is_empty() {
            parts.push(format!("choices: {}", names.join(", ")));
        }
    }
    if let Some(default) = schema.get("default") {
        parts.push(format!("default: {default}"));
    }
    parts.join("; ")
}

fn write_examples_section(out: &mut String, doc: &SkillDoc, commands: &[&CommandEntry]) {
    let mut rows: Vec<(&str, &str)> = doc
        .examples
        .iter()
        .map(|example| (example.summary.as_str(), example.invocation.as_str()))
        .collect();
    for entry in commands {
        for example in &entry.examples {
            rows.push((example.summary.as_str(), example.invocation.as_str()));
        }
    }
    if rows.is_empty() {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## Examples");
    out.push('\n');
    let _ = writeln!(out, "```sh");
    for (summary, invocation) in rows {
        if !summary.trim().is_empty() {
            let _ = writeln!(out, "# {}", summary.trim());
        }
        let _ = writeln!(out, "{}", invocation.trim());
    }
    let _ = writeln!(out, "```");
}

fn write_environment_section(out: &mut String, catalog: &CommandCatalog) {
    let mut env_vars = BTreeSet::new();
    let mut has_input_doc = false;
    let mut has_format = false;
    for arg in &catalog.arguments {
        if let Some(env_name) = &arg.env {
            env_vars.insert(env_name.as_str());
        }
        if arg.long.as_deref() == Some("input") {
            has_input_doc = true;
        }
        if arg.long.as_deref() == Some("format") {
            has_format = true;
        }
    }
    if env_vars.is_empty() && !has_input_doc && !has_format {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## Output, input, and environment");
    out.push('\n');
    if has_format {
        let _ = writeln!(
            out,
            "- Pass `--json` (or `--format json`) for machine-readable output; JSON never contains ANSI escape codes."
        );
    }
    if has_input_doc {
        let _ = writeln!(
            out,
            "- Pass `--input <FILE>` (or `--input -` with `--input-format <FORMAT>`) to populate flags from structured input."
        );
    }
    if !env_vars.is_empty() {
        let sample: Vec<String> = env_vars
            .iter()
            .take(8)
            .map(|name| format!("`{name}`"))
            .collect();
        let extra = env_vars.len().saturating_sub(sample.len());
        if extra > 0 {
            let _ = writeln!(
                out,
                "- Environment bindings: {}, plus {extra} more (command-line flags always win).",
                sample.join(", ")
            );
        } else {
            let _ = writeln!(
                out,
                "- Environment bindings: {} (command-line flags always win).",
                sample.join(", ")
            );
        }
    }
}

fn write_errors_section(out: &mut String, commands: &[&CommandEntry]) {
    let mut unique: BTreeMap<&str, &ErrorKindDoc> = BTreeMap::new();
    for entry in commands {
        for doc in &entry.errors {
            unique.entry(doc.code.as_str()).or_insert(doc);
        }
    }
    if unique.is_empty() {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## Error kinds");
    out.push('\n');
    let _ = writeln!(out, "| Kind | Exit code | Description |");
    let _ = writeln!(out, "| --- | --- | --- |");
    for doc in unique.values() {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            doc.code,
            doc.exit_code,
            escape_cell(&doc.description),
        );
    }
}

fn write_topics_section(out: &mut String, bin: &str, topics: &[SkillTopic]) {
    if topics.is_empty() {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## Topics");
    out.push('\n');
    write_topics_table(out, bin, topics);
}

fn write_topics_table(out: &mut String, bin: &str, topics: &[SkillTopic]) {
    let _ = writeln!(out, "| Topic | Command | Summary |");
    let _ = writeln!(out, "| --- | --- | --- |");
    for topic in topics {
        let _ = writeln!(
            out,
            "| `{}` | `{bin} skill {}` | {} |",
            topic.slug,
            topic.slug,
            escape_cell(&topic.summary),
        );
    }
}

fn stub_sentinel_prefix(bin: &str, sentinel: &SkillSentinel) -> Option<String> {
    match sentinel {
        SkillSentinel::Default => Some(format!("[{bin}:skill] end of guide")),
        SkillSentinel::Custom(text) => Some(text.clone()),
        SkillSentinel::Disabled => None,
    }
}

pub(crate) fn guide_sentinel(
    bin: &str,
    version: Option<&str>,
    sentinel: &SkillSentinel,
) -> Option<String> {
    match sentinel {
        SkillSentinel::Default => Some(version.map_or_else(
            || format!("[{bin}:skill] end of guide"),
            |ver| format!("[{bin}:skill] end of guide v{ver}"),
        )),
        SkillSentinel::Custom(text) => Some(text.clone()),
        SkillSentinel::Disabled => None,
    }
}

fn topic_sentinel(
    bin: &str,
    slug: &str,
    version: Option<&str>,
    sentinel: &SkillSentinel,
) -> Option<String> {
    match sentinel {
        SkillSentinel::Default => Some(version.map_or_else(
            || format!("[{bin}:skill:{slug}] end of topic"),
            |ver| format!("[{bin}:skill:{slug}] end of topic v{ver}"),
        )),
        SkillSentinel::Custom(text) => Some(text.clone()),
        SkillSentinel::Disabled => None,
    }
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}
