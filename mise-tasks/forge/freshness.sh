#!/usr/bin/env bash
#MISE description="Fetch latest GitHub 2026-03-10 OpenAPI and GraphQL schemas, regenerate ctl-forge bindings, and report additive or breaking drift"
set -euo pipefail

SPEC_DEST="crates/forge/openapi/api.github.com.2026-03-10.json"
GQL_DEST="crates/forge/graphql/schema.docs.graphql"
SPEC_URL="https://raw.githubusercontent.com/github/rest-api-description/main/descriptions-next/api.github.com/api.github.com.2026-03-10.json"
GQL_URL="https://docs.github.com/public/fpt/schema.docs.graphql"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

curl -fsSL "${SPEC_URL}" -o "${tmp_dir}/spec.json"
curl -fsSL "${GQL_URL}" -o "${tmp_dir}/schema.graphql"

jq -e '.openapi | startswith("3.1")' "${tmp_dir}/spec.json" >/dev/null
grep -q '^type Query' "${tmp_dir}/schema.graphql"

# Strip triple-quoted SDL docstrings so the vendored schema stays compact.
python3 codegen/strip-graphql-docs.py "${tmp_dir}/schema.graphql"

cp "${tmp_dir}/spec.json" "${SPEC_DEST}"
cp "${tmp_dir}/schema.graphql" "${GQL_DEST}"

CARGO_TARGET_DIR="target/codegen" cargo run --locked --manifest-path codegen/Cargo.toml
CARGO_TARGET_DIR="target/codegen" cargo run --locked --manifest-path codegen/Cargo.toml -- --check

if git diff --quiet -- "${SPEC_DEST}" "${GQL_DEST}" crates/forge/src/github/generated.rs crates/forge/src/github/generated/; then
  echo "Forge schemas and generated bindings are up to date."
  exit 0
fi

if cargo test --locked -p ctl-forge --all-features; then
  echo "Additive GitHub schema update detected and verified."
  if [[ "${GITHUB_ACTIONS:-}" == "true" ]]; then
    branch="chore/forge-schema-refresh-$(date -u +%Y%m%d)"
    git config user.name "github-actions[bot]"
    git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
    git checkout -B "${branch}"
    git add "${SPEC_DEST}" "${GQL_DEST}" crates/forge/src/github/generated.rs crates/forge/src/github/generated/
    git commit -m "chore(forge): refresh GitHub 2026-03-10 OpenAPI and GraphQL schemas"
    git push --force-with-lease origin "${branch}"
    pr_body="$(
      cat <<'EOF'
## Motivation

Weekly freshness check found additive updates in GitHub's pinned `2026-03-10` OpenAPI or GraphQL schema.

## Change

Refreshed vendored schemas and regenerated `ctl-forge` bindings with `ctl-forge-codegen`.

## Verification

`ctl-forge-codegen --check` and `cargo test --locked -p ctl-forge --all-features` passed.
EOF
    )"
    gh pr create \
      --title "chore(forge): refresh GitHub 2026-03-10 OpenAPI and GraphQL schemas" \
      --body "${pr_body}" \
      --head "${branch}" || true
  fi
else
  echo "Breaking GitHub schema drift detected: ctl-forge tests failed after regeneration." >&2
  if [[ "${GITHUB_ACTIONS:-}" == "true" ]]; then
    gh issue create \
      --title "forge: breaking drift in GitHub 2026-03-10 schema" \
      --body "Weekly schema freshness run regenerated \`ctl-forge\` against upstream \`2026-03-10\` and \`cargo test -p ctl-forge --all-features\` failed. Inspect run ${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}." || true
  fi
  exit 1
fi
