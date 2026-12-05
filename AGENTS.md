# ctl-core workspace

Shared Rust CLI chassis, terminal render engine, declared-input loader, and declarative test-fixture library for `verctl`, `qctl`, `forkctl`, and `rawr`.
Every crate in this workspace is a library; none ships a binary.

This repository's work queue is [`tasks.yaml`](tasks.yaml) (`CTC-###`).
Read the guide of every crate a change touches before editing it:

| Crate | Guide | Owns |
|:--|:--|:--|
| `ctl-text` | [`crates/text/AGENTS.md`](crates/text/AGENTS.md) | Styled text, cell widths, wrapping, and `Renderable` (no terminal I/O) |
| `ctl-layout` | [`crates/layout/AGENTS.md`](crates/layout/AGENTS.md) | Tables, records, rules, stacks, and indents on `ctl-text` (never writes ANSI escapes) |
| `ctl-term` | [`crates/term/AGENTS.md`](crates/term/AGENTS.md) | Colour policy, depth, stream width, and ANSI escape encoding |
| `ctl-input` | [`crates/input/AGENTS.md`](crates/input/AGENTS.md) | Strict TOML/YAML/JSONC/JSON parsing, garde validation, `.config/<stem>.<ext>` discovery, and file/line diagnostics |
| `ctl-fixture` | [`crates/fixture/README.md`](crates/fixture/README.md) | Declarative test fixtures, directory staging, overlays, and git test repos (`tempfile` sole dep) |
| `ctl-core` | [`crates/core/AGENTS.md`](crates/core/AGENTS.md) | CLI chassis: flags, `App`, styled help, `Document`, `View`, formats, JSON envelopes, and Clap `Surface` introspection |

## Workspace layout

The root `Cargo.toml` defines a virtual workspace (`layout: workspace`) with one shared `[workspace.package]` version, `[workspace.dependencies]`, `[workspace.lints]`, and release profiles.
Crates live under `crates/` without the `ctl-` prefix (`core`, `fixture`, `input`, `layout`, `term`, `text`) and inherit workspace metadata.

Dependencies flow in one direction: `ctl-layout` and `ctl-term` depend on `ctl-text`; `ctl-core` depends on `ctl-text`, `ctl-layout`, `ctl-term`, and `ctl-input`, and optionally on `ctl-fixture` (its `fixture` feature); `ctl-input` and `ctl-fixture` depend on no other workspace crate.
Fix a rule in the crate that owns it, never in a layer above it.

`ctl-core` pins sibling workspace crates with exact `=x.y.z` requirements in `[workspace.dependencies]`, kept in sync by `[[pins]]` in `.config/ver.yaml`.
Keep those pins updated whenever a workspace crate is added or renamed.
`ver bump` bumps `workspace.package.version` and `ver release` publishes members in dependency order.

Each crate's `README.md` is its crates.io page and its example runs as a doctest through `ReadmeDoctests` in `src/lib.rs`.
Each crate's `//!` docs are its docs.rs page.
Keep crate READMEs structured consistently: purpose, what it provides, example, features, documentation, and license.
Examples import `anstyle` through `ctl_text::anstyle` so no extra dependency is needed.

## Code and prose conventions

- **Multiline strings:** use `indoc!` / `formatdoc!` / `writedoc!` / `printdoc!` / `eprintdoc!` / `concatdoc!`.
  Never use `concat!` or escaped `\n` in multiline documents unless the literal newline is what the test verifies.
- **Test fixtures:** keep fixtures in `tests/fixtures/` or `crates/*/tests/fixtures/` and load them with `ctl-fixture` (`fixtures!`, `fixture!`, `suite!`, `Root::seed`, `overlay`, `maybe_overlay`, `FixtureDir::git_repo`) or `rstest` `#[files(...)]`.
  Never use raw `env!("CARGO_MANIFEST_DIR")` or `include_str!(concat!(...))` in tests.
- **Comments:** put the why in doc comments on items.
  Avoid inline `//` commentary inside function bodies, and never leave bug postmortems or ticket IDs in comments except `TODO(CTC-###)` or `FIXME(CTC-###)` markers tied to a queued removal task.
- **Spelling:** use British spelling in rustdoc and help prose ("colour", "colourless") and keep Rust identifiers and flags exact (`ColorMode`, `--color`).
- **Markdown:** use Semantic Line Breaks (one sentence per line, no fixed-column hard wrapping).
- **Surface introspection:** downstream CLIs that compile `instructions` and `skill` into the binary with Askama should enable only `ctl-core`'s lightweight `surface-model` feature (pure Clap data, no `minijinja` or `serde`).

## Template, tooling, and CI

Repository configuration comes from the shared Copier template (`project: rust-crate`, `layout: workspace`), recorded in `.copier-answers.yml`.
Template-owned mise tasks live in `.config/mise/conf.d/*.toml` with helpers in `.config/mise/scripts/`.
Repository-owned tasks live in `mise-tasks/`:

- `check:features`: compiles each advertised `ctl-core` feature set independently with warnings denied.
- `check:tree`: verifies the `app` tier does not pull replaced terminal crates (`comfy-table`, `crossterm`, `anstream`, `anstyle-parse`, `console`).
- `check:size`: checks release `.text` size budgets against `[workspace.metadata.size]` on Linux x86-64.

Keep the library-only `print_stdout` / `print_stderr` lints and clippy's `allow-print-in-tests` enabled because every workspace member is a library.
Every cargo command that resolves dependencies passes `--locked`, and `deps` runs locked `cargo metadata` before `cargo-machete`.
Tests run under plain `cargo test` rather than `cargo-nextest` (doc-tests included).
Rust toolchain pins in `mise.toml`, `rust-toolchain.toml`, and `rust-version` move together (`check:toolchain`).

The pull request's CI (`ci.yml` → `rust-ci.yml`) is the verifier; do not compile locally before pushing.
`template.yml` checks Copier drift (`template / Template`).
Update the template via `copier update --defaults --vcs-ref <tag>` and check `git diff --check` before committing.

## Release and workflow

Write a `.changeset/*.md` fragment in the same PR that changes behaviour; never hand-edit versions or `CHANGELOG.md`.
`.config/ver.yaml` configures releases, including `[steps.bench-lock]` (`at.version`) to keep `bench/Cargo.lock` synced during version bumps.
`.github/workflows/release.yml` runs `verctl`'s reusable release workflow on push to `main`, publishing incomplete releases and opening or updating the Version PR on `verctl/release/main`.

Use Conventional Commits on branches named `<type>/<short-topic>`, open PRs for every change, and never bypass hooks with `--no-verify`.
Plan behaviour or contract changes in `openspec/changes/<name>/` (`openspec validate <name>`) mapped to a `tasks.yaml` row.
