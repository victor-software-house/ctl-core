#!/usr/bin/env bash
#MISE description="Compile each advertised feature set without extra features, warning-free"
# A warning fails the check: an item gated on more features than use it
# compiles unused in some set, and only that set shows it. cargo check takes
# no rustc arguments after --, so the denial goes through RUSTFLAGS.
set -euo pipefail
export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }-D warnings"
cargo check --locked --package ctl-core --no-default-features
cargo check --locked --package ctl-agents --no-default-features
cargo check --locked --package ctl-macros --no-default-features
cargo check --locked --package ctl-fixture --no-default-features
cargo check --locked --package ctl-fixture --no-default-features --features git
cargo check --locked --package ctl-term --no-default-features
for features in live raw-input detect,live detect,raw-input detect,live,raw-input; do
  cargo check --locked --package ctl-term --no-default-features --features "${features}"
done
cargo check --locked --package ctl-input --no-default-features
for features in yaml json jsonc toml json,validate jsonc,validate json,jsonc yaml,validate toml,validate yaml,toml yaml,toml,validate; do
  cargo check --locked --package ctl-input --no-default-features --features "${features}"
done
for features in agent document unsafe-chars render highlight live prompt-core prompt-select prompt-input prompt-form prompt prompt-select,prompt-input app,prompt validate input-yaml input-json input-json,validate input-jsonc input-jsonc,validate input-toml input-toml,validate input fixture usage json cli view help app app,highlight app,usage app,usage,input app,input-toml app,input-json app,input-jsonc error-context app,error-context input-document,input-yaml input-document,input-json input-document,input-jsonc input-document,input-toml input-document,input schema shell shell,view completion shell-init app,shell-init describe skill skill,highlight describe,skill man man,describe,skill mcp mcp,skill mcp,describe,skill mcp-unixd mcp-unixd,skill mcp-unixd,describe,skill app,usage,describe; do
  cargo check --locked --package ctl-core --no-default-features --features "${features}"
done
