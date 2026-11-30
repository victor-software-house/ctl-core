# Proposal

## Motivation

[CTC-072][ledger] measures one derive that describes a type at run time, before ctl-core commits to it.
Three gaps in ctl-core's serde model come from the same cause, a type that carries no description of itself:

1. serde has no runtime type information, so the result schema needs schemars as a second derive on every result type.
2. serde's derived code is monomorphised per type and per format, and the `.text` budgets pay for each result type.
3. doc comments, defaults and choices reach help, schema and describe through separate attributes.

A derive that emits a static descriptor of fields, types, docs, defaults and choices could feed one generic walker for rendering, schema and `describe`.
deser and facet each attempt part of this, and neither fits ctl-core's budgets or maturity today (research of 2026-11-30).
The operator chose to measure our own before deciding (operator, 2026-11-30).

## Changes

1. A spike on a branch adds a derive that emits a static descriptor for structs and enums, with doc comments, defaults and unit-variant choices.
2. A generic walker renders a described value through `Present`, and an emitter writes its JSON Schema.
3. `check:size` measures the `size` example at each tier with 10 and 50 result types, against the same types on serde and schemars.
4. A findings file in `docs/research/` records the numbers, compile time, and a decision: adopt through a follow-up change, or drop.

Nothing is released: the spike's code stays on its branch.

## Capabilities

### New Capabilities

- `type-descriptor`: the measured case for describing result types at run time.

### Modified Capabilities

None.

## Impact

1. Only `docs/research/type-descriptor.md` merges; the spike branch is kept as evidence.
2. No dependency or public API changes in this change.

[ledger]: ../../../tasks.yaml
