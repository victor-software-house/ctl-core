//! Interactive TTY `$PAGER` routing for long human-readable output such as
//! `<cli> skill` and `<cli> describe`.
//!
//! When stdout is a terminal, human-readable output pipes through `$PAGER`
//! (defaulting to `less -FRX`). When stdout is piped or redirected, or when
//! `$PAGER` is empty, `cat`, or unavailable to spawn, bytes go straight to
//! stdout without wrapping or shell expansion.

use std::{
    env,
    io::{self, ErrorKind, IsTerminal as _, Write as _},
    mem,
    process::{Command, ExitCode, Stdio},
};

use super::{Destination, Outcome, Present, View, write_stderr, write_stdout};
use crate::format::Output;

/// Default pager argv when `PAGER` is unset in the environment.
const DEFAULT_PAGER: &[&str] = &["less", "-FRX"];

/// Whether stdout is connected to an interactive terminal or a pipe/file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OutputTarget {
    /// Interactive terminal: route through `$PAGER` when enabled.
    Terminal,
    /// Non-terminal pipe or file: write directly to stdout.
    Pipe,
}

impl OutputTarget {
    fn from_stdout() -> Self {
        if io::stdout().is_terminal() { Self::Terminal } else { Self::Pipe }
    }
}

/// Parse a `PAGER` environment variable into an executable and argument vector.
///
/// - `None` (unset) selects `["less", "-FRX"]`.
/// - `Some("")`, whitespace-only, or `Some("cat")` disables paging (`None`).
/// - Otherwise splits words honoring single and double quotes without spawning
///   a shell.
pub(crate) fn parse_pager_command(pager_env: Option<&str>) -> Option<Vec<String>> {
    let Some(raw) = pager_env else {
        return Some(
            DEFAULT_PAGER
                .iter()
                .map(|part| (*part).to_owned())
                .collect(),
        );
    };
    let tokens = split_words(raw);
    let first = tokens.first()?;
    if first == "cat" || first.ends_with("/cat") {
        return None;
    }
    Some(tokens)
}

/// Write `bytes` through `$PAGER` when stdout is an interactive terminal, or
/// straight to stdout when piped.
pub(crate) fn write_paged(bytes: &[u8]) -> io::Result<()> {
    let pager_env = env::var("PAGER").ok();
    write_paged_with(bytes, OutputTarget::from_stdout(), pager_env.as_deref())
}

/// Write `bytes` using an explicit [`OutputTarget`] and `pager_env`.
pub(crate) fn write_paged_with(
    bytes: &[u8],
    target: OutputTarget,
    pager_env: Option<&str>,
) -> io::Result<()> {
    let spawned = match target {
        OutputTarget::Pipe => None,
        OutputTarget::Terminal => parse_pager_command(pager_env).and_then(|command| {
            let (program, args) = command.split_first()?;
            Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .spawn()
                .ok()
        }),
    };
    let Some(mut child) = spawned else {
        return write_stdout(bytes);
    };
    if let Some(mut stdin) = child.stdin.take() {
        let result = stdin.write_all(bytes);
        drop(stdin);
        if let Err(error) = result
            && error.kind() != ErrorKind::BrokenPipe
        {
            let _ = child.wait();
            return Err(error);
        }
    }
    let _ = child.wait();
    Ok(())
}

impl View {
    /// Render `value` like [`Self::show`], routing human-readable stdout output
    /// through `$PAGER` (default `less -FRX`) when stdout is an interactive
    /// terminal.
    ///
    /// Machine formats (`json`, `tsv`, `csv`) and piped stdout always write
    /// directly without spawning a pager.
    ///
    /// # Errors
    ///
    /// Returns an error when the format fails to write `value`, or when
    /// writing to stdout, stderr, or the pager fails.
    pub fn show_paged(self, value: &impl Present) -> io::Result<ExitCode> {
        if self.stream && value.outcome() == Outcome::Success {
            self.stream_single(value)?;
            return Ok(ExitCode::from(value.exit_code()));
        }
        let view = self.settled()?;
        let (format, _) = view.chosen()?;
        let present = || value.present();
        let output = Output::new(value, &present, value.outcome());
        let captured = view.capture_output(&output, value.exit_code(), value.handle())?;
        match captured.stream() {
            Destination::None => {}
            Destination::Stdout if format.machine() => write_stdout(captured.bytes())?,
            Destination::Stdout => write_paged(captured.bytes())?,
            Destination::Stderr => write_stderr(captured.bytes())?,
        }
        Ok(ExitCode::from(value.exit_code()))
    }
}

/// Split a pager command line into argv tokens honoring single quotes, double
/// quotes, and backslash escapes, without invoking a shell.
fn split_words(input: &str) -> Vec<String> {
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }

    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote = Quote::None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Quote::Single if ch == '\'' => quote = Quote::None,
            Quote::Single => current.push(ch),
            Quote::Double => match ch {
                '"' => quote = Quote::None,
                '\\' => match chars.peek().copied() {
                    Some(next @ ('"' | '\\' | '$' | '`')) => {
                        let _ = chars.next();
                        current.push(next);
                    }
                    _ => current.push('\\'),
                },
                other => current.push(other),
            },
            Quote::None => match ch {
                c if c.is_whitespace() => {
                    if in_word {
                        words.push(mem::take(&mut current));
                        in_word = false;
                    }
                }
                '\'' => {
                    quote = Quote::Single;
                    in_word = true;
                }
                '"' => {
                    quote = Quote::Double;
                    in_word = true;
                }
                '\\' => {
                    in_word = true;
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                other => {
                    in_word = true;
                    current.push(other);
                }
            },
        }
    }
    if in_word {
        words.push(current);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_pager_defaults_to_less_frx() {
        assert_eq!(
            parse_pager_command(None),
            Some(vec!["less".to_owned(), "-FRX".to_owned()])
        );
    }

    #[test]
    fn empty_whitespace_or_cat_disables_paging() {
        assert_eq!(parse_pager_command(Some("")), None);
        assert_eq!(parse_pager_command(Some("   \t  ")), None);
        assert_eq!(parse_pager_command(Some("cat")), None);
        assert_eq!(parse_pager_command(Some("cat -v")), None);
    }

    #[test]
    fn parses_quoted_pager_arguments() {
        assert_eq!(
            parse_pager_command(Some(r#""/usr/local/bin/my pager" --flag 'arg one'"#)),
            Some(vec![
                "/usr/local/bin/my pager".to_owned(),
                "--flag".to_owned(),
                "arg one".to_owned(),
            ])
        );
    }
}
