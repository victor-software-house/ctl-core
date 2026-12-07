---
"ctl-core": patch
---

Replace Clap's contextual `Usage:` line in pretty parse errors with `help::usage_line` so env-populated optional global flags never appear as required arguments and pretty text matches `ErrorBody::usage`.
