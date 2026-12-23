//! Semantic [`Document`] builders and Markdown projection for Tier 1 stubs,
//! Tier 2 live guides, Tier 3 topics, and `--full` expanded guides.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::Value;

use super::{SkillDoc, SkillPart, SkillSentinel, SkillTopic};
use crate::catalog::{CommandCatalog, CommandEntry, ErrorKindDoc, format_hints, required_names};
use crate::document::{
    CodeBlock, Column, Document, List, ListEntry, Role, Section, Table, Text, doc, text,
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

    let mut body = Document::new().paragraph(intro);

    let guidance = doc
        .stub
        .guidance
        .clone()
        .unwrap_or_else(|| default_stub_guidance(bin, &doc.sentinel));
    if !guidance.is_empty() {
        body = body.section(Section::new(doc.stub.guidance_heading.clone(), guidance));
    }

    let discovery = doc
        .stub
        .discovery_entries
        .clone()
        .unwrap_or_else(|| default_stub_discovery(bin, &doc.topics));
    if !discovery.is_empty() {
        body = body.section(Section::new(
            doc.stub.discovery_heading.clone(),
            Document::new().list(List::bullets().with_entries(discovery)),
        ));
    }

    if !doc.stub.references.is_empty() {
        let mut refs = List::bullets();
        for reference in &doc.stub.references {
            let line = format!("[{}]({})", reference.title, reference.path);
            refs = refs.entry(line);
        }
        body = body.section(Section::new(
            "Offline references",
            Document::new().list(refs),
        ));
    }

    Document::new().section(Section::new(frontmatter.name, body))
}

fn default_stub_guidance(bin: &str, sentinel: &SkillSentinel) -> Document {
    let marker = stub_sentinel_prefix(bin, sentinel);
    doc! {
        p { "Run " code { (format!("{bin} skill")) } " directly without piping to load the current CLI guide." }
        @if (marker.is_some()) {
            p {
                "Confirm that output ends with "
                code { (marker.unwrap_or_default()) }
                " so you know nothing was truncated."
            }
        }
        p { "If tool output is truncated, write it to a temporary file and read it in chunks:" }
        code("sh") { format!(r#"{bin} skill > "${{TMPDIR:-/tmp}}/{bin}-skill.md""#) }
    }
}

fn default_stub_discovery(bin: &str, topics: &[SkillTopic]) -> Vec<ListEntry> {
    let mut entries = Vec::new();
    if !topics.is_empty() {
        entries.push(ListEntry::new(text! {
            "Run " code { (format!("{bin} skill <topic>")) } " (or "
            code { (format!("{bin} skill --topics")) } ") for deep-dive reference guides."
        }));
    }
    entries.push(ListEntry::new(text! {
        "Run " code { (format!("{bin} describe <command> --json")) } " or "
        code { (format!("{bin} <command> --help")) } " for exact flags, defaults, and input schemas."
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
    out.push_str(&stub_document(catalog, doc).to_markdown());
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
    out.push_str(&document.to_markdown());
    out
}

/// Build the semantic [`Document`] for one Tier 3 topic guide.
pub(crate) fn topic_document(
    catalog: &CommandCatalog,
    doc: &SkillDoc,
    topic: &SkillTopic,
) -> Document {
    let mut body = Document::new().paragraph(topic.summary.clone());
    for block in topic.body.blocks() {
        body = body.block(block.clone());
    }
    if let Some(marker) = topic_sentinel(
        &catalog.name,
        topic.slug.as_str(),
        catalog.version.as_deref(),
        &doc.sentinel,
    ) {
        body = body.paragraph(marker);
    }
    Document::new().section(Section::new(
        format!("{} skill: {}", catalog.name, topic.slug),
        body,
    ))
}

/// Render one Tier 3 topic guide as Markdown.
pub(crate) fn render_topic(catalog: &CommandCatalog, doc: &SkillDoc, topic: &SkillTopic) -> String {
    topic_document(catalog, doc, topic).to_markdown()
}

/// Build the semantic [`Document`] for `<cli> skill --topics`.
pub(crate) fn topics_index_document(catalog: &CommandCatalog, doc: &SkillDoc) -> Document {
    let body = if doc.topics.is_empty() {
        Document::new().paragraph("No deep-dive topics are registered.")
    } else {
        Document::new().table(build_topics_table(&catalog.name, &doc.topics))
    };
    Document::new().section(Section::new(format!("{} skill topics", catalog.name), body))
}

/// Render the topic index for `<cli> skill --topics` as Markdown.
pub(crate) fn render_topics_index(catalog: &CommandCatalog, doc: &SkillDoc) -> String {
    topics_index_document(catalog, doc).to_markdown()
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
    let mut body = Document::new().paragraph(frontmatter.description);

    let commands: Vec<&CommandEntry> = catalog.skill_commands().collect();
    let mut placed_commands = false;
    let mut placed_examples = false;
    let mut placed_environment = false;
    let mut placed_errors = false;
    let mut placed_topics = false;

    for part in &doc.parts {
        match part {
            SkillPart::Section(section) => {
                body = body.section(section.clone());
            }
            SkillPart::Block(block) => {
                body = body.block(block.clone());
            }
            SkillPart::Commands => {
                placed_commands = true;
                body = append_commands_section(body, catalog, &commands, detail);
            }
            SkillPart::Examples => {
                placed_examples = true;
                body = append_examples_section(body, doc, &commands);
            }
            SkillPart::Environment => {
                placed_environment = true;
                body = append_environment_section(body, catalog);
            }
            SkillPart::Errors => {
                placed_errors = true;
                body = append_errors_section(body, &commands);
            }
            SkillPart::Topics => {
                placed_topics = true;
                body = append_topics_section(body, &catalog.name, &doc.topics);
            }
        }
    }

    if !placed_commands && !doc.omitted.commands {
        body = append_commands_section(body, catalog, &commands, detail);
    }
    if !placed_examples && !doc.omitted.examples {
        body = append_examples_section(body, doc, &commands);
    }
    if !placed_environment && !doc.omitted.environment {
        body = append_environment_section(body, catalog);
    }
    if !placed_errors && !doc.omitted.errors {
        body = append_errors_section(body, &commands);
    }
    if !placed_topics && !doc.omitted.topics {
        body = append_topics_section(body, &catalog.name, &doc.topics);
    }

    if expansion == TopicExpansion::InlineBodies {
        for topic in &doc.topics {
            let mut topic_body = Document::new().paragraph(topic.summary.clone());
            for block in topic.body.blocks() {
                topic_body = topic_body.block(block.clone());
            }
            body = body.section(Section::new(format!("Topic: {}", topic.slug), topic_body));
        }
    }

    if let Some(marker) = guide_sentinel(&catalog.name, catalog.version.as_deref(), &doc.sentinel) {
        body = body.paragraph(marker);
    }

    Document::new().section(Section::new(frontmatter.name, body))
}

fn append_commands_section(
    doc: Document,
    catalog: &CommandCatalog,
    commands: &[&CommandEntry],
    detail: CommandDetail,
) -> Document {
    if commands.is_empty() {
        return doc.section(Section::new(
            "Commands",
            Document::new().paragraph("No public commands are registered."),
        ));
    }
    let has_aliases = commands
        .iter()
        .any(|entry| !entry.visible_aliases.is_empty());
    let table: Table = if has_aliases {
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
                join_code_spans(&entry.visible_aliases)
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
    };

    let mut section_body = doc! {
        (table)
        p {
            "Run " code { (format!("{} describe <command> --json", catalog.name)) }
            " or " code { (format!("{} <command> --help", catalog.name)) }
            " for exact flags, defaults, and input schemas."
        }
    };

    if detail == CommandDetail::Expanded
        && let Some(inputs) = build_expanded_inputs_section(&catalog.name, commands)
    {
        section_body = section_body.section(inputs);
    }

    doc.section(Section::new("Commands", section_body))
}

fn build_expanded_inputs_section(bin: &str, commands: &[&CommandEntry]) -> Option<Section> {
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
        return None;
    }
    let mut body = Document::new();
    for (entry, props) in with_inputs {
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
        body = body.section(Section::new(
            Text::new().code(entry.invocation(bin)),
            Document::new().table(table),
        ));
    }
    Some(Section::new("Inputs", body))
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

fn append_examples_section(
    doc: Document,
    skill: &SkillDoc,
    commands: &[&CommandEntry],
) -> Document {
    let mut rows: Vec<(&str, &str)> = Vec::new();
    for example in &skill.examples {
        rows.push((example.summary.as_str(), example.invocation.as_str()));
    }
    for entry in commands {
        for example in &entry.examples {
            rows.push((example.summary.as_str(), example.invocation.as_str()));
        }
    }
    if rows.is_empty() {
        return doc;
    }
    let mut script = String::new();
    for (summary, invocation) in rows {
        if !summary.trim().is_empty() {
            let _ = writeln!(script, "# {}", summary.trim());
        }
        let _ = writeln!(script, "{}", invocation.trim());
    }
    doc.section(Section::new(
        "Examples",
        Document::new().code(CodeBlock::new("sh", script)),
    ))
}

fn append_environment_section(doc: Document, catalog: &CommandCatalog) -> Document {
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
        return doc;
    }
    let mut entries = List::bullets();
    if has_format {
        entries = entries.entry(text! {
            "Pass " code { "--json" } " (or " code { "--format json" }
            ") for machine-readable output; JSON never contains ANSI escape codes."
        });
    }
    if has_input_doc {
        entries = entries.entry(text! {
            "Pass " code { "--input <FILE>" } " (or " code { "--input -" }
            " with " code { "--input-format <FORMAT>" }
            ") to populate flags from structured input."
        });
    }
    if !env_vars.is_empty() {
        let sample: Vec<&str> = env_vars.iter().take(8).copied().collect();
        let extra = env_vars.len().saturating_sub(sample.len());
        let mut line = Text::plain("Environment bindings: ");
        for (index, name) in sample.iter().enumerate() {
            if index > 0 {
                line = line.text(", ");
            }
            line = line.code(*name);
        }
        if extra > 0 {
            line = line.text(format!(
                ", plus {extra} more (command-line flags always win)."
            ));
        } else {
            line = line.text(" (command-line flags always win).");
        }
        entries = entries.entry(line);
    }
    doc.section(Section::new(
        "Output, input, and environment",
        Document::new().list(entries),
    ))
}

fn append_errors_section(doc: Document, commands: &[&CommandEntry]) -> Document {
    let mut unique: BTreeMap<&str, &ErrorKindDoc> = BTreeMap::new();
    for entry in commands {
        for doc_entry in &entry.errors {
            unique.entry(doc_entry.code.as_str()).or_insert(doc_entry);
        }
    }
    if unique.is_empty() {
        return doc;
    }
    let mut table = Table::new([
        Column::code("Kind"),
        Column::numeric("Exit code"),
        Column::text("Description"),
    ]);
    for doc_entry in unique.values() {
        table = table.row((
            doc_entry.code.as_str(),
            doc_entry.exit_code.to_string(),
            doc_entry.description.as_str(),
        ));
    }
    doc.section(Section::new("Error kinds", Document::new().table(table)))
}

fn append_topics_section(doc: Document, bin: &str, topics: &[SkillTopic]) -> Document {
    if topics.is_empty() {
        return doc;
    }
    doc.section(Section::new(
        "Topics",
        Document::new().table(build_topics_table(bin, topics)),
    ))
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

fn join_code_spans(items: &[String]) -> Text {
    let mut text = Text::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            text = text.text(", ");
        }
        text = text.span(Role::Code, item.clone());
    }
    text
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
