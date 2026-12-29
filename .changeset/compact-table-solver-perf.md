---
"ctl-core": patch
---

Speed up `WidthBalance::Compact` on wide, tall tables via event-heap breakpoint curve construction, zero-allocation scratch reuse, exact branch-and-bound pruning, and cell-budgeted deterministic sampling, and add Gungraun benchmarks, zero-allocation checks, and huge-table snapshots.
