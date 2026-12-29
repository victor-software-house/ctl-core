//! Semantic [`Document`] builders and Markdown projection for Tier 1 stubs,
//! Tier 2 live guides, Tier 3 topics, and `--full` expanded guides.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{SkillDoc, SkillPart, SkillSentinel, SkillTopic};
use crate::{
    catalog::{
        CommandCatalog, CommandEntry, CommandExample, ErrorKindDoc, examples_section, format_hints,
        required_names,
    },
    document::{Block, Column, Document, ListEntry, Section, Table, Text, doc, text},
};

/// Whether a Tier 2 guide begins with YAML frontmatter.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum FrontmatterInclusion {
    Omit,
    Include,
}

/// Whether Tier 3 topic bodies are inlined beneath the guide (`--full`).
#[derive(Clone, Copy, Eq, PartialEq)]
enum TopicExpansion {
    IndexOnly,
    InlineBodies,
}

/// Whether command inputs are summarized compactly or expanded per command.
#[derive(Clone, Copy, Eq, PartialEq)]
enum CommandDetail {
    Compact,
    Expanded,
}

/// Build the semantic [`Document`] for the Tier 1 stub body (without YAML
/// frontmatter).
pub(crate) fn stub_document(catalog: &CommandCatalog, doc: &SkillDoc) -> Document {
    let frontmatter = doc
        .frontmatter
        .resolve_for_render(&catalog.name, catalog.about.as_deref());
    let bin = &catalog.name;
    let intro = doc
        .stub
        .intro
        .clone()
        .unwrap_or_else(|| Text::plain(frontmatter.description.clone()));
    let guidance = doc
        .stub
        .guidance
        .clone()
        .unwrap_or_else(|| default_stub_guidance(bin, &doc.sentinel));
    let discovery = doc
        .stub
        .discovery_entries
        .clone()
        .unwrap_or_else(|| default_stub_discovery(bin, &doc.topics));

    doc! {
        section(frontmatter.name) {
            p { (intro) }
            @if (!guidance.is_empty()) {
                section(doc.stub.guidance_heading.clone()) {
                    (guidance)
                }
            }
            @if (!discovery.is_empty()) {
                section(doc.stub.discovery_heading.clone()) {
                    ul {
                        @for entry in discovery {
                            (entry)
                        }
                    }
                }
            }
            @if (!doc.stub.references.is_empty()) {
                section("Offline references") {
                    ul {
                        @for reference in &doc.stub.references {
                            li { "[" #(reference.title) "](" #(reference.path) ")" }
                        }
                    }
                }
            }
        }
    }
}

fn default_stub_guidance(bin: &str, sentinel: &SkillSentinel) -> Document {
    let marker = stub_sentinel_prefix(bin, sentinel);
    let save_cmd = format!(r#"{bin} skill > "${{TMPDIR:-/tmp}}/{bin}-skill.md""#);
    doc! {
        p { "Run " code { #(bin) " skill" } " directly without piping to load the current CLI guide." }
        @if let Some(marker) = marker {
            p {
                "Confirm that output ends with "
                code(marker)
                " so you know nothing was truncated."
            }
        }
        p { "If tool output is truncated, write it to a temporary file and read it in chunks:" }
        code_block("sh") { save_cmd }
    }
}

fn default_stub_discovery(bin: &str, topics: &[SkillTopic]) -> Vec<ListEntry> {
    let mut entries = Vec::new();
    if !topics.is_empty() {
        entries.push(ListEntry::new(text! {
            "Run " code { #(bin) " skill <topic>" } " (or "
            code { #(bin) " skill --topics" } ") for deep-dive reference guides."
        }));
    }
    entries.push(ListEntry::new(text! {
        "Run " code { #(bin) " describe <command> --json" } " or "
        code { #(bin) " <command> --help" } " for exact flags, defaults, and input schemas."
    }));
    entries
}

/// Render Tier 1 portable `SKILL.md` stub without binary version churn.
pub(crate) fn render_stub(catalog: &CommandCatalog, doc: &SkillDoc) -> String {
    let frontmatter = doc
        .frontmatter
        .resolve_for_render(&catalog.name, catalog.about.as_deref());
    let mut out = String::new();
    frontmatter.write_yaml(&mut out);
    out.push('\n');
    out.push_str(&stub_document(catalog, doc).to_markdown_with(doc.markdown));
    out
}

/// Build the semantic [`Document`] for the Tier 2 compact live guide.
pub(crate) fn guide_document(catalog: &CommandCatalog, doc: &SkillDoc) -> Document {
    build_guide_document(
        catalog,
        doc,
        CommandDetail::Compact,
        TopicExpansion::IndexOnly,
    )
}

/// Build the semantic [`Document`] for the `--full` expanded guide.
pub(crate) fn full_document(catalog: &CommandCatalog, doc: &SkillDoc) -> Document {
    build_guide_document(
        catalog,
        doc,
        CommandDetail::Expanded,
        TopicExpansion::InlineBodies,
    )
}

/// Render Tier 2 compact live guide.
pub(crate) fn render_guide(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
) -> String {
    render_with_optional_frontmatter(
        catalog,
        doc,
        frontmatter_mode,
        &guide_document(catalog, doc),
    )
}

/// Render `--full` guide combining Tier 2, per-command input tables, and every
/// Tier 3 topic body.
pub(crate) fn render_full(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
) -> String {
    render_with_optional_frontmatter(catalog, doc, frontmatter_mode, &full_document(catalog, doc))
}

fn render_with_optional_frontmatter(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    frontmatter_mode: FrontmatterInclusion,
    document: &Document,
) -> String {
    let mut out = String::new();
    if frontmatter_mode == FrontmatterInclusion::Include {
        let frontmatter = doc
            .frontmatter
            .resolve_for_render(&catalog.name, catalog.about.as_deref());
        frontmatter.write_yaml(&mut out);
        out.push('\n');
    }
    out.push_str(&document.to_markdown_with(doc.markdown));
    out
}

/// Build the semantic [`Document`] for one Tier 3 topic guide.
pub(crate) fn topic_document(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    topic: &SkillTopic,
) -> Document {
    let sentinel = topic_sentinel(
        &catalog.name,
        topic.slug.as_str(),
        catalog.version.as_deref(),
        &doc.sentinel,
    );
    doc! {
        section { #(catalog.name) " skill: " #(topic.slug) } {
            p { (topic.summary.as_str()) }
            (topic.body.clone())
            @if let Some(marker) = sentinel {
                p { (marker) }
            }
        }
    }
}

/// Render one Tier 3 topic guide as Markdown.
pub(crate) fn render_topic(catalog: &CommandCatalog, doc: &SkillDoc, topic: &SkillTopic) -> String {
    topic_document(catalog, doc, topic).to_markdown_with(doc.markdown)
}

/// Build the semantic [`Document`] for `<cli> skill --topics`.
pub(crate) fn topics_index_document(catalog: &CommandCatalog, doc: &SkillDoc) -> Document {
    doc! {
        section { #(catalog.name) " skill topics" } {
            @if (doc.topics.is_empty()) {
                p { "No deep-dive topics are registered." }
            } else {
                (build_topics_table(&catalog.name, &doc.topics))
            }
        }
    }
}

/// Render the topic index for `<cli> skill --topics` as Markdown.
pub(crate) fn render_topics_index(catalog: &CommandCatalog, doc: &SkillDoc) -> String {
    topics_index_document(catalog, doc).to_markdown_with(doc.markdown)
}

fn build_guide_document(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    detail: CommandDetail,
    expansion: TopicExpansion,
) -> Document {
    let frontmatter = doc
        .frontmatter
        .resolve_for_render(&catalog.name, catalog.about.as_deref());
    let commands: Vec<&CommandEntry> = catalog.skill_commands().collect();
    let has_commands = doc
        .parts
        .iter()
        .any(|part| matches!(part, SkillPart::Commands));
    let has_examples = doc
        .parts
        .iter()
        .any(|part| matches!(part, SkillPart::Examples));
    let has_environment = doc
        .parts
        .iter()
        .any(|part| matches!(part, SkillPart::Environment));
    let has_errors = doc
        .parts
        .iter()
        .any(|part| matches!(part, SkillPart::Errors));
    let has_topics = doc
        .parts
        .iter()
        .any(|part| matches!(part, SkillPart::Topics));
    let sentinel = guide_sentinel(&catalog.name, catalog.version.as_deref(), &doc.sentinel);

    doc! {
        section(frontmatter.name) {
            p { (frontmatter.description) }
            @for part in &doc.parts {
                @if let Some(rendered) = render_part(part, catalog, doc, &commands, detail) {
                    (rendered)
                }
            }
            @if (!has_commands && !doc.omitted.commands) {
                (commands_section(catalog, &commands, detail))
            }
            @if (!has_examples && !doc.omitted.examples) {
                @if let Some(section) = build_examples_section(doc, &commands) {
                    (section)
                }
            }
            @if (!has_environment && !doc.omitted.environment) {
                @if let Some(section) = build_environment_section(catalog) {
                    (section)
                }
            }
            @if (!has_errors && !doc.omitted.errors) {
                @if let Some(section) = build_errors_section(&commands) {
                    (section)
                }
            }
            @if (!has_topics && !doc.omitted.topics) {
                @if let Some(section) = build_topics_section(&catalog.name, &doc.topics) {
                    (section)
                }
            }
            @if (expansion == TopicExpansion::InlineBodies) {
                @for topic in &doc.topics {
                    section { "Topic: " #(topic.slug) } {
                        p { (topic.summary.as_str()) }
                        (topic.body.clone())
                    }
                }
            }
            @if let Some(marker) = sentinel {
                p { (marker) }
            }
        }
    }
}

fn render_part(
    part: &SkillPart,
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    commands: &[&CommandEntry],
    detail: CommandDetail,
) -> Option<Block> {
    match part {
        SkillPart::Section(section) => Some(section.clone().into()),
        SkillPart::Block(block) => Some(block.clone()),
        SkillPart::Commands => Some(commands_section(catalog, commands, detail).into()),
        SkillPart::Examples => build_examples_section(doc, commands).map(Into::into),
        SkillPart::Environment => build_environment_section(catalog).map(Into::into),
        SkillPart::Errors => build_errors_section(commands).map(Into::into),
        SkillPart::Topics => build_topics_section(&catalog.name, &doc.topics).map(Into::into),
    }
}

fn commands_section(
    catalog: &CommandCatalog,
    commands: &[&CommandEntry],
    detail: CommandDetail,
) -> Section {
    let body = if commands.is_empty() {
        doc! { p { "No public commands are registered." } }
    } else {
        let table = build_commands_table(catalog, commands);
        let inputs = (detail == CommandDetail::Expanded)
            .then(|| build_expanded_inputs_section(&catalog.name, commands))
            .flatten();
        doc! {
            (table)
            p {
                "Run " code { #(catalog.name) " describe <command> --json" }
                " or " code { #(catalog.name) " <command> --help" }
                " for exact flags, defaults, and input schemas."
            }
            @if let Some(inputs) = inputs {
                (inputs)
            }
        }
    };
    Section::new("Commands", body)
}

fn build_commands_table(catalog: &CommandCatalog, commands: &[&CommandEntry]) -> Table {
    let has_aliases = commands
        .iter()
        .any(|entry| !entry.visible_aliases.is_empty());
    if has_aliases {
        let mut builder = Table::new([
            Column::code("Command"),
            Column::text("Aliases"),
            Column::text("Summary"),
            Column::text("Hints"),
        ]);
        for entry in commands {
            let aliases = if entry.visible_aliases.is_empty() {
                Text::plain("-")
            } else {
                text! { code(&entry.visible_aliases) }
            };
            builder = builder.row((
                entry.invocation(&catalog.name),
                aliases,
                entry.about.as_deref().unwrap_or(""),
                format_hints(entry.hints),
            ));
        }
        builder.build()
    } else {
        let mut builder = Table::new([
            Column::code("Command"),
            Column::text("Summary"),
            Column::text("Hints"),
        ]);
        for entry in commands {
            builder = builder.row((
                entry.invocation(&catalog.name),
                entry.about.as_deref().unwrap_or(""),
                format_hints(entry.hints),
            ));
        }
        builder.build()
    }
}

fn build_expanded_inputs_section(bin: &str, commands: &[&CommandEntry]) -> Option<Section> {
    let with_inputs: Vec<(&CommandEntry, &Map<String, Value>)> = commands
        .iter()
        .filter_map(|entry| {
            let props = entry
                .input_schema
                .get("properties")
                .and_then(Value::as_object)?;
            (!props.is_empty()).then_some((*entry, props))
        })
        .collect();
    (!with_inputs.is_empty()).then(|| {
        let body = doc! {
            @for (entry, props) in with_inputs {
                section { code(entry.invocation(bin)) } {
                    (build_input_table(entry, props))
                }
            }
        };
        Section::new("Inputs", body)
    })
}

fn build_input_table(entry: &CommandEntry, props: &Map<String, Value>) -> Table {
    let required = required_names(&entry.input_schema);
    let sorted: BTreeMap<&String, &Value> = props.iter().collect();
    let mut table = Table::new([
        Column::code("Key"),
        Column::code("Type"),
        Column::text("Required"),
        Column::text("Details"),
    ]);
    for (key, schema) in sorted {
        let kind = schema
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("string");
        let req = if required.contains(&key.as_str()) { "yes" } else { "no" };
        let details = format_property_details(schema);
        table = table.row((key.as_str(), kind, req, details));
    }
    table.build()
}

fn format_property_details(schema: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(desc) = schema.get("description").and_then(Value::as_str) {
        let trimmed = desc.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_owned());
        }
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        let vals: Vec<&str> = choices.iter().filter_map(Value::as_str).collect();
        if !vals.is_empty() {
            parts.push(format!("values: {}", vals.join(", ")));
        }
    }
    if let Some(default) = schema.get("default") {
        parts.push(format!("default: {default}"));
    }
    parts.join("; ")
}

fn build_examples_section(skill: &SkillDoc, commands: &[&CommandEntry]) -> Option<Section> {
    let mut all: Vec<&CommandExample> = skill.examples.iter().collect();
    for entry in commands {
        all.extend(&entry.examples);
    }
    examples_section(&all, skill.examples_layout)
}

fn build_environment_section(catalog: &CommandCatalog) -> Option<Section> {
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
    (!env_vars.is_empty() || has_input_doc || has_format).then(|| {
        let sample: Vec<&str> = env_vars.iter().take(8).copied().collect();
        let extra = env_vars.len().saturating_sub(sample.len());
        let body = doc! {
            ul {
                @if (has_format) {
                    li {
                        "Pass " code("--json") " (or " code("--format json")
                        ") for machine-readable output; JSON never contains ANSI escape codes."
                    }
                }
                @if (has_input_doc) {
                    li {
                        "Pass " code("--input <FILE>") " (or " code("--input -")
                        " with " code("--input-format <FORMAT>")
                        ") to populate flags from structured input."
                    }
                }
                @if (!env_vars.is_empty()) {
                    li {
                        "Environment bindings: " code(sample)
                        @if (extra > 0) {
                            ", plus " #(extra) " more (command-line flags always win)."
                        } else {
                            " (command-line flags always win)."
                        }
                    }
                }
            }
        };
        Section::new("Output, input, and environment", body)
    })
}

fn build_errors_section(commands: &[&CommandEntry]) -> Option<Section> {
    let mut unique: BTreeMap<&str, &ErrorKindDoc> = BTreeMap::new();
    for entry in commands {
        for doc_entry in &entry.errors {
            unique.entry(doc_entry.code.as_str()).or_insert(doc_entry);
        }
    }
    (!unique.is_empty()).then(|| {
        let body = doc! {
            table {
                head { code("Kind"), numeric("Exit code"), "Description" }
                @for doc_entry in unique.values() {
                    row {
                        doc_entry.code.as_str(),
                        doc_entry.exit_code.to_string(),
                        doc_entry.description.as_str()
                    }
                }
            }
        };
        Section::new("Error kinds", body)
    })
}

fn build_topics_section(bin: &str, topics: &[SkillTopic]) -> Option<Section> {
    (!topics.is_empty()).then(|| Section::new("Topics", doc! { (build_topics_table(bin, topics)) }))
}

fn build_topics_table(bin: &str, topics: &[SkillTopic]) -> Table {
    let mut table = Table::new([
        Column::code("Topic"),
        Column::code("Command"),
        Column::text("Summary"),
    ]);
    for topic in topics {
        table = table.row((
            topic.slug.as_str(),
            format!("{bin} skill {}", topic.slug),
            topic.summary.as_str(),
        ));
    }
    table.build()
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
