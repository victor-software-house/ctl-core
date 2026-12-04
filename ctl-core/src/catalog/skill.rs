//! Deterministic `SKILL.md` generator backed by [`CommandCatalog`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

use super::{CommandCatalog, CommandEntry, ErrorKindDoc, format_hints, required_names};

/// Optional prose slots appended to the generated `SKILL.md` document.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SkillProse {
    /// When an agent should load this skill.
    pub triggers: Vec<String>,
    /// Hard rules or invariants agents must preserve.
    pub constraints: Vec<String>,
    /// Recommended multi-step workflows.
    pub workflows: Vec<String>,
}

impl SkillProse {
    /// Empty prose configuration.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            triggers: Vec::new(),
            constraints: Vec::new(),
            workflows: Vec::new(),
        }
    }

    /// Append one trigger sentence.
    #[must_use]
    pub fn trigger(mut self, text: impl Into<String>) -> Self {
        self.triggers.push(text.into());
        self
    }

    /// Append one constraint sentence.
    #[must_use]
    pub fn constraint(mut self, text: impl Into<String>) -> Self {
        self.constraints.push(text.into());
        self
    }

    /// Append one workflow step or summary.
    #[must_use]
    pub fn workflow(mut self, text: impl Into<String>) -> Self {
        self.workflows.push(text.into());
        self
    }
}

/// Render a deterministic `SKILL.md` document with YAML frontmatter from
/// `catalog` and `prose`.
#[must_use]
pub fn render_skill(catalog: &CommandCatalog, prose: &SkillProse) -> String {
    let mut out = String::new();
    let description = catalog
        .about
        .as_deref()
        .unwrap_or("Command-line interface reference.");
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "name: {}", catalog.name);
    let _ = writeln!(out, "description: {}", yaml_quote(description));
    let _ = writeln!(out, "---");
    out.push('\n');
    let _ = writeln!(out, "# {}", catalog.name);
    out.push('\n');
    let _ = writeln!(out, "{description}");

    write_bullet_section(&mut out, "Triggers", &prose.triggers);
    write_bullet_section(&mut out, "Constraints", &prose.constraints);
    write_bullet_section(&mut out, "Workflows", &prose.workflows);

    let commands: Vec<&CommandEntry> = catalog.skill_commands().collect();
    out.push('\n');
    let _ = writeln!(out, "## Commands");
    out.push('\n');
    if commands.is_empty() {
        let _ = writeln!(out, "No public commands are registered.");
    } else {
        let _ = writeln!(out, "| Command | Summary | Hints |");
        let _ = writeln!(out, "| --- | --- | --- |");
        for entry in &commands {
            let summary = entry.about.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "| `{}` | {} | {} |",
                entry.invocation(&catalog.name),
                escape_cell(summary),
                format_hints(entry.hints),
            );
        }
    }

    write_inputs_section(&mut out, &catalog.name, &commands);
    write_errors_section(&mut out, &commands);
    out
}

fn write_bullet_section(out: &mut String, heading: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    out.push('\n');
    let _ = writeln!(out, "## {heading}");
    out.push('\n');
    for item in items {
        let _ = writeln!(out, "- {item}");
    }
}

fn write_inputs_section(out: &mut String, bin: &str, commands: &[&CommandEntry]) {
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
            let req = if required.contains(&key.as_str()) {
                "yes"
            } else {
                "no"
            };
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

fn write_errors_section(out: &mut String, commands: &[&CommandEntry]) {
    let mut unique: BTreeMap<&str, &ErrorKindDoc> = BTreeMap::new();
    for entry in commands {
        for doc in &entry.errors {
            unique.entry(doc.kind.as_str()).or_insert(doc);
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
            doc.kind,
            doc.exit_code,
            escape_cell(&doc.description),
        );
    }
}

fn yaml_quote(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!("\"{escaped}\"")
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}
