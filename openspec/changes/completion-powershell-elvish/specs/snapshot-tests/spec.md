## MODIFIED Requirements

### Requirement: A rendered script passes its shell's check

A test that renders a shell script SHALL run it through its shell's syntax check.
bash SHALL pass `bash -n` and `shellcheck --shell=bash --enable=all`, zsh `zsh -f -n`, and fish `fish --no-config -n`.
PowerShell SHALL parse through `pwsh`'s language parser with no error, and elvish SHALL evaluate in `elvish` with a stub `edit:` namespace.

#### Scenario: The fish script

- **WHEN** the fish completion script for `toy` is rendered
- **THEN** `fish --no-config -n` exits 0 on it

#### Scenario: The bash script from clap_complete

- **WHEN** the bash completion script for `toy` is rendered
- **THEN** `bash -n` exits 0, and shellcheck exits 0 with only SC2207, SC2181, and SC2250 excluded

#### Scenario: The PowerShell and elvish scripts

- **WHEN** the PowerShell and the elvish completion script for `toy` are rendered
- **THEN** `pwsh` reports no parse error for the first, and `elvish` evaluates the second and exits 0

### Requirement: The shell set is closed

`ctl_core::shell::Shell` and `ctl_core::shell_init::InitShell` SHALL NOT be `#[non_exhaustive]`, and each rustdoc SHALL state that adding a shell is a breaking release.

#### Scenario: A consumer matches every shell

- **WHEN** a consumer matches `Shell::Bash`, `Shell::Zsh`, `Shell::Fish`, `Shell::PowerShell`, and `Shell::Elvish` with no wildcard arm
- **THEN** the match compiles

#### Scenario: A consumer matches every init shell

- **WHEN** a consumer matches `InitShell::Bash`, `InitShell::Zsh`, and `InitShell::Fish` with no wildcard arm
- **THEN** the match compiles
