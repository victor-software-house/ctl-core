---
"ctl-core": minor
---

Render piped or redirected stderr errors unwrapped in `Format::write_error` through `Sink::render_error` while keeping terminal and explicit-width wrapping (`CTC-090`), and add `Present::handle` so piped default output prints bare plain handles with zero ANSI escape sequences even under `CLICOLOR_FORCE`, `FORCE_COLOR`, or `--color always` (`CTC-061`).
