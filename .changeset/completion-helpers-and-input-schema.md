---
ctl-core: minor
---

Re-export dynamic completion engine types and add `App::input_schema`.

- Re-export `ArgValueCandidates`, `ArgValueCompleter`, `CompletionCandidate`, `PathCompleter`, `SubcommandCandidates`, `ValueCandidates`, and `ValueCompleter` from `ctl_core::completion`, with `candidate` and `value_completer` helpers so CLIs can register runtime completions without a direct `clap_complete` dependency.
- Add `App::input_schema(&self, path: &[&str]) -> Option<serde_json::Value>` behind `input-document` to emit the JSON Schema for a command's accepted input-document keys, defaults, conflicts, and required argument groups.
