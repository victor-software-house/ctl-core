# ctl-core

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/banner-dark.svg">
  <img src="docs/banner.svg" alt="ctl-core: the shared Rust CLI chassis and its terminal render engine.">
</picture>

Shared Rust CLI chassis, terminal render engine, declared-input loader, and declarative test-fixture library used by `verctl`, `qctl`, `forkctl`, and `rawr`.
Every crate in this workspace is a library released together at one version.

| Crate | Purpose | Docs |
|:--|:--|:--|
| [`ctl-text`](crates/text/README.md) | Styled text, terminal cell widths, wrapping, and the `Renderable` protocol | [docs.rs](https://docs.rs/ctl-text) |
| [`ctl-layout`](crates/layout/README.md) | Tables, key-value fields, rules, stacks, and indentation on `ctl-text` | [docs.rs](https://docs.rs/ctl-layout) |
| [`ctl-term`](crates/term/README.md) | Per-stream colour policy, colour depth, width detection, and ANSI escape encoding | [docs.rs](https://docs.rs/ctl-term) |
| [`ctl-input`](crates/input/README.md) | Strict TOML, YAML, JSONC, and JSON parsing with garde validation and file/line diagnostics | [docs.rs](https://docs.rs/ctl-input) |
| [`ctl-fixture`](crates/fixture/README.md) | Declarative test fixtures, directory trees, overlays, and git test repositories (`tempfile` only) | [docs.rs](https://docs.rs/ctl-fixture) |
| [`ctl-core`](crates/core/README.md) | CLI chassis: shared flags, styled help, `App`, `Document`/`Present`, JSON output, and Clap `Surface` introspection | [docs.rs](https://docs.rs/ctl-core) |

## Dependency layout

```text
ctl-text ──┬──→ ctl-layout ──┬──→ ctl-core
           └──→ ctl-term ────┤
ctl-input ───────────────────┘
ctl-fixture ┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄→ ctl-core (optional `fixture` feature; depends only on tempfile)
```

`ctl-layout` and `ctl-term` each depend on `ctl-text` and never on each other.
`ctl-input` and `ctl-fixture` depend on no other workspace crate.
`ctl-core` re-exports the core crates as `ctl_core::{text, layout, term, input}`.

A CLI built on `ctl-core` returns typed serializable results and maps them to a semantic `Document` through `Present`.
`ctl-layout` formats that document into styled lines, and `ctl-term` encodes ANSI escapes only for the final stream.
JSON output and external text stay plain under every environment variable.

## Development

Read [`AGENTS.md`](AGENTS.md) for workspace rules and links to each crate's guide, and [`docs/presentation.md`](docs/presentation.md) for presentation conventions.
Changes are tracked in [`tasks.yaml`](tasks.yaml), planned in [`openspec/`](openspec/), and released with [verctl](https://github.com/victor-software-house/verctl) from `.changeset/` fragments.

## License

MIT.
