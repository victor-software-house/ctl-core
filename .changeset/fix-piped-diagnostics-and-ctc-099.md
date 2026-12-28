---
"ctl-core": patch
---

Render colorless `annotate-snippets` diagnostics on piped non-JSON formats (such as the default piped `tsv` format) instead of dropping source excerpts and file/line locations, descend through nested YAML mapping headers in `LeadingContext`, and redact full quoted-key non-JSON YAML plain scalars in secret scanning.
