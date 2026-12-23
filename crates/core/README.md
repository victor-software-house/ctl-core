# ctl-core

Shared Rust CLI chassis built on `clap`.
It is a library crate, not an executable.

Your application owns its domain types and command handlers; `ctl-core` handles argument parsing, help rendering, shared flags, colour policy, terminal layout, output streams, exit codes, and JSON serialization from one serializable result.

```text
Clap types ──→ App ──→ typed domain result ──┬──→ JSON
                                             └──→ Document ──→ pretty/colourless
```

`Document` represents semantic blocks (headings, prose, lists, syntax-highlighted code blocks, fields, compile-time arity-checked typed tables, sections, notices, rules, and verbatim text) without embedded ANSI codes or box-drawing borders, authored fluently via `doc!`/`text!` macros or builders.
[`ctl-text`](https://crates.io/crates/ctl-text), [`ctl-layout`](https://crates.io/crates/ctl-layout), and [`ctl-term`](https://crates.io/crates/ctl-term) handle wrapping, layout, width, and escape encoding at write time.

## What it provides

- Document-rendered `-h`/`--help` and `-V`/`--version` wrapped to terminal width, supporting `after_help` examples, projected `SkillDoc`/`CommandMeta` examples (`ExamplesLayout`, `HelpExamples`), dedicated `AgentHelp` footers, `long_about`/`long_help`, visible aliases, `App::command_metas`, and `App::command_group` sections.
- Reusable CLI flags (`-c`/`--color`, `-f`/`--format`, `--json`, `-n`/`--dry-run`, `-q`/`--quiet`) and `#[command(env_prefix = "MYCTL")]` binding every long option to `MYCTL_<LONG>`.
- Strict stream separation: success writes to stdout, errors write to stderr (leaving stdout empty), JSON never contains ANSI escape bytes, and `--quiet` hides only successful human output.
- Zero-dependency typo suggestions across subcommands (including built-in verbs), long flags, and enumerated values, plus zero-subprocess agent shell detection ([`ctl-agents`](https://crates.io/crates/ctl-agents) re-exported as `ctl_core::agent`) that appends targeted command help on non-JSON exit-2 usage errors.
- Typed `CommandError` values with custom exit codes and machine-readable `kind` tags in the JSON error envelope, plus configurable broken-pipe handling (`App::broken_pipe(BrokenPipe::Fail)`).
- Shell completion (`<bin> completion <SHELL>` for bash, zsh, fish, PowerShell, and elvish) and shell initialization (`<bin> init <SHELL>` for bash, zsh, and fish) behind `completion` and `shell-init`.
- Strict config loading and garde validation with file and line diagnostics via [`ctl-input`](https://crates.io/crates/ctl-input) (`ctl_core::input`), including `Input::place`, `Input::place_key`, `Input::flattened`, `Input::top_level`, `InputError::{try_new, whole}`, and YAML `Tagged<T>`.

## Example

```rust,no_run
use ctl_core::prelude::*;
use serde::Serialize;

#[derive(Parser)]
#[command(version, about = "example")]
struct Cli {
    #[command(flatten)]
    output: OutputArgs,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show status.
    Status,
}

#[derive(Serialize)]
struct Status {
    pending: usize,
}

impl Present for Status {
    fn present(&self) -> Document {
        Document::new().fields(Fields::new().row("pending", self.pending.to_string()))
    }
}

fn main() -> ExitCode {
    App::<Cli>::new("example")
        .view(|cli| cli.output.view())
        .run(|cli| match cli.command {
            Command::Status => Ok(Status { pending: 0 }),
        })
}
```

`example status` renders the record to the terminal, while `example status --format json` serializes the same `Status` struct as plain JSON (or a JSON error envelope on failure).

## Features

The default feature is `app`; enable only the tiers your crate uses:

| Feature | Adds |
|:--|:--|
| `agent` | Zero-dependency coding-agent shell detection via `ctl-agents` (`ctl_core::agent`) |
| `document` | Semantic documents and `doc!`/`text!` macros with no terminal engine |
| `render` | String rendering via `ctl-text`, `ctl-layout`, and `ctl-term` with customizable `Theme` |
| `highlight` | Opt-in `nishiki` syntax highlighting for `CodeBlock` in pretty output |
| `json` | Serde models |
| `view` | Pretty, JSON, and colourless rendering over one model |
| `cli` | Clap helpers (`OutputArgs`, `DryRunArgs`) and parser defaults |
| `help` | Styled help via the document renderer |
| `app` | Full lifecycle: parse, run, present, exit, `CommandCatalog`, and `SurfaceCrawl` |
| `usage` | mise Usage spec (`--usage-spec`) for mounted tasks |
| `describe`, `skill`, `man`, `mcp` | Built-in `describe`, progressive three-tier `skill` (`SkillDoc`), roff `man(1)` pages, and transport-agnostic MCP server over `CommandCatalog` |
| `unsafe-chars` | `unsafe_chars::is_unsafe` and `strip_unsafe` |
| `schema` | JSON Schema for the JSON envelope |
| `validate`, `input-yaml`, `input-json`, `input-toml`, `input` | Shared garde validators and strict config loaders (`input` enables `input-yaml` + `validate`) |
| `shell`, `completion`, `shell-init` | Shell completion and init subcommands |
| `error-context` | Structured Clap parse error context in the JSON error envelope's `parse` field |
| `fixture` | Declarative temporary file trees and CLI surface snapshot runners (`ctl-fixture`) for integration tests |

## Documentation

Full API reference and feature documentation live on [docs.rs](https://docs.rs/ctl-core).

## License

MIT.
