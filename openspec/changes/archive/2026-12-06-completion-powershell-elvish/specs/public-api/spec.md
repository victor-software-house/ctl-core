## MODIFIED Requirements

### Requirement: A closed enum says why it is closed

These enums SHALL NOT be `#[non_exhaustive]`: `Outcome`, `Destination`, `BrokenPipe`, `ColorMode`, `SurfaceRequirement`, `SurfaceScope`, `FlagClash`, `Shell`, and `InitShell`.
Each one's rustdoc SHALL say in one sentence why its set is closed.

#### Scenario: A consumer matches every outcome

- **WHEN** a crate outside ctl-core matches `Outcome::Success` and `Outcome::Error` with no wildcard arm
- **THEN** the match compiles
