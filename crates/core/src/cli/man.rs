//! Zero-dependency POSIX/groff `man(1)` page generation from
//! [`CommandCatalog`].
//!
//! One [`CommandCatalog`] emits man pages for the root command, each
//! subcommand group, and each leaf command without pulling in an external
//! roff crate. All user-provided text is escaped against roff macro injection
//! (`\\`, leading `.` or `'`, and hyphens `\-`) and stripped of unsafe control
//! characters.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ctl_text::unsafe_chars::{Keep, strip_unsafe};

use crate::catalog::{
    ArgumentRequirement, CommandArgument, CommandCatalog, CommandEntry, CommandGroup, ErrorKindDoc,
};

/// One rendered roff `man(1)` page.
///
/// A field can join this struct in a minor release.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ManPage {
    /// Target filename inside `man1/`, such as `ver.1` or `ver-release.1`.
    pub file_name: String,
    /// Uppercase page title used in the `.TH` header, such as `VER`.
    pub title: String,
    /// Manual section number (`1` for user commands).
    pub section: u8,
    /// Complete roff document source.
    pub content: String,
}

/// Render the root `man(1)` page for `catalog`.
#[must_use]
pub fn render_root(catalog: &CommandCatalog) -> ManPage {
    let file_name = format!("{}.1", catalog.name);
    let title = roff_title(&catalog.name);
    let mut out = String::new();

    write_header(&mut out, &title, &catalog.name, catalog.version.as_deref());
    write_name_section(&mut out, &catalog.name, catalog.about.as_deref());

    let root_only = catalog.command(&[]);
    let top_level: Vec<_> = catalog
        .top_level()
        .into_iter()
        .filter(|item| !item.hidden)
        .collect();
    let visible_args: Vec<&CommandArgument> =
        catalog.arguments.iter().filter(|arg| !arg.hidden).collect();

    write_synopsis(
        &mut out,
        &catalog.name,
        &visible_args,
        if top_level.is_empty() {
            SubcommandHint::None
        } else {
            SubcommandHint::Required
        },
    );

    let description = catalog.long_about.as_deref().or(catalog.about.as_deref());
    if let Some(text) = description {
        write_description_section(&mut out, text);
    }

    write_options_section(&mut out, "OPTIONS", &visible_args);

    if !top_level.is_empty() {
        let _ = writeln!(out, ".SH COMMANDS");
        for item in &top_level {
            let _ = writeln!(out, ".TP");
            let mut label = format!("\\fB{}\\fR", escape_inline(item.name));
            if !item.visible_aliases.is_empty() {
                let aliases = item
                    .visible_aliases
                    .iter()
                    .map(|alias| format!("\\fB{}\\fR", escape_inline(alias)))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = write!(label, " (aliases: {aliases})");
            }
            let _ = writeln!(out, "{label}");
            if let Some(summary) = item.about {
                write_body_paragraph(&mut out, summary);
            }
        }
    }

    write_environment_section(&mut out, &visible_args);

    if let Some(entry) = root_only {
        write_examples_section(&mut out, entry);
        write_exit_status_section(&mut out, &entry.errors);
    } else {
        write_exit_status_section(&mut out, &[]);
    }

    if !top_level.is_empty() {
        let refs: Vec<String> = top_level
            .iter()
            .map(|item| format!("{}-{}", catalog.name, item.name))
            .collect();
        write_see_also_section(&mut out, &refs);
    }

    ManPage {
        file_name,
        title,
        section: 1,
        content: out,
    }
}

/// Render a `man(1)` page for one leaf [`CommandEntry`] in `catalog`.
#[must_use]
pub fn render_command(catalog: &CommandCatalog, entry: &CommandEntry) -> ManPage {
    if entry.path.is_empty() {
        return render_root(catalog);
    }
    let stem = page_stem(&catalog.name, &entry.path);
    let file_name = format!("{stem}.1");
    let title = roff_title(&stem);
    let invocation = format!("{} {}", catalog.name, entry.path.join(" "));
    let mut out = String::new();

    write_header(&mut out, &title, &catalog.name, catalog.version.as_deref());
    write_name_section(&mut out, &stem, entry.about.as_deref());

    let local_args: Vec<&CommandArgument> =
        entry.arguments.iter().filter(|arg| !arg.hidden).collect();
    let global_args: Vec<&CommandArgument> = entry
        .inherited_arguments
        .iter()
        .filter(|arg| !arg.hidden)
        .collect();

    write_synopsis(&mut out, &invocation, &local_args, SubcommandHint::None);

    let description = entry.long_about.as_deref().or(entry.about.as_deref());
    if let Some(text) = description {
        write_description_section(&mut out, text);
    }

    write_options_section(&mut out, "OPTIONS", &local_args);
    if !global_args.is_empty() {
        write_options_section(&mut out, "GLOBAL OPTIONS", &global_args);
    }

    let combined: Vec<&CommandArgument> = local_args
        .iter()
        .copied()
        .chain(global_args.iter().copied())
        .collect();
    write_environment_section(&mut out, &combined);
    write_examples_section(&mut out, entry);
    write_exit_status_section(&mut out, &entry.errors);

    let mut refs = vec![catalog.name.clone()];
    if let [parent @ .., _] = entry.path.as_slice()
        && !parent.is_empty()
    {
        refs.push(page_stem(&catalog.name, parent));
    }
    write_see_also_section(&mut out, &refs);

    ManPage {
        file_name,
        title,
        section: 1,
        content: out,
    }
}

/// Render a `man(1)` page for one non-leaf [`CommandGroup`] in `catalog`.
#[must_use]
pub fn render_group(catalog: &CommandCatalog, group: &CommandGroup) -> ManPage {
    let stem = page_stem(&catalog.name, &group.path);
    let file_name = format!("{stem}.1");
    let title = roff_title(&stem);
    let invocation = format!("{} {}", catalog.name, group.path.join(" "));
    let mut out = String::new();

    write_header(&mut out, &title, &catalog.name, catalog.version.as_deref());
    write_name_section(&mut out, &stem, group.about.as_deref());

    let local_args: Vec<&CommandArgument> =
        group.arguments.iter().filter(|arg| !arg.hidden).collect();
    let global_args: Vec<&CommandArgument> = group
        .inherited_arguments
        .iter()
        .filter(|arg| !arg.hidden)
        .collect();

    write_synopsis(&mut out, &invocation, &local_args, SubcommandHint::Required);

    let description = group.long_about.as_deref().or(group.about.as_deref());
    if let Some(text) = description {
        write_description_section(&mut out, text);
    }

    write_options_section(&mut out, "OPTIONS", &local_args);
    if !global_args.is_empty() {
        write_options_section(&mut out, "GLOBAL OPTIONS", &global_args);
    }

    let children = direct_children(catalog, &group.path);
    if !children.is_empty() {
        let _ = writeln!(out, ".SH COMMANDS");
        for child in &children {
            let _ = writeln!(out, ".TP");
            let _ = writeln!(out, "\\fB{}\\fR", escape_inline(child.name));
            if let Some(about) = child.about {
                write_body_paragraph(&mut out, about);
            }
        }
    }

    let combined: Vec<&CommandArgument> = local_args
        .iter()
        .copied()
        .chain(global_args.iter().copied())
        .collect();
    write_environment_section(&mut out, &combined);
    write_exit_status_section(&mut out, &[]);

    let mut refs = vec![catalog.name.clone()];
    for child in &children {
        refs.push(format!("{stem}-{}", child.name));
    }
    write_see_also_section(&mut out, &refs);

    ManPage {
        file_name,
        title,
        section: 1,
        content: out,
    }
}

/// Render every non-hidden `man(1)` page for `catalog`: the root page, every
/// visible subcommand group, and every visible leaf subcommand.
#[must_use]
pub fn render_all(catalog: &CommandCatalog) -> Vec<ManPage> {
    let mut pages = vec![render_root(catalog)];
    for group in &catalog.groups {
        if !group.hidden {
            pages.push(render_group(catalog, group));
        }
    }
    for entry in &catalog.commands {
        if !entry.hidden && !entry.path.is_empty() {
            pages.push(render_command(catalog, entry));
        }
    }
    pages
}

#[derive(Clone, Copy)]
enum SubcommandHint {
    None,
    Required,
}

struct ChildSummary<'a> {
    name: &'a str,
    about: Option<&'a str>,
}

fn direct_children<'a>(catalog: &'a CommandCatalog, prefix: &[String]) -> Vec<ChildSummary<'a>> {
    let depth = prefix.len() + 1;
    let group_entries = catalog
        .groups
        .iter()
        .map(|group| (group.hidden, group.path.as_slice(), group.about.as_deref()));
    let command_entries = catalog
        .commands
        .iter()
        .map(|entry| (entry.hidden, entry.path.as_slice(), entry.about.as_deref()));
    group_entries
        .chain(command_entries)
        .filter_map(|(hidden, path, about)| {
            if hidden || path.len() != depth || !path.starts_with(prefix) {
                return None;
            }
            let name = path.get(prefix.len())?.as_str();
            Some(ChildSummary { name, about })
        })
        .collect()
}

fn page_stem(bin: &str, path: &[String]) -> String {
    if path.is_empty() {
        bin.to_owned()
    } else {
        format!("{bin}-{}", path.join("-"))
    }
}

fn roff_title(name: &str) -> String {
    escape_quoted(&name.to_ascii_uppercase())
}

fn write_header(out: &mut String, title: &str, bin: &str, version: Option<&str>) {
    let source = match version {
        Some(ver) if !ver.is_empty() => format!("{bin} {ver}"),
        _ => bin.to_owned(),
    };
    let _ = writeln!(
        out,
        r#".TH "{title}" 1 "" "{}" "User Commands""#,
        escape_quoted(&source)
    );
    let _ = writeln!(out, ".ie \\n(.g .ds Aq \\(aq");
    let _ = writeln!(out, ".el .ds Aq '");
}

fn write_name_section(out: &mut String, name: &str, about: Option<&str>) {
    let _ = writeln!(out, ".SH NAME");
    let escaped_name = escape_inline(name);
    match about.map(str::trim).filter(|text| !text.is_empty()) {
        Some(summary) => {
            let first_line = summary.lines().next().unwrap_or(summary).trim();
            let _ = writeln!(out, "{escaped_name} \\- {}", escape_inline(first_line));
        }
        None => {
            let _ = writeln!(out, "{escaped_name}");
        }
    }
}

fn write_synopsis(
    out: &mut String,
    invocation: &str,
    args: &[&CommandArgument],
    subcommand: SubcommandHint,
) {
    let _ = writeln!(out, ".SH SYNOPSIS");
    let mut line = format!("\\fB{}\\fR", escape_inline(invocation));
    let has_options = args.iter().any(|arg| arg.index.is_none());
    if has_options {
        line.push_str(" [\\fIOPTIONS\\fR]");
    }
    for arg in args.iter().filter(|arg| arg.index.is_some()) {
        let placeholder = escape_inline(&value_placeholder(arg));
        match arg.requirement {
            ArgumentRequirement::Required => {
                let _ = write!(line, " \\fI{placeholder}\\fR");
            }
            ArgumentRequirement::Optional => {
                let _ = write!(line, " [\\fI{placeholder}\\fR]");
            }
        }
    }
    if matches!(subcommand, SubcommandHint::Required) {
        line.push_str(" <\\fICOMMAND\\fR>");
    }
    let _ = writeln!(out, "{line}");
}

fn write_description_section(out: &mut String, text: &str) {
    let _ = writeln!(out, ".SH DESCRIPTION");
    write_body_paragraphs(out, text);
}

fn write_options_section(out: &mut String, heading: &str, args: &[&CommandArgument]) {
    if args.is_empty() {
        return;
    }
    let _ = writeln!(out, ".SH {heading}");
    for arg in args {
        let _ = writeln!(out, ".TP");
        let _ = writeln!(out, "{}", format_arg_spec(arg));
        let body = arg.long_help.as_deref().unwrap_or(arg.help.as_str());
        if !body.trim().is_empty() {
            write_body_paragraphs(out, body);
        }
        let mut annotations = Vec::new();
        if !arg.defaults.is_empty() {
            annotations.push(format!(
                "[default: {}]",
                escape_inline(&arg.defaults.join(", "))
            ));
        }
        if !arg.choices.is_empty() {
            annotations.push(format!(
                "[possible values: {}]",
                escape_inline(&arg.choices.join(", "))
            ));
        }
        if let Some(env_name) = &arg.env {
            annotations.push(format!("[env: {}]", escape_inline(env_name)));
        }
        if !annotations.is_empty() {
            if !body.trim().is_empty() {
                let _ = writeln!(out, ".IP");
            }
            let _ = writeln!(out, "{}", annotations.join(" "));
        }
    }
}

fn format_arg_spec(arg: &CommandArgument) -> String {
    if arg.index.is_some() {
        return format!("\\fI{}\\fR", escape_inline(&value_placeholder(arg)));
    }
    let mut forms = Vec::new();
    if let Some(short) = arg.short {
        forms.push(format!("\\fB\\-{short}\\fR"));
    }
    for alias in &arg.visible_short_aliases {
        forms.push(format!("\\fB\\-{alias}\\fR"));
    }
    if let Some(long) = &arg.long {
        forms.push(format!("\\fB\\-\\-{}\\fR", escape_inline(long)));
    }
    for alias in &arg.visible_aliases {
        forms.push(format!("\\fB\\-\\-{}\\fR", escape_inline(alias)));
    }
    let mut spec = forms.join(", ");
    if arg.accepts_input {
        let _ = write!(spec, " \\fI{}\\fR", escape_inline(&value_placeholder(arg)));
    }
    spec
}

fn value_placeholder(arg: &CommandArgument) -> String {
    if !arg.value_names.is_empty() {
        return arg.value_names.join(" ");
    }
    arg.id.to_ascii_uppercase()
}

fn write_environment_section(out: &mut String, args: &[&CommandArgument]) {
    let mut envs = BTreeMap::new();
    for arg in args {
        if let Some(name) = &arg.env {
            let desc = if arg.help.trim().is_empty() {
                format!("Sets {}.", arg.long.as_deref().unwrap_or(arg.id.as_str()))
            } else {
                arg.help.clone()
            };
            envs.entry(name.as_str()).or_insert(desc);
        }
    }
    if envs.is_empty() {
        return;
    }
    let _ = writeln!(out, ".SH ENVIRONMENT");
    for (name, desc) in envs {
        let _ = writeln!(out, ".TP");
        let _ = writeln!(out, "\\fB{}\\fR", escape_inline(name));
        write_body_paragraph(out, &desc);
    }
}

fn write_examples_section(out: &mut String, entry: &CommandEntry) {
    if entry.examples.is_empty() {
        return;
    }
    let _ = writeln!(out, ".SH EXAMPLES");
    for example in &entry.examples {
        let summary = example.summary.plain_text();
        if !summary.trim().is_empty() {
            let _ = writeln!(out, ".PP");
            write_body_paragraph(out, &summary);
        }
        let _ = writeln!(out, ".RS 4");
        let _ = writeln!(out, ".nf");
        for line in strip_unsafe(&example.invocation, Keep::NewlineAndTab).lines() {
            let _ = writeln!(out, "{}", escape_body_line(line.trim_end()));
        }
        let _ = writeln!(out, ".fi");
        let _ = writeln!(out, ".RE");
    }
}

fn write_exit_status_section(out: &mut String, errors: &[ErrorKindDoc]) {
    let _ = writeln!(out, ".SH EXIT STATUS");
    let _ = writeln!(out, ".TP");
    let _ = writeln!(out, "\\fB0\\fR");
    let _ = writeln!(out, "Command succeeded.");
    if errors.is_empty() {
        let _ = writeln!(out, ".TP");
        let _ = writeln!(out, "\\fB1\\fR");
        let _ = writeln!(out, "Command failed.");
        let _ = writeln!(out, ".TP");
        let _ = writeln!(out, "\\fB2\\fR");
        let _ = writeln!(out, "Usage or argument parsing error.");
        return;
    }
    for error in errors {
        let _ = writeln!(out, ".TP");
        let _ = writeln!(
            out,
            "\\fB{}\\fR (\\fI{}\\fR)",
            error.exit_code,
            escape_inline(&error.code)
        );
        write_body_paragraph(out, &error.description);
    }
}

fn write_see_also_section(out: &mut String, refs: &[String]) {
    if refs.is_empty() {
        return;
    }
    let _ = writeln!(out, ".SH SEE ALSO");
    let joined = refs
        .iter()
        .map(|name| format!("\\fB{}\\fR(1)", escape_inline(name)))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(out, "{joined}");
}

fn write_body_paragraphs(out: &mut String, text: &str) {
    let cleaned = strip_unsafe(text, Keep::NewlineAndTab);
    let mut first = true;
    let mut current: Vec<&str> = Vec::new();
    for raw in cleaned.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                if !first {
                    let _ = writeln!(out, ".PP");
                }
                for line in &current {
                    let _ = writeln!(out, "{}", escape_body_line(line));
                }
                current.clear();
                first = false;
            }
        } else {
            current.push(trimmed);
        }
    }
    if !current.is_empty() {
        if !first {
            let _ = writeln!(out, ".PP");
        }
        for line in &current {
            let _ = writeln!(out, "{}", escape_body_line(line));
        }
    }
}

fn write_body_paragraph(out: &mut String, text: &str) {
    for line in clean_lines(text) {
        let _ = writeln!(out, "{}", escape_body_line(&line));
    }
}

fn clean_lines(text: &str) -> Vec<String> {
    strip_unsafe(text, Keep::NewlineAndTab)
        .lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Escape inline roff text (`\` and `-`).
fn escape_inline(text: &str) -> String {
    let clean = strip_unsafe(text, Keep::Nothing);
    let mut out = String::with_capacity(clean.len());
    for ch in clean.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '-' => out.push_str("\\-"),
            '\'' => out.push_str("\\*(Aq"),
            other => out.push(other),
        }
    }
    out
}

/// Escape one roff body line, guarding leading `.` or `'` against macro
/// interpretation in addition to inline escaping.
fn escape_body_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 4);
    let mut chars = line.chars();
    if let Some(first) = chars.next() {
        match first {
            '.' => out.push_str("\\&."),
            '\'' => out.push_str("\\&\\*(Aq"),
            '\\' => out.push_str("\\\\"),
            '-' => out.push_str("\\-"),
            other => out.push(other),
        }
    }
    for ch in chars {
        match ch {
            '\\' => out.push_str("\\\\"),
            '-' => out.push_str("\\-"),
            '\'' => out.push_str("\\*(Aq"),
            other => out.push(other),
        }
    }
    out
}

/// Escape text placed inside a `.TH` double-quoted argument.
fn escape_quoted(text: &str) -> String {
    let clean = strip_unsafe(text, Keep::Nothing);
    let mut out = String::with_capacity(clean.len());
    for ch in clean.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str(r#""""#),
            '-' => out.push_str("\\-"),
            other => out.push(other),
        }
    }
    out
}
