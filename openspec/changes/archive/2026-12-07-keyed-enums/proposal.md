# Proposal

## Motivation

[CTC-071][ledger] lets a declared input name an enum's variant with a key inside the same mapping, as `type: git` beside the variant's fields.
serde's derive reads that form, `#[serde(tag = "type")]`, through its private `Content` buffer (serde#1183, open since 2018).
The buffer loses number types, and an error lands on the enclosing node instead of the field.

ctl-input already holds the whole document as a located tree before any type reads it.
So it can read the key first and hand the rest of the same mapping to the variant, with no copy.
The template's `serde-buffered-input` rule bans `tag` on input types, and this change gives them the form they lose (operator, 2026-11-30).

## Changes

1. ctl-input gains `VariantKey`, a trait an externally tagged enum implements to name its key, and `Keyed<T>`, the value read through it.
2. ctl-input's Deserializer reads a `Keyed<T>` from a mapping: the key's value names the variant, and the other entries are its fields.
3. Every fault sits on its own node.
   A missing key sits on the mapping, an unknown variant on the key's value, and a bad field on that field.
4. `Keyed<T>` serializes to the same mapping, so output and input keep one shape.

## Capabilities

### New Capabilities

- `keyed-enums`: an enum variant named by a key in its own mapping, read without buffering.

### Modified Capabilities

None.

## Impact

1. Modules: new `ctl-input/src/de/keyed.rs`, the newtype name answered in `ctl-input/src/de/node.rs`, and the re-export in `ctl-input/src/lib.rs` and `ctl-core/src/input.rs`.
2. A patch release, as the API only grows.

[ledger]: ../../../../tasks.yaml
