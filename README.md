# ctl-core

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/banner-dark.svg">
  <img src="docs/banner.svg" alt="ctl-core: the shared Rust CLI chassis and its terminal render engine.">
</picture>

Shared Rust CLI chassis and terminal rendering stack powering `verctl`, `qctl`, `forkctl`, and `rawr`.
All six workspace crates are libraries released together at one version.

| Crate | Role | Docs |
|:--|:--|:--|
| [`ctl-text`](crates/text/README.md) | Safe styled text, terminal cell width measurement, and line wrapping | [docs.rs](https://docs.rs/ctl-text) |
| [`ctl-layout`](crates/layout/README.md) | Tables, records, rules, stacks, and indents built on `ctl-text` | [docs.rs](https://docs.rs/ctl-layout) |
| [`ctl-term`](crates/term/README.md) | Per-stream colour policy, colour depth, width detection, and ANSI escape encoding | [docs.rs](https://docs.rs/ctl-term) |
| [`ctl-input`](crates/input/README.md) | Strict YAML, JSON, JSONC, and TOML config parsing with garde validation and line-accurate diagnostics | [docs.rs](https://docs.rs/ctl-input) |
| [`ctl-fixture`](crates/fixture/README.md) | Declarative temporary filesystem and repository fixtures for integration tests | [docs.rs](https://docs.rs/ctl-fixture) |
| [`ctl-core`](crates/core/README.md) | CLI chassis: shared flags, help, typed results rendered to pretty or JSON output, and exit codes | [docs.rs](https://docs.rs/ctl-core) |

## Architecture

```text
ctl-text ──┬──→ ctl-layout ──┬──→ ctl-core
           └──→ ctl-term ────┤
ctl-input ───────────────────┘
ctl-fixture (optional, behind `fixture` feature)
```

`ctl-layout` and `ctl-term` depend on `ctl-text` without depending on each other, and `ctl-input` and `ctl-fixture` have no internal workspace dependencies.
`ctl-core` re-exports the stack under `ctl_core::{text, layout, term, input, fixture}`.

Commands return typed domain values, which `ctl-core` turns into a semantic `Document`.
`ctl-layout` formats that document into styled lines, and `ctl-term` encodes ANSI escapes only at the final stream write, keeping JSON output and untrusted external text free of stray escape codes.

## Contributing

See [`AGENTS.md`](AGENTS.md) for workspace rules and crate guides, and [`docs/presentation.md`](docs/presentation.md) for output presentation details.
Behaviour changes are planned under [`openspec/`](openspec/) and released with [verctl](https://github.com/victor-software-house/verctl) from `.changeset/` fragments.

## License

MIT.
