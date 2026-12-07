#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::web::desktop_mode::{legacy_chat_history_dir, BrowserHostOptions, LaunchFlags};
use crate::web::project_registry::ProjectRegistry;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_string()).collect()
}

#[test]
fn no_launch_flags_leaves_the_arguments_untouched() {
    let (flags, rest) =
        LaunchFlags::take(args(&["--host", "127.0.0.1", "--port", "8190"])).unwrap();
    assert_eq!(flags, LaunchFlags::default());
    assert_eq!(rest, args(&["--host", "127.0.0.1", "--port", "8190"]));
}

#[test]
fn desktop_and_parent_pid_are_taken_off_the_arguments() {
    let (flags, rest) = LaunchFlags::take(args(&[
        "--desktop",
        "--host",
        "127.0.0.1",
        "--parent-pid",
        "4242",
        "--port",
        "8190",
    ]))
    .unwrap();
    assert_eq!(
        flags,
        LaunchFlags {
            desktop: true,
            parent_pid: Some(4242),
            browser_host: None,
        }
    );
    assert_eq!(rest, args(&["--host", "127.0.0.1", "--port", "8190"]));
}

#[test]
fn parent_pid_accepts_the_equals_form() {
    let (flags, rest) = LaunchFlags::take(args(&["--parent-pid=17"])).unwrap();
    assert_eq!(flags.parent_pid, Some(17));
    assert!(!flags.desktop);
    assert!(rest.is_empty());
}

#[test]
fn a_bad_parent_pid_is_refused() {
    for bad in [
        args(&["--parent-pid"]),
        args(&["--parent-pid", "0"]),
        args(&["--parent-pid", "-3"]),
        args(&["--parent-pid=abc"]),
    ] {
        assert!(
            LaunchFlags::take(bad.clone()).is_err(),
            "{bad:?} must be refused"
        );
    }
}

#[test]
fn legacy_chat_history_is_found_only_when_the_directory_exists() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(legacy_chat_history_dir(dir.path()), None);
    std::fs::create_dir(dir.path().join("acp-chat-history")).unwrap();
    assert_eq!(
        legacy_chat_history_dir(dir.path()),
        Some(dir.path().join("acp-chat-history"))
    );
}

#[test]
fn each_ssh_event_becomes_a_typed_ssh_watch_delta() {
    use crate::ssh::{session, sftp};
    use crate::web::desktop_mode::ssh_delta;
    use serde_json::json;
    use troupe_protocol::ws::SshWatchDelta;

    let events = [
        (
            session::EVENT_PROGRESS,
            json!({ "sessionId": "s1", "stage": "authenticating" }),
            "progress",
        ),
        (
            session::EVENT_HOST_KEY,
            json!({
                "sessionId": "s1", "status": "changed", "host": "h", "port": 22,
                "keyType": "ssh-ed25519", "fingerprint": "SHA256:new",
                "previousFingerprints": ["SHA256:old"],
            }),
            "host_key",
        ),
        (
            session::EVENT_HOST_KEY_RESOLVED,
            json!({ "sessionId": "s1" }),
            "host_key_resolved",
        ),
        (
            session::EVENT_ENDED,
            json!({ "sessionId": "s1", "terminalId": null, "reason": "lost",
                    "exitCode": null, "detail": "reset" }),
            "ended",
        ),
        (
            sftp::EVENT_TRANSFER_PROGRESS,
            json!({ "connectionId": "s1", "remotePath": "/r", "localPath": "/l",
                    "bytesTransferred": 1, "totalBytes": 2, "direction": "download",
                    "status": "in-progress", "error": null }),
            "transfer",
        ),
    ];
    for (event, payload, tag) in events {
        let delta = ssh_delta(event, payload).expect(event);
        assert_eq!(delta["event"], tag);
        let typed: SshWatchDelta = serde_json::from_value(delta.clone()).expect(event);
        assert_eq!(serde_json::to_value(typed).unwrap(), delta, "{event}");
    }
    assert_eq!(
        ssh_delta("ssh-port-forward-status-changed", json!(["s1", {}])),
        None
    );
}

#[test]
fn browser_host_flags_come_off_argv_and_are_off_by_default() {
    let (flags, _) = LaunchFlags::take(args(&["--port", "8190"])).unwrap();
    assert_eq!(flags.browser_host, None);
    let (flags, rest) = LaunchFlags::take(args(&[
        "--browser-host",
        "--browser-host-allow-internal",
        "--port",
        "8190",
    ]))
    .unwrap();
    assert_eq!(
        flags.browser_host,
        Some(BrowserHostOptions {
            no_sandbox: false,
            allow_internal: true,
        })
    );
    assert_eq!(rest, args(&["--port", "8190"]));
}

#[test]
fn a_browser_host_switch_without_the_browser_host_is_refused() {
    let refused = LaunchFlags::take(args(&["--browser-host-no-sandbox"])).unwrap_err();
    assert_eq!(
        refused,
        "--browser-host-no-sandbox and --browser-host-allow-internal need --browser-host"
    );
}

#[test]
fn desktop_startup_migrations_pass_on_a_fresh_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        crate::web::desktop_mode::run_startup_migrations(dir.path()),
        Ok(())
    );
}

#[test]
fn desktop_startup_migrations_refuse_a_corrupt_settings_history() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{"migration-history":"not a history"}"#,
    )
    .unwrap();
    let failure = crate::web::desktop_mode::run_startup_migrations(dir.path()).unwrap_err();
    assert!(
        failure.starts_with("Data migration startup failed:\n"),
        "{failure}"
    );
}

/// The position of the only occurrence of `needle` in `source`.
fn only_position(source: &str, needle: &str) -> usize {
    let position = source
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} not found"));
    assert_eq!(
        source.matches(needle).count(),
        1,
        "{needle} must occur once"
    );
    position
}

#[test]
fn desktop_startup_migrations_run_where_the_tauri_app_runs_them() {
    // Tauri: the SSH manager and the keychain self-test, then the migrations.
    let tauri = include_str!("../lib.rs");
    assert!(
        only_position(tauri, "ssh::credential_store::self_test()")
            < only_position(tauri, "migrations::run_startup_migrations(")
    );

    // The server: after the stores, the legacy imports, the keychain
    // self-test and the SSH manager; before the agent manager exists.
    let server = include_str!("../server_main.rs");
    let migrations = only_position(server, "desktop_mode::run_startup_migrations(");
    for before in [
        "WebStore::open(",
        "SessionPersistence::open(",
        "desktop_mode::with_desktop_legacy(",
        "desktop_mode::spawn_legacy_history_import(",
        "desktop_mode::keychain_self_test",
        "desktop_mode::attach_ssh(",
    ] {
        assert!(
            only_position(server, before) < migrations,
            "{before} must come before the migrations"
        );
    }
    assert!(migrations < only_position(server, "AcpManager::with_persistence_and_host_agents("));
}

#[test]
fn a_desktop_server_starts_with_a_project_folder_that_was_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("projects.json");
    std::fs::write(
        &file,
        serde_json::json!({
            "schemaVersion": 4,
            "projects": [{"id": "p-1", "name": "Gone", "path": tmp.path().join("gone"), "color": "red", "isArchived": false}]
        })
        .to_string(),
    )
    .unwrap();

    let (desktop, _) = LaunchFlags::take(args(&["--desktop"])).unwrap();
    let registry = ProjectRegistry::open_durable(&file, desktop.project_roots()).unwrap();
    assert_eq!(registry.len(), 1, "the project stays listed");

    let (standalone, _) = LaunchFlags::take(args(&[])).unwrap();
    assert!(ProjectRegistry::open_durable(&file, standalone.project_roots()).is_err());
}
