//! Output presentation (`CatalogReport`) for built-in `<cli> describe`.

use serde::Serialize;
use serde_json::Value;

use super::{CommandCatalog, CommandEntry, CommandHints};
use crate::{
    document::{Column, Document, Fields, Section, Table},
    view::Present,
};

/// Output payload returned by built-in `<cli> describe [path...]`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CatalogReport {
    /// Whole CLI catalog (filtered to entries exposed to `describe`).
    Catalog(CommandCatalog),
    /// One command entry selected by path.
    Command {
        /// Binary name that owns the command.
        bin: String,
        /// Selected command entry.
        #[serde(flatten)]
        entry: CommandEntry,
    },
}

impl Present for CatalogReport {
    fn present(&self) -> Document {
        match self {
            Self::Catalog(catalog) => present_catalog(catalog),
            Self::Command { bin, entry } => present_entry(bin, entry),
        }
    }
}

fn present_catalog(catalog: &CommandCatalog) -> Document {
    let mut doc = Document::new().heading(catalog.name.clone());
    let mut fields = Fields::new();
    if let Some(version) = &catalog.version {
        fields = fields.row("version", version.clone());
    }
    if let Some(about) = &catalog.about {
        fields = fields.row("about", about.clone());
    }
    fields = fields.row("commands", catalog.commands.len().to_string());
    doc = doc.fields(fields);
    if !catalog.commands.is_empty() {
        let mut table = Table::new([
            Column::code("command"),
            Column::text("summary"),
            Column::code("mcp"),
        ]);
        for entry in &catalog.commands {
            let summary = entry.about.clone().unwrap_or_default();
            let mcp = if entry.expose.mcp { entry.mcp_name.clone() } else { "-".to_owned() };
            table = table.row((entry.invocation(&catalog.name), summary, mcp));
        }
        doc = doc.table(table);
    }
    doc
}

fn present_entry(bin: &str, entry: &CommandEntry) -> Document {
    let mut doc = Document::new().heading(entry.invocation(bin));
    if let Some(about) = entry.long_about.as_ref().or(entry.about.as_ref()) {
        doc = doc.paragraph(about.clone());
    }
    let fields = Fields::new()
        .row(
            "mcp",
            if entry.expose.mcp { entry.mcp_name.clone() } else { "hidden".to_owned() },
        )
        .row("hints", format_hints(entry.hints));
    doc = doc.fields(fields);
    if let Some(props) = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        && !props.is_empty()
    {
        let required = required_names(&entry.input_schema);
        let mut table = Table::new(["key", "type", "required", "description"]);
        for (name, schema) in props {
            let kind = schema
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("string");
            let req = if required.contains(&name.as_str()) { "yes" } else { "no" };
            let desc = schema
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            table = table.row([name.as_str(), kind, req, desc]);
        }
        doc = doc.section(Section::new("Inputs", Document::new().table(table)));
    }
    if !entry.errors.is_empty() {
        let mut table = Table::new([
            Column::code("kind"),
            Column::numeric("exit"),
            Column::text("description"),
        ]);
        for error in &entry.errors {
            table = table.row((
                error.code.as_str(),
                error.exit_code.to_string(),
                error.description.as_str(),
            ));
        }
        doc = doc.section(Section::new("Errors", Document::new().table(table)));
    }
    doc
}

pub(crate) fn format_hints(hints: CommandHints) -> String {
    let mut parts = Vec::new();
    if hints.read_only {
        parts.push("read-only");
    }
    if hints.destructive {
        parts.push("destructive");
    }
    if hints.idempotent {
        parts.push("idempotent");
    }
    if hints.open_world {
        parts.push("open-world");
    }
    if parts.is_empty() { "none".to_owned() } else { parts.join(", ") }
}

pub(crate) fn required_names(schema: &Value) -> Vec<&str> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().filter_map(Value::as_str).collect())
}
