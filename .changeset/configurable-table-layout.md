---
"ctl-layout": patch
"ctl-core": patch
---

Add configurable table width balance (`WidthBalance::WidestFirst` and `WidthBalance::Proportional`), per-column width shares (`Column::share`, `Table::column_share`, `RenderOptions::column_shares`, `CTL_CORE_COLUMN_SHARES`), and optional wrapped body cell line caps (`Table::max_cell_lines`, `RenderOptions::max_cell_lines`, `CTL_CORE_MAX_CELL_LINES`).
