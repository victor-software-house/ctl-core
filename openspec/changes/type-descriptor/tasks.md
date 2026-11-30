# Tasks

## 1. Spike

- [ ] 1.1 On branch `spike/type-descriptor`, add the derive and the walker for structs, enums, scalars, `Option`, `Vec` and maps, with docs, defaults and choices.
  Verify: the spike's tests render the 10- and 50-type sets identically to the serde arm.
- [ ] 1.2 Add the JSON Schema emitter.
  Verify: its schema matches schemars' for the 10- and 50-type sets.

## 2. Measurement

- [ ] 2.1 Measure both arms at 10 and 50 types, `app` and `schema` tiers, on a Linux x86-64 build host.
  Verify: the numbers, the commands, and whether outputs matched at both sizes are in `docs/research/type-descriptor.md`.

## 3. Decision

- [ ] 3.1 Record adopt or drop by the design's rule, and open the follow-up row when it is adopt.
  Verify: the findings file merges, and `tasks.yaml` shows the follow-up or the drop.
