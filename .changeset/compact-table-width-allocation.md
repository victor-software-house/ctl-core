---
"ctl-core": patch
---

Add height-minimizing `WidthBalance::Compact` as the default table width balancer (exact global optimum for two flexible columns and Hurst-Marriott-Moulder steepest marginal-gain allocation with pairwise 2-opt refinement for three or more), expose allocation-free `WrapProfile` / `WrapMetrics` on `ctl_text::Text`, and allow clean UAX #14 break-after line wrapping immediately after `|` in choice lists without invisible characters.
