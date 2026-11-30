## ADDED Requirements

### Requirement: The spike records a measured decision

The type-descriptor findings SHALL record both arms' `.text` bytes and clean build time, for 10 and 50 result types at the `app` and `schema` tiers.
They SHALL record whether the arms' rendered output and schema match.
They SHALL end in a decision to adopt or drop, by the rule in the design.

#### Scenario: The descriptor arm is smaller

- **WHEN** at both tiers the descriptor arm is no larger at 10 types and smaller at 50, and its outputs match at both sizes
- **THEN** the findings record "adopt" and name the follow-up change

#### Scenario: The descriptor arm is larger

- **WHEN** at either tier the descriptor arm is larger at 10 types or not smaller at 50, or its rendered output or schema differs
- **THEN** the findings record "drop" with the numbers, and ctl-core keeps serde and schemars
