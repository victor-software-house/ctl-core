# Tasks

## 1. ctl-text

- [ ] 1.1 Add `Link`, `LinkError`, and `MAX_LINK_LEN`, the link on `Span`, `Line`, and `Text`, and keep it through wrapping and cutting.
  Verify: `ctl-text/tests/it/link.rs` covers each scenario of the `styled-text` delta and passes in CI.
- [ ] 1.2 Describe the link in `ctl-text/AGENTS.md`, the crate docs, and the README.
  Verify: `mise run lint:prose` and `mise run lint:md` pass, and the doc tasks pass in CI.

## 2. ctl-term

- [ ] 2.1 Add `Terminal::hyperlinks`, the allow-list, `Hyperlinks`, and `Encoder::hyperlinks`, and pass the decision through `Console`.
  Verify: `ctl-term/tests/it/hyperlinks.rs` covers each scenario of the `terminal-output` delta and passes in CI.
- [ ] 2.2 Describe the rules, the allow-list, and its sources in the crate docs, the README, and `ctl-term/AGENTS.md`.
  Verify: `mise run lint:prose` and the doc tasks pass in CI.

## 3. ctl-core

- [ ] 3.1 Add `document::Text::link` and `file_link`, `Span::link`, and the `Link` re-export, and pass the link in `render.rs`.
  Verify: `ctl-core/tests/hyperlinks.rs` covers each scenario of the `presentation` delta and passes in CI.
- [ ] 3.2 Move the `document` feature onto `ctl-text` and raise each `check:size` budget by the measured amount.
  Verify: `check:size` passes in CI, and the pull request states the numbers.

## 4. Ledger and release

- [ ] 4.1 Add the CTC-073 row, take hyperlinks out of CTC-035, and write a `ctl-core: patch` changeset.
  Verify: `mise run q check` and `openspec validate hyperlinks --strict` pass.
