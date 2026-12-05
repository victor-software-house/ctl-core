#!/usr/bin/env bash
#MISE description="Run the declared-input tests with input-yaml alone and no JSON, JSONC, or TOML"
# Each format feature stays individually opt-in: a build with input-yaml alone
# refuses .json, .jsonc, and .toml files, naming the feature each one needs.
set -euo pipefail
cargo test --locked --package ctl-core --no-default-features --features input-yaml --test it --no-fail-fast -- input_json_off::
