#!/usr/bin/env bash
#MISE description="Compile every workspace crate and advertised feature set without extra features, warning-free"
# A warning fails the check: an item gated on more features than use it
# compiles unused in some set, and only that set shows it. cargo check takes
# no rustc arguments after --, so the denial goes through RUSTFLAGS.
#
# Every workspace package and every non-default feature is discovered from
# `cargo metadata` so adding a crate or Cargo feature can never be skipped.
# Features that intentionally require a companion feature sit in
# NON_STANDALONE_FEATURES and must be covered by at least one entry in
# COMPOUND_CHECKS. Both tables are checked against `cargo metadata`.
set -euo pipefail
export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }-D warnings"
# Features that cannot compile standalone by design (covered in COMPOUND_CHECKS).
NON_STANDALONE_FEATURES=(
  "ctl-core:input-document"
  "ctl-input:validate"
  "ctl-input:source-context"
)

# Multi-feature interaction checks run alongside every standalone feature.
COMPOUND_CHECKS=(
  "ctl-term:detect,live"
  "ctl-term:detect,raw-input"
  "ctl-term:detect,live,raw-input"
  "ctl-input:json,validate"
  "ctl-input:jsonc,validate"
  "ctl-input:json,jsonc"
  "ctl-input:yaml,validate"
  "ctl-input:toml,validate"
  "ctl-input:yaml,toml"
  "ctl-input:yaml,toml,validate"
  "ctl-input:yaml,source-context"
  "ctl-input:toml,source-context"
  "ctl-input:json,source-context"
  "ctl-input:jsonc,source-context"
  "ctl-core:diagnostics,input-yaml"
  "ctl-core:diagnostics,input-toml"
  "ctl-forge:github-git,github-repos,github-pulls"
  "ctl-core:prompt-select,prompt-input"
  "ctl-core:app,prompt"
  "ctl-core:input-json,validate"
  "ctl-core:input-jsonc,validate"
  "ctl-core:input-toml,validate"
  "ctl-core:app,highlight"
  "ctl-core:app,usage"
  "ctl-core:app,usage,input"
  "ctl-core:app,input-toml"
  "ctl-core:app,input-json"
  "ctl-core:app,input-jsonc"
  "ctl-core:app,error-context"
  "ctl-core:input-document,input-yaml"
  "ctl-core:input-document,input-json"
  "ctl-core:input-document,input-jsonc"
  "ctl-core:input-document,input-toml"
  "ctl-core:input-document,input"
  "ctl-core:shell,view"
  "ctl-core:app,shell-init"
  "ctl-core:skill,highlight"
  "ctl-core:describe,skill"
  "ctl-core:man,describe,skill"
  "ctl-core:mcp,skill"
  "ctl-core:mcp,describe,skill"
  "ctl-core:mcp-unixd,skill"
  "ctl-core:mcp-unixd,describe,skill"
  "ctl-core:app,usage,describe"
  "ctl-core:forge-github-git,forge-github-repos,forge-github-pulls"
  "ctl-core:git-push,forge-github-git,forge-github-repos,forge-github-pulls"
)

metadata="$(cargo metadata --locked --no-deps --format-version 1)"

feature_exists() {
  local pkg="$1"
  local feat="$2"
  jq -e --arg pkg "${pkg}" --arg feat "${feat}" \
    '.packages[] | select(.name == $pkg) | .features | has($feat)' \
    <<<"${metadata}" >/dev/null
}

is_non_standalone() {
  local key="$1"
  local entry
  for entry in "${NON_STANDALONE_FEATURES[@]}"; do
    if [[ "${entry}" == "${key}" ]]; then
      return 0
    fi
  done
  return 1
}

# Verify that every package and feature named in the tables actually exists.
for entry in "${NON_STANDALONE_FEATURES[@]}"; do
  pkg="${entry%%:*}"
  feat="${entry#*:}"
  if ! feature_exists "${pkg}" "${feat}"; then
    echo "check:features: unknown NON_STANDALONE_FEATURES entry ${entry}" >&2
    exit 1
  fi
  covered=0
  for compound in "${COMPOUND_CHECKS[@]}"; do
    c_pkg="${compound%%:*}"
    c_feats=",${compound#*:},"
    if [[ "${c_pkg}" == "${pkg}" && "${c_feats}" == *",${feat},"* ]]; then
      covered=1
      break
    fi
  done
  if ((covered == 0)); then
    echo "check:features: ${entry} is excluded standalone but missing from COMPOUND_CHECKS" >&2
    exit 1
  fi
done

for entry in "${COMPOUND_CHECKS[@]}"; do
  pkg="${entry%%:*}"
  feats="${entry#*:}"
  IFS=',' read -r -a feat_list <<<"${feats}"
  for feat in "${feat_list[@]}"; do
    if ! feature_exists "${pkg}" "${feat}"; then
      echo "check:features: unknown feature ${pkg}:${feat} in COMPOUND_CHECKS (${entry})" >&2
      exit 1
    fi
  done
done
# 1. Check every workspace member with --no-default-features and each standalone feature.
while IFS= read -r pkg; do
  cargo check --locked --package "${pkg}" --no-default-features
  while IFS= read -r feat; do
    if is_non_standalone "${pkg}:${feat}"; then
      continue
    fi
    cargo check --locked --package "${pkg}" --no-default-features --features "${feat}"
  done < <(jq -r --arg pkg "${pkg}" \
    '.packages[] | select(.name == $pkg) | .features | keys[] | select(. != "default")' \
    <<<"${metadata}")
done < <(jq -r '.packages[].name' <<<"${metadata}")

# 2. Check explicit multi-feature combinations.
for entry in "${COMPOUND_CHECKS[@]}"; do
  pkg="${entry%%:*}"
  feats="${entry#*:}"
  cargo check --locked --package "${pkg}" --no-default-features --features "${feats}"
done
