//! Missing-required-argument suggestions attached to parse errors.
//!
//! When Clap reports [`ErrorKind::MissingRequiredArgument`], registered
//! suggesters inspect the missing argument's command path, id, and value type
//! and return concrete [`Suggestion`] items. Suggestions appear both in
//! `ErrorBody.parse.suggestions` (for JSON callers) and as a `try:` block at
//! the end of pretty parse errors.

use std::any::TypeId;
use std::fmt;

use clap::error::ErrorKind;
use clap::{Arg, ArgMatches, Command};
use indoc::formatdoc;

use crate::app::App;
use crate::model::{ErrorBody, ParseFailure, Suggestion};
#[cfg(feature = "completion")]
use crate::shell::Shell;

type SuggesterFn = Box<dyn Fn(&MissingArgContext<'_>) -> Vec<Suggestion>>;

struct PathSuggester {
    path: Vec<String>,
    arg_id: String,
    suggest: SuggesterFn,
}

struct TypeSuggester {
    type_id: TypeId,
    suggest: SuggesterFn,
}

/// Suggesters registered on an [`App`] for missing required arguments.
#[derive(Default)]
pub(in crate::app) struct MissingArgSuggesters {
    by_path: Vec<PathSuggester>,
    by_type_id: Vec<TypeSuggester>,
}

/// Context passed to a missing-required-argument suggester registered via
/// [`App::suggest_missing`] or [`App::suggest_missing_for`].
pub struct MissingArgContext<'a> {
    bin: &'a str,
    command_path: &'a [String],
    arg: &'a Arg,
}

impl fmt::Debug for MissingArgContext<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MissingArgContext")
            .field("bin", &self.bin)
            .field("command_path", &self.command_path)
            .field("arg_id", &self.arg_id())
            .finish()
    }
}

impl<'a> MissingArgContext<'a> {
    /// The binary name configured on [`App::new`].
    #[must_use]
    pub const fn bin(&self) -> &'a str {
        self.bin
    }

    /// Subcommand segments leading to the failing command, empty at the root.
    #[must_use]
    pub const fn command_path(&self) -> &'a [String] {
        self.command_path
    }

    /// The missing Clap argument's identifier.
    #[must_use]
    pub fn arg_id(&self) -> &'a str {
        self.arg.get_id().as_str()
    }

    /// Build a copy-pasteable command line that supplies `value` for the
    /// missing argument.
    ///
    /// Positional arguments append `value` directly; options prepend `--long`
    /// or `-short`. Values containing whitespace or shell metacharacters are
    /// single-quoted.
    #[must_use]
    pub fn command_line(&self, value: &str) -> String {
        let mut parts = Vec::with_capacity(self.command_path.len().saturating_add(3));
        parts.push(self.bin.to_owned());
        parts.extend(self.command_path.iter().cloned());
        if !self.arg.is_positional() {
            if let Some(long) = self.arg.get_long() {
                parts.push(format!("--{long}"));
            } else if let Some(short) = self.arg.get_short() {
                parts.push(format!("-{short}"));
            }
        }
        parts.push(shell_quote(value));
        parts.join(" ")
    }

    /// Build a [`Suggestion`] for `value` whose `command` is
    /// [`Self::command_line`].
    #[must_use]
    pub fn suggestion(&self, value: impl Into<String>) -> Suggestion {
        let value = value.into();
        let command = self.command_line(&value);
        Suggestion::new(value, command)
    }
}

impl<C> App<C> {
    /// Register a suggester for a specific missing required argument identified
    /// by its subcommand `command_path` (empty for the root command) and Clap
    /// `arg_id`.
    ///
    /// When `suggest` returns an empty vector, the parse error is left
    /// unchanged.
    #[must_use]
    pub fn suggest_missing<F>(
        mut self,
        command_path: impl IntoIterator<Item = impl Into<String>>,
        arg_id: impl Into<String>,
        suggest: F,
    ) -> Self
    where
        F: Fn(&MissingArgContext<'_>) -> Vec<Suggestion> + 'static,
    {
        self.missing_suggesters.by_path.push(PathSuggester {
            path: command_path.into_iter().map(Into::into).collect(),
            arg_id: arg_id.into(),
            suggest: Box::new(suggest),
        });
        self
    }

    /// Register a suggester for any missing required argument whose Clap value
    /// parser produces values of type `T`.
    ///
    /// When `suggest` returns an empty vector, the parse error is left
    /// unchanged.
    #[must_use]
    pub fn suggest_missing_for<T: 'static>(
        mut self,
        suggest: impl Fn(&MissingArgContext<'_>) -> Vec<Suggestion> + 'static,
    ) -> Self {
        self.missing_suggesters.by_type_id.push(TypeSuggester {
            type_id: TypeId::of::<T>(),
            suggest: Box::new(suggest),
        });
        self
    }
}

/// Attach suggestions from registered (and built-in completion) suggesters to
/// `body` when `error` is [`ErrorKind::MissingRequiredArgument`].
pub(in crate::app) fn attach_missing(
    suggesters: &MissingArgSuggesters,
    bin: &str,
    error: &clap::Error,
    command: &Command,
    selected: Option<&ArgMatches>,
    mut body: ErrorBody,
) -> ErrorBody {
    if error.kind() != ErrorKind::MissingRequiredArgument {
        return body;
    }

    let mut built = command.clone();
    built.build();
    let (path, active_cmd, active_matches) = resolve_active(&built, selected);
    let missing_args = missing_arguments(active_cmd, active_matches, body.parse.as_ref());
    if missing_args.is_empty() {
        return body;
    }

    let mut suggestions = Vec::new();
    for arg in missing_args {
        let ctx = MissingArgContext {
            bin,
            command_path: &path,
            arg,
        };
        let found = collect_for_arg(suggesters, &ctx);
        for item in found {
            if !suggestions.iter().any(|existing: &Suggestion| {
                existing.candidate == item.candidate && existing.command == item.command
            }) {
                suggestions.push(item);
            }
        }
    }

    if suggestions.is_empty() {
        return body;
    }

    let base_text = body.text().unwrap_or(body.message.as_str()).to_owned();
    let updated_text = append_try_block(&base_text, &suggestions);
    let parse = body
        .parse
        .take()
        .unwrap_or_else(|| ParseFailure::new("missing_required_argument"))
        .suggestions(suggestions);
    body.with_text(updated_text).parse(parse)
}

fn resolve_active<'a>(
    mut cmd: &'a Command,
    mut matches: Option<&'a ArgMatches>,
) -> (Vec<String>, &'a Command, Option<&'a ArgMatches>) {
    let mut path = Vec::new();
    while let Some((name, sub_matches)) = matches.and_then(ArgMatches::subcommand) {
        let Some(sub_cmd) = cmd.find_subcommand(name) else {
            break;
        };
        path.push(sub_cmd.get_name().to_owned());
        cmd = sub_cmd;
        matches = Some(sub_matches);
    }
    (path, cmd, matches)
}

fn missing_arguments<'a>(
    cmd: &'a Command,
    matches: Option<&ArgMatches>,
    parse: Option<&ParseFailure>,
) -> Vec<&'a Arg> {
    if let Some(tokens) = parse
        .map(|failure| failure.missing.as_slice())
        .filter(|tokens| !tokens.is_empty())
    {
        let candidates: Vec<&Arg> = cmd
            .get_arguments()
            .filter(|arg| tokens.iter().any(|token| matches_missing_token(arg, token)))
            .collect();
        if !candidates.is_empty() {
            return candidates;
        }
    }

    cmd.get_arguments()
        .filter(|arg| {
            arg.is_required_set()
                && matches.is_none_or(|found| !found.contains_id(arg.get_id().as_str()))
        })
        .collect()
}

fn matches_missing_token(arg: &Arg, token: &str) -> bool {
    if token == arg.to_string() {
        return true;
    }
    if let Some(long) = arg.get_long()
        && token
            .strip_prefix("--")
            .and_then(|rest| rest.strip_prefix(long))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    {
        return true;
    }
    if let Some(short) = arg.get_short()
        && token
            .strip_prefix('-')
            .and_then(|rest| rest.strip_prefix(short))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    {
        return true;
    }
    false
}

fn collect_for_arg(
    suggesters: &MissingArgSuggesters,
    ctx: &MissingArgContext<'_>,
) -> Vec<Suggestion> {
    let mut out = Vec::new();
    for rule in &suggesters.by_path {
        if rule.path == ctx.command_path && rule.arg_id == ctx.arg_id() {
            out.extend((rule.suggest)(ctx));
        }
    }
    let value_type = ctx.arg.get_value_parser().type_id();
    for rule in &suggesters.by_type_id {
        if value_type == rule.type_id {
            out.extend((rule.suggest)(ctx));
        }
    }
    #[cfg(feature = "completion")]
    if out.is_empty()
        && ctx.command_path.last().map(String::as_str) == Some("completion")
        && value_type == TypeId::of::<Shell>()
    {
        out.extend(completion_shell_suggestions(ctx));
    }
    out
}

#[cfg(feature = "completion")]
fn completion_shell_suggestions(ctx: &MissingArgContext<'_>) -> Vec<Suggestion> {
    let running = Shell::resolved_running();
    let login = Shell::resolved_login();
    let bin = ctx.bin();
    let build = |shell: Shell, label: &str| {
        let line = shell.completion_line(bin);
        let startup = shell.startup_file();
        ctx.suggestion(shell.cli_name())
            .label(label)
            .note(format!("add `{line}` to {startup}"))
    };
    match (running, login) {
        (Some(run), Some(log)) if run == log => vec![build(run, "current shell")],
        (Some(run), Some(log)) => vec![build(log, "login shell"), build(run, "running shell")],
        (Some(run), None) => vec![build(run, "running shell")],
        (None, Some(log)) => vec![build(log, "login shell")],
        (None, None) => Vec::new(),
    }
}

fn append_try_block(base: &str, suggestions: &[Suggestion]) -> String {
    let mut lines = Vec::with_capacity(suggestions.len().saturating_mul(2).saturating_add(1));
    lines.push("try:".to_owned());
    for suggestion in suggestions {
        let mut entry = format!("  {}", suggestion.command);
        if let Some(label) = &suggestion.label {
            entry.push_str("  (");
            entry.push_str(label);
            entry.push(')');
        }
        lines.push(entry);
        if let Some(note) = &suggestion.note {
            lines.push(format!("    {note}"));
        }
    }
    formatdoc! {
        "{base}

        {block}",
        base = base.trim_end(),
        block = lines.join("\n"),
    }
}

fn shell_quote(value: &str) -> String {
    let needs_quoting = value.is_empty()
        || value.chars().any(|ch| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '\'' | '"' | '$' | '`' | '\\' | ';' | '|' | '&' | '(' | ')' | '<' | '>'
                )
        });
    if !needs_quoting {
        return value.to_owned();
    }
    let escaped = value.replace('\'', "'\\''");
    format!("'{escaped}'")
}
