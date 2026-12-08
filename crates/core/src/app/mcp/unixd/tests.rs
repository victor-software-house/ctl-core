use super::*;

#[test]
fn daemon_config_defaults_overrides_and_install_options_cover_all_branches() {
    let mut config = McpDaemonConfig::default();
    assert_eq!(config, McpDaemonConfig::new());
    assert_eq!(config.socket_path(), None);
    assert_eq!(config.runtime_dir(), None);
    assert_eq!(config.socket_name(), DEFAULT_MCP_SOCKET_NAME);
    assert_eq!(config.bundled_plist_name(), None);
    assert!(
        config.resolve_socket_path("toy").ends_with("toy-mcp.sock"),
        "default socket path ends with <bin>-mcp.sock"
    );
    assert_eq!(config.service("toy").name(), "toy-mcp");
    assert!(config.server_config().limits.idle_timeout > Duration::ZERO);

    config.override_runtime_dir(PathBuf::from("/tmp/rt-unit"));
    assert_eq!(config.runtime_dir(), Some(Path::new("/tmp/rt-unit")));
    config.override_socket_path(PathBuf::from("/tmp/direct-unit.sock"));
    assert_eq!(
        config.socket_path(),
        Some(Path::new("/tmp/direct-unit.sock"))
    );
    config.override_idle_timeout(Duration::from_secs(7));
    assert_eq!(
        config.server_config().limits.idle_timeout,
        Duration::from_secs(7)
    );
    config.override_bundled_plist_name("com.example.unit.plist".to_owned());
    assert_eq!(config.bundled_plist_name(), Some("com.example.unit.plist"));

    let default_sock_cfg = McpDaemonConfig::builder()
        .runtime_dir("/tmp/rt-unit")
        .socket_name(DEFAULT_SOCKET_NAME)
        .build();
    let default_opts = default_sock_cfg.resolved_install_options("toy");
    assert_eq!(default_opts.socket_name, "primary");
    assert!(default_opts.extra_sockets.contains_key(DEFAULT_SOCKET_NAME));

    let custom_collision = McpDaemonConfig::builder()
        .runtime_dir("/tmp/rt-unit")
        .socket_name("custom")
        .install_options(InstallOptions::new().with_socket_name("custom"))
        .build();
    let custom_opts = custom_collision.resolved_install_options("toy");
    assert_eq!(custom_opts.socket_name, DEFAULT_SOCKET_NAME);
    assert!(custom_opts.extra_sockets.contains_key("custom"));
}

#[test]
fn map_lock_error_translates_all_lock_error_variants() {
    let sock = Path::new("/tmp/toy-mcp.sock");
    let lock = Path::new("/tmp/toy-mcp.lock");

    let held = map_lock_error(LockError::AlreadyHeld, sock, lock);
    assert!(
        matches!(held, McpTransportError::DaemonAlreadyRunning { ref path } if path == sock),
        "got {held:?}"
    );

    let unsafe_path = map_lock_error(LockError::UnsafePath, sock, lock);
    assert!(
        matches!(
            unsafe_path,
            McpTransportError::UnsafePath { ref path, source: _ } if path == lock
        ),
        "got {unsafe_path:?}"
    );

    let io_err = map_lock_error(LockError::Io(io::Error::other("io failure")), sock, lock);
    assert!(
        matches!(
            io_err,
            McpTransportError::Io {
                context: _,
                source: _,
            }
        ),
        "got {io_err:?}"
    );
}
