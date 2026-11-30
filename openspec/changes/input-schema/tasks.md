# Tasks

## 1. The schema

- [ ] 1.1 Add `ctl_core::input_schema` behind `input-document`, listing keys through the filter that reads a document, with types, choices, help and defaults as the design says.
  Verify: the scenarios of both requirements pass in CI, and `check:features` and `check:size` pass.
- [ ] 1.2 Document it in the crate docs beside the input document, with a doc-test.
  Verify: `test:doc` passes in CI.
