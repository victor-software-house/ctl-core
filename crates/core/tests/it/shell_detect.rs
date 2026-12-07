//! Shell executable path parsing and metadata for `ctl_core::shell::Shell`.

use ctl_core::shell::Shell;

#[test]
fn from_path_recognises_unix_paths_and_login_prefixes() {
    assert_eq!(Shell::from_path("/bin/bash"), Some(Shell::Bash));
    assert_eq!(Shell::from_path("/bin/zsh"), Some(Shell::Zsh));
    assert_eq!(Shell::from_path("/usr/local/bin/fish"), Some(Shell::Fish));
    assert_eq!(Shell::from_path("/usr/bin/elvish"), Some(Shell::Elvish));
    assert_eq!(
        Shell::from_path("/usr/local/bin/pwsh"),
        Some(Shell::PowerShell)
    );
    assert_eq!(
        Shell::from_path("/usr/bin/powershell"),
        Some(Shell::PowerShell)
    );
    assert_eq!(Shell::from_path("-zsh"), Some(Shell::Zsh));
    assert_eq!(Shell::from_path("-bash"), Some(Shell::Bash));
}

#[test]
fn from_path_recognises_windows_paths_case_and_versions() {
    assert_eq!(
        Shell::from_path(r"C:\Program Files\PowerShell\7\pwsh.exe"),
        Some(Shell::PowerShell)
    );
    assert_eq!(
        Shell::from_path(r"C:\Windows\System32\WindowsPowerShell\v1.0\POWERSHELL.EXE"),
        Some(Shell::PowerShell)
    );
    assert_eq!(
        Shell::from_path(r"C:\msys64\usr\bin\bash.exe"),
        Some(Shell::Bash)
    );
    assert_eq!(
        Shell::from_path("/opt/homebrew/bin/bash-5.2.37"),
        Some(Shell::Bash)
    );
    assert_eq!(Shell::from_path("zsh-5.9"), Some(Shell::Zsh));
    assert_eq!(Shell::from_path("/usr/bin/fish-4.0"), Some(Shell::Fish));
}

#[test]
fn from_path_rejects_unknown_and_non_shell_names() {
    assert_eq!(Shell::from_path("/bin/sh"), None);
    assert_eq!(Shell::from_path("/usr/bin/nu"), None);
    assert_eq!(Shell::from_path("/usr/bin/dash"), None);
    assert_eq!(Shell::from_path("/usr/bin/bash-completion"), None);
    assert_eq!(Shell::from_path(""), None);
    assert_eq!(Shell::from_path("/"), None);
}

#[test]
fn shell_metadata_matches_supported_shells() {
    assert_eq!(Shell::Bash.cli_name(), "bash");
    assert_eq!(Shell::Bash.startup_file(), "~/.bashrc");
    assert_eq!(
        Shell::Bash.completion_line("toy"),
        "source <(toy completion bash)"
    );

    assert_eq!(Shell::Zsh.cli_name(), "zsh");
    assert_eq!(Shell::Zsh.startup_file(), "~/.zshrc");
    assert_eq!(
        Shell::Zsh.completion_line("toy"),
        "source <(toy completion zsh)"
    );

    assert_eq!(Shell::Fish.cli_name(), "fish");
    assert_eq!(Shell::Fish.startup_file(), "~/.config/fish/config.fish");
    assert_eq!(
        Shell::Fish.completion_line("toy"),
        "toy completion fish | source"
    );

    assert_eq!(Shell::PowerShell.cli_name(), "powershell");
    assert_eq!(Shell::PowerShell.startup_file(), "$PROFILE");
    assert_eq!(
        Shell::PowerShell.completion_line("toy"),
        "toy completion powershell | Out-String | Invoke-Expression"
    );

    assert_eq!(Shell::Elvish.cli_name(), "elvish");
    assert_eq!(Shell::Elvish.startup_file(), "~/.config/elvish/rc.elv");
    assert_eq!(
        Shell::Elvish.completion_line("toy"),
        "eval (toy completion elvish | slurp)"
    );
}
