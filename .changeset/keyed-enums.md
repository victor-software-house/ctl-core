---
ctl-core: patch
---

Add `Keyed<T>` and `VariantKey` in `ctl-input` (re-exported through `ctl_core::input`) to deserialize and serialize externally tagged enums from a single mapping without serde's content buffer, placing every fault on its own node.
