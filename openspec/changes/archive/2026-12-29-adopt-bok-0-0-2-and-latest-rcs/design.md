# Design: Adopt `bok` 0.0.2 and `unixd` 0.1.0-rc.2 across `ctl-core`

Queue row: [CTC-098][tasks].
Proposal: [proposal.md][proposal].

## Context

`ctl-core` enforces strict release binary-size budgets across 16 feature tiers in [Cargo.toml][cargo-toml] (`tolerance-percent = 2`, notably `cli: 346,880 B`, `help: 469,820 B`, `view: 479,487 B`) and keeps three leaf crates dependency-free (`ctl-agents`, `ctl-text` with `default-features = false`, and `syn`-free `ctl-macros`).
Every `bok` adoption must preserve public signatures, secret redaction, zero-dep contracts, and size budgets.

## Decisions

### 1. Workspace `bok` features and `unixd` bump

Declare `bok = { version = "0.0.2", default-features = false }` in workspace [Cargo.toml][cargo-toml], and opt each member crate into only the derives it uses (`builder`, `with`, `getters`, `enum-str`, `defaults-toml`).
Bump `unixd` from `0.1.0-rc.1` to `0.1.0-rc.2` and remove redundant `"dep:bok"` entries on `skill` and `mcp-unixd` in [`crates/core/Cargo.toml`][core-cargo].

- **Alternative considered:** Keep `bok`'s default features enabled at workspace level and let every crate inherit all macros.
- **Why it lost:** Enabling `defaults-toml` globally compiles `toml_edit` into `bok-macros` even for builds that only need `Builder` or `EnumStr`. Note that `bok-macros` `0.0.2` uses `toml_edit 0.25.22` and `winnow 1.0.5`, which match `ctl-core`'s existing lockfile versions, so `cargo-deny` `multiple-versions = "deny"` remains clean.

### 2. Zero-dep leaf boundaries stay untouched

Do not add `bok` to `ctl-agents`, `ctl-text`, or `ctl-macros`.

- **Alternative considered:** Derive `EnumStr` or `With` inside `ctl-text` and `ctl-agents`.
- **Why it lost:** `ctl-agents` has a zero-dependency contract and `ctl-text` keeps `default-features = false` zero-dep so downstream consumers do not pull proc-macro crates for minimal tiers.

### 3. Wave 1: Zero new crate dependencies

Upgrade all existing `bok` adopters and remove internal argument-count suppressions first:

1. `ctl-forge`:
   - `RetryPolicy`: `#[bok(const, default_impl)]`, removing manual `Default`.
   - `GitHubConfig`: `#[bok(default_impl)]`, removing manual `Default`.
   - `CreatePullRequest<'a>`, `UpdatePullRequest<'a>`, `CreateCommitOnBranchRequest<'a>`, `EnablePullRequestAutoMergeRequest<'a>`: add `Copy` where fields allow and `#[bok(const)]`.
   - `TokenResolver`: `#[bok(default_impl)]`, `iter_into`, `push_into = "env_var"`, `push_into = "token_url_scope"`, simplifying `env_only` and `github_defaults`. Never add `#[bok(derive(Debug))]` because `explicit: Option<String>` holds a secret and `bok`'s default builder `Debug` prints only field state (`Set`/`Unset`).
   - `GitHubClient`: `#[derive(Getters)]` replacing 4 manual getters.
2. `ctl-core`:
   - `SkillTopic`: `push_into = "alias"` and `push_into = "keyword"`.
   - `SkillDoc`: `#[derive(Getters)]` replacing 5 manual getters; `SkillDoc::from_builder` adopts `iter_into`, `push_into`, `insert_into`, and `#[bok(on(Vec<String>, iter_into))]`.
   - `SurfaceCrawl`: drop redundant `state_mod`, add `default_impl`, `push_into`, `push`.
   - `McpDaemonConfig`: `default_impl` and `#[derive(Getters)]` replacing 5 manual getters.
   - `CommandHints` and `BudgetFormula`: `#[derive(With)]` with `#[bok(no_prefix, const_fn)]`.
   - `ServiceMechanism`: `#[derive(EnumStr)]` with `#[bok(copy)]`.
   - Replace 3 internal `#[expect(clippy::too_many_arguments)]` functions with `#[bok::builder]`: `McpServer::new`, `dispatch_parsed_mcp`, and `join_on_levels`.
3. `ctl-fixture`:
   - `SurfaceRunner`: drop redundant `state_mod = "surface_runner_builder"`. Keep manual `.env(key, value)` because `bok`'s `push_into` on `Vec<(String, String)>` accepts one tuple argument rather than two arguments.

- **Alternative considered:** Combine Wave 1 and Wave 2 into one large PR.
- **Why it lost:** Separating Wave 1 proves the `bok 0.0.2` + `unixd 0.1.0-rc.2` upgrade and `ctl-forge`/`ctl-core`/`ctl-fixture` refactors before adding `bok` to `ctl-layout` and `ctl-input` and checking binary-size budgets.

### 4. Wave 2: Boilerplate deletion across `ctl-core`, `ctl-layout`, and `ctl-input`

1. **`With` and `const_fn` discipline:** `bok`'s `#[bok(const_fn)]` on `With` is struct-level and rejects non-skipped heap fields (`String`, `Vec`, `PathBuf`). Apply `#[bok(const_fn)]` only to non-heap structs (`PromptTheme`, `CachePolicy`, `RenderOptions`, `ctl_input::Limits`, `ctl_input::ConfigSearch`). On mixed structs (`SchemaSpec`, `AgentHelp`, `ParseFailure`, `ErrorBody`, `InputProblem`), derive `With` without `const_fn`, using `#[bok(with(skip))]` to preserve any existing `pub const fn` setter.
2. **`FrameContext<'a>`:** Replace `FrameContext::new` (the 4th `too_many_arguments` suppression) with a `#[bok(const)]` `Builder` and `Getters`.
3. **`PromptGlyphs` presets via `bok::Defaults`:** Move the static `unicode`, `cliclack`, and `ascii` glyph tables into `crates/core/src/assets/prompt_glyphs.toml` and derive `bok::Defaults`, `With`, and `Getters`. Callers can still override individual glyphs via `with_*` setters or disable custom themes via default ASCII fallback.
4. **Unit enums via `bok::EnumStr` (`#[bok(copy, trim)]`):**
   - `ctl-layout`: `Frame`, `RowSeparation`, `RecordStyle`, `WidthBalance`.
   - `ctl-core`: `TableFit`, `JsonLayout`, `Shell` (with `alias = "pwsh"`, eliminating duplicated `COMPLETION_SHELLS` and `detect.rs` match), and `ColorMode` (if `cli` size budget stays within 2%).
   - Collapse manual `EnvChoice` string tables in `table_options.rs` and `choice.rs` to `T::NAMES` and `T::parse_str`.
5. **`ctl-input`:** Derive `With` (`const_fn`) on `Limits` across all 21 `Option` fields (including `#[cfg(feature = "yaml")]`), `With` (`const_fn`) + `Getters` on `ConfigSearch`, and `Getters` on `LocatedConfig`.

- **Alternative considered:** Replace `Table`, `NoteBox`, and `RenderOptions`'s three `Option`-wrapping setters with generated `With` setters.
- **Why it lost:** `Table` and `NoteBox` have custom semantic validation and `const fn` constructors; `RenderOptions`'s custom `Option` setters normalize values, so skipping those 3 fields keeps exact behaviour.

### 5. Automatic behaviours and override paths

- `EnumStr` `#[bok(trim)]` trims surrounding ASCII whitespace automatically during `parse_str` and `FromStr`. Callers needing raw untrimmed matching can match `T::NAMES` directly without trimming.
- `PromptGlyphs` loads compile-time presets via `bok::Defaults`; callers override any field via `with_*` or select `PromptGlyphs::ascii()` to disable Unicode glyphs.

## Verification

All compile, clippy, feature-matrix, `cargo-deny`, and 16-tier `check:size` gates run in GitHub Actions CI. Local checks run zero-compile tasks only (`mise run format`, `mise run lint:patterns`, `mise run deps`, `mise run specs`, `mise run specs:budget`, `mise run lint:md`, `mise run lint:prose`).

[tasks]: ../../../../tasks.yaml
[proposal]: proposal.md
[cargo-toml]: ../../../../Cargo.toml
[core-cargo]: ../../../../crates/core/Cargo.toml
