# Design

## Context

Result types today derive `Serialize`, and `JsonSchema` behind the `schema` feature.
`Present` renders through an erased-serde walker, so rendering already pays one generic path, but each type keeps its own derived `Serialize` code.

## Decisions

### 1. What the descriptor holds

A `&'static` value per type: its name, doc comment, and either fields or variants.
A field holds its name, doc comment, default if any, and the descriptor of its type.
Scalars, `Option`, `Vec` and maps have built-in descriptors.

Access to a value goes through one function pointer per field, so the walker stays generic and the per-type code is a table.

### 2. What the spike compares

| Arm | Result types derive |
|:--|:--|
| Today | `Serialize`, `JsonSchema` |
| Descriptor | the new derive only |

Each arm builds the `size` example with 10 and then 50 result types of the same shape, at the `app` and `schema` tiers.
Both use the release profile and the pinned rustc on Linux x86-64.
The findings record `.text` bytes, clean build time, and whether the rendered output and schema are byte-identical between arms.

### 3. The decision rule

Adopt when, at both the `app` and `schema` tiers, the descriptor arm's `.text` is no larger than today's at 10 types and smaller at 50.
Both outputs must also match at 10 and 50 types.
Clean build time is recorded and does not decide the outcome.
Otherwise drop, and record why.

Alternative: adopt facet now.
It lost: 0.50 is still a release candidate, and its schema writer and parser diverge on unknown fields.
A December 2025 measurement also put it at 2.6 times serde's size.

## Risks

1. A hand-written descriptor walker can miss a serde attribute a consumer relies on, such as `rename` or `skip_serializing_if`; the spike lists each attribute it covers.
2. Build time for a proc-macro crate is measured, not assumed.
