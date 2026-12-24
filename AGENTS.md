# ctl-core workspace

Shared Rust CLI chassis and terminal render engine for `verctl`, `qctl`, `forkctl`, and `rawr`.
Every workspace member is a library crate; none ships a binary.
The repository backlog lives in [`tasks.yaml`](tasks.yaml) (`CTC-###`).

Read the guide for every crate your change touches before editing:

| Crate | Guide | Ownership |
|:--|:--|:--|
| `ctl-agents` | [`crates/agents/README.md`](crates/agents/README.md) | Zero-dependency coding-agent shell environment detection and test-harness scrubbing |
| `ctl-macros` | [`crates/macros/README.md`](crates/macros/README.md) | Zero-`syn`, error-recovering `skill!`, `topic!`, `doc!`, and `text!` DSL proc-macros |
| `ctl-text` | [`crates/text/AGENTS.md`](crates/text/AGENTS.md) | Zero-dependency `StrExt` blank checks plus opt-in styled text, cell widths, wrapping, and `Renderable`; no terminal I/O |
| `ctl-layout` | [`crates/layout/AGENTS.md`](crates/layout/AGENTS.md) | Tables, records, rules, stacks, and indents on `ctl-text`; never emits ANSI escapes |
| `ctl-term` | [`crates/term/AGENTS.md`](crates/term/AGENTS.md) | Per-stream colour policy, depth, width detection, and escape encoding |
| `ctl-input` | [`crates/input/AGENTS.md`](crates/input/AGENTS.md) | Strict YAML, JSON, JSONC, and TOML parsing, garde validation, `.config/<stem>.<ext>` discovery, and line-accurate diagnostics |
| `ctl-fixture` | [`crates/fixture/README.md`](crates/fixture/README.md) | Declarative temporary filesystem and repository fixtures for tests |
| `ctl-git` | [`crates/git/README.md`](crates/git/README.md) | Pure-Rust `gix` helpers, remote URL normalization, and opt-in Smart HTTP v1 push |
| `ctl-forge` | [`crates/forge/README.md`](crates/forge/README.md) | Provider-agnostic host allowlists, `TokenResolver`, redirect-free HTTP, generated GitHub REST (`2026-03-10`), and `cynic` GraphQL |
| `ctl-core` | [`crates/core/AGENTS.md`](crates/core/AGENTS.md) | CLI chassis: shared flags, `App`, `cache`, help, `Document`, `View`, output formats, and JSON envelopes |

## Workspace layout and invariants

This is a virtual Cargo workspace whose root `Cargo.toml` defines `[workspace.package]`, `[workspace.dependencies]`, `[workspace.lints]`, and profiles.
Members live under `crates/` without the `ctl-` prefix (`agents`, `core`, `fixture`, `forge`, `git`, `input`, `layout`, `macros`, `term`, `text`) and inherit shared tables with `workspace = true`.

Dependencies flow strictly downward: `ctl-agents`, `ctl-macros`, `ctl-text`, `ctl-input`, and `ctl-git` depend on no sibling crates, `ctl-forge` depends only on zero-dependency `ctl-text` (`default-features = false`), `ctl-fixture` depends only on `ctl-agents`, `ctl-layout` and `ctl-term` depend on `ctl-text` (never on each other), and `ctl-core` depends on all of them at exact workspace pins (`version = "=x.y.z"`).
Fix any behaviour in the crate that owns it rather than working around it in a higher crate.
Keep `.config/ver.yaml` pins aligned with `[workspace.dependencies]` whenever a member is added or renamed so `ver bump` moves every internal requirement together.

Because every crate here is a library, root `[workspace.lints]` retains `print_stdout` and `print_stderr` denials along with clippy's `allow-print-in-tests` even though the workspace template drops them by default.
Each crate's `README.md` is its crates.io page (checked as doctests via `ReadmeDoctests` in `src/lib.rs`) using the sections: purpose paragraph, What it provides, Example (importing `anstyle` via `ctl_text::anstyle`), Features, Documentation, and License.

## Code style and prose

Use `indoc!`, `formatdoc!`, `writedoc!`, `printdoc!`, `eprintdoc!`, or `concatdoc!` for multiline Rust strings; avoid `concat!` and escaped `\n` in document fixtures unless testing literal control characters or single-line payloads.
Keep explanatory prose in item doc comments rather than inline `//` comments inside function bodies.
Use British spelling (`colour`, `colourless`) in rustdoc and help text while keeping Rust identifiers and flags as defined (`ColorMode`, `--color`).
Wrap Markdown prose with semantic line breaks (one sentence per line, no fixed-column wrap).

## Template, tooling, and CI

Repository setup comes from the shared Copier template (`project: rust-crate`, `layout: workspace`), recorded in `.copier-answers.yml`.
Never edit `.copier-answers.yml` by hand; update tags with `copier update --defaults --vcs-ref <tag>` using the `uv`, `python`, and `copier` pins recorded in `template:check` and the template's `mise.toml`, then verify `git diff --check`.

Shared mise tasks live under `.config/mise/conf.d/*.toml` with helpers in `.config/mise/scripts/`.
Repository-specific tasks live in `mise-tasks/`:

- `check:features` (`mise-tasks/check/features.sh`) discovers every workspace package and non-default feature from `cargo metadata`, compiles each with `--no-default-features` and warnings denied, and verifies multi-feature combinations.
- `check:tree` ensures the `app` feature tree stays free of replaced terminal crates (`comfy-table`, `crossterm`, `anstream`, `anstyle-parse`, `console`).
- `check:size` checks release `.text` budgets in `[workspace.metadata.size]` on Linux x86-64; intentional growth updates the budget in the same PR.

CI calls `victor-software-house/actions/.github/workflows/rust-ci.yml` (`verify / Verify`) and `template-check.yml` (`template / Template`), caching objects through `actions/mbx-cache` (`mr_boxington = true` on stable Rust `1.100.1`).
Nightly Rust handles rustfmt unstable options and docs.rs rustdoc builds (`--cfg docsrs`).
Keep `mise.toml`, `rust-toolchain.toml`, and `rust-version` pinned to the same stable version (`check:toolchain`).
`check:repo` runs zero-compile repository checks (tombi, rumdl, typos, hakkiri prose, shellcheck/shfmt, jactionlint, conftest workflow policy, and OpenSpec).
All dependency-resolving Cargo commands pass `--locked`; `deny:advisories`, `semver`, and `cargo package` run in CI.

## Releases, Git, and changes

Add a `.changeset/*.md` fragment on the same PR that ships user-visible behaviour, and never hand-edit versions or `CHANGELOG.md`.
`.github/workflows/release.yml` calls `verctl`'s reusable release workflow on pushes to `main`, publishing workspace members in dependency order (`ctl-agents`, `ctl-macros`, `ctl-text`, `ctl-input`, `ctl-git`, `ctl-forge`, `ctl-fixture`, `ctl-layout`, `ctl-term`, `ctl-core`) and opening or updating the Version PR for manual merge.

Follow Conventional Commits on `type/number-desc` branches, always merge via PR with lefthook active (never `--no-verify`), and plan behaviour or contract changes in `openspec/changes/<name>/` (validated with `openspec validate <name>`) mapped one-to-one to `tasks.yaml`.
