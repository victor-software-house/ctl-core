---
"ctl-core": patch
---

Add missing-required-argument suggesters (`App::suggest_missing`, `App::suggest_missing_for`, `MissingArgContext`, `model::Suggestion`, `ParseFailure::suggestions`) and automatic running/login shell detection (`Shell::from_path`, `Shell::resolved_login`, `Shell::resolved_running`, `Shell::cli_name`, `Shell::startup_file`, `Shell::completion_line`) for `completion` without `<SHELL>`.
