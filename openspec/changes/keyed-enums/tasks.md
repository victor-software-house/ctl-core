# Tasks

## 1. Reading

- [ ] 1.1 Add `VariantKey` and `Keyed<T>` in `ctl-input/src/de/keyed.rs`, answered by the Deserializer in `de/node.rs`, and re-export them from ctl-input and `ctl_core::input`.
  Verify: the scenarios of the first two requirements pass in CI for YAML, and their equivalents with native integers pass for TOML and JSON.

## 2. Writing

- [ ] 2.1 Serialize `Keyed<T>` as one mapping, key first.
  Verify: the round-trip scenario passes in CI.

## 3. Docs

- [ ] 3.1 Document both types in ctl-input's crate docs beside `Tagged`, with a doc-test, and add a changeset.
  Verify: `test:doc`, `check:features` and `check:size` pass in CI.
