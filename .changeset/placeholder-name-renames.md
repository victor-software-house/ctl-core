---
"ctl-core": "minor"
---

Rename generic placeholder identifiers across `ctl-input` and `ctl-core` public APIs to domain-specific names while preserving serialized wire JSON keys through `#[serde(rename = "...")]`.

In `ctl-input`: `NodeKind` becomes `NodeBody`, `Node::kind` becomes `Node::body`, `Scalar::value` becomes `Scalar::text`, `Entry::value` becomes `Entry::span`, `Fault::Limit::value` becomes `limit`, `Fault::ExpectedKind` becomes `ExpectedShape`, `Fault::InvalidValue` becomes `InvalidInput`, and `Loosened::value` becomes `configured`.

In `ctl-core`: `Envelope::Ok::data` becomes `payload`, `ErrorBody::kind` and `CommandError::kind` become `code`, `ParseFailure` fields become `rejected`, `allowed`, `suggested_inputs`, `received_count`, `expected_count`, and `min_count`, `Suggestion::value` becomes `candidate`, `CommandArgument` fields become `defaults`, `choices`, and `accepts_input`, `ErrorKindDoc::kind` becomes `code`, `Role::Value` becomes `Role::Metavar`, `Text::value` becomes `Text::metavar`, `Span::value` becomes `Span::text`, `Notice::code_value` becomes `Notice::code_str`, `Output::data` becomes `Output::payload`, `Choice::value`/`into_value` and `PromptTheme::value` become `answer`/`into_answer`, `Reply::value` becomes `Reply::single`, and `is_github_actions_value` becomes `is_github_actions_flag`.
