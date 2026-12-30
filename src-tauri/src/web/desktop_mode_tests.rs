#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::web::desktop_mode::{
    env_says_off, legacy_chat_history_dir, BrowserHostOptions, LaunchEnv, LaunchFlags,
};
use crate::web::project_registry::ProjectRegistry;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_string()).collect()
}

/// `LaunchFlags::take_with` on a non-root process without
/// `TROUPE_BROWSER_HOST`, whatever the test runner's environment is.
fn take(list: &[&str]) -> Result<(LaunchFlags, Vec<String>), String> {
    LaunchFlags::take_with(args(list), LaunchEnv::default())
}

const SANDBOXED_EXTERNAL: BrowserHostOptions = BrowserHostOptions {
    no_sandbox: false,
    allow_internal: false,
};

#[test]
fn no_launch_flags_leaves_the_arguments_untouched() {
    let (flags, rest) = take(&["--host", "127.0.0.1", "--port", "8190"]).unwrap();
    assert_eq!(
        flags,
        LaunchFlags {
            desktop: false,
            parent_pid: None,
            browser_host: Some(SANDBOXED_EXTERNAL),
            browser_host_off: None,
            browser_host_no_sandbox_because: None,
            browser_host_tabs_will_fail: false,
        }
    );
    assert_eq!(rest, args(&["--host", "127.0.0.1", "--port", "8190"]));
}

#[test]
fn desktop_and_parent_pid_are_taken_off_the_arguments() {
    let (flags, rest) = take(&[
        "--desktop",
        "--host",
        "127.0.0.1",
        "--parent-pid",
        "4242",
        "--port",
        "8190",
    ])
    .unwrap();
    assert_eq!(
        flags,
        LaunchFlags {
            desktop: true,
            parent_pid: Some(4242),
            browser_host: Some(BrowserHostOptions {
                no_sandbox: false,
                allow_internal: true,
            }),
            browser_host_off: None,
            browser_host_no_sandbox_because: None,
            browser_host_tabs_will_fail: false,
        }
    );
    assert_eq!(rest, args(&["--host", "127.0.0.1", "--port", "8190"]));
}

#[test]
fn parent_pid_accepts_the_equals_form() {
    let (flags, rest) = take(&["--parent-pid=17"]).unwrap();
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
fn the_browser_host_is_on_by_default_and_its_flags_come_off_argv() {
    let (flags, rest) = take(&["--port", "8190"]).unwrap();
    assert_eq!(flags.browser_host, Some(SANDBOXED_EXTERNAL));
    assert_eq!(flags.browser_host_off, None);
    assert_eq!(rest, args(&["--port", "8190"]));
    let (flags, rest) = take(&[
        "--browser-host",
        "--browser-host-allow-internal",
        "--port",
        "8190",
    ])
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
fn a_browser_host_switch_alone_keeps_the_host_on_with_that_switch() {
    let (flags, rest) = take(&["--browser-host-no-sandbox"]).unwrap();
    assert_eq!(
        flags.browser_host,
        Some(BrowserHostOptions {
            no_sandbox: true,
            allow_internal: false,
        })
    );
    assert!(rest.is_empty());
}

#[test]
fn no_browser_host_turns_it_off() {
    let (flags, rest) = take(&["--no-browser-host", "--port", "8190"]).unwrap();
    assert_eq!(flags.browser_host, None);
    assert_eq!(flags.browser_host_off, Some("--no-browser-host"));
    assert_eq!(rest, args(&["--port", "8190"]));
    let (flags, _) = take(&["--desktop", "--browser-host", "--no-browser-host"]).unwrap();
    assert_eq!(flags.browser_host, None);
}

#[test]
fn the_env_opt_out_turns_it_off_unless_the_flag_asks_for_it() {
    let env = LaunchEnv {
        browser_host_disabled: true,
        is_root: false,
    };
    let (flags, _) = LaunchFlags::take_with(args(&["--port", "8190"]), env).unwrap();
    assert_eq!(flags.browser_host, None);
    assert_eq!(flags.browser_host_off, Some("TROUPE_BROWSER_HOST=0"));
    let (flags, _) = LaunchFlags::take_with(args(&["--desktop"]), env).unwrap();
    assert_eq!(flags.browser_host, None);
    let (flags, _) = LaunchFlags::take_with(args(&["--browser-host"]), env).unwrap();
    assert_eq!(flags.browser_host, Some(SANDBOXED_EXTERNAL));
}

#[test]
fn the_env_values_that_turn_the_browser_host_off() {
    for off in ["0", "false", "FALSE", "off", "no", " 0 "] {
        assert!(env_says_off(off), "{off:?} must turn it off");
    }
    for on in ["1", "true", "on", "yes", ""] {
        assert!(!env_says_off(on), "{on:?} must keep it on");
    }
}

#[test]
fn rune_desktop_gets_the_browser_host_with_internal_access_and_no_sandbox_as_root() {
    // Rune desktop's launcher (`apps/rune/crates/desktop/src/launcher/process.rs`)
    // starts the server with `--desktop`; that alone yields the browser host.
    let user = LaunchEnv::default();
    let (flags, _) =
        LaunchFlags::take_with(args(&["--desktop", "--parent-pid", "9"]), user).unwrap();
    assert_eq!(
        flags.browser_host,
        Some(BrowserHostOptions {
            no_sandbox: false,
            allow_internal: true,
        })
    );
    let root = LaunchEnv {
        browser_host_disabled: false,
        is_root: true,
    };
    let (flags, _) = LaunchFlags::take_with(args(&["--desktop"]), root).unwrap();
    assert_eq!(
        flags.browser_host,
        Some(BrowserHostOptions {
            no_sandbox: true,
            allow_internal: true,
        })
    );
    assert_eq!(flags.browser_host_off, None);
    assert_eq!(
        flags.browser_host_no_sandbox_because,
        Some("desktop mode runs as root")
    );
    assert!(!flags.browser_host_tabs_will_fail);
}

#[test]
fn a_standalone_root_server_needs_the_no_sandbox_switch_or_an_explicit_ask() {
    let root = LaunchEnv {
        browser_host_disabled: false,
        is_root: true,
    };
    let (flags, _) = LaunchFlags::take_with(args(&["--port", "8190"]), root).unwrap();
    assert_eq!(flags.browser_host, None);
    assert_eq!(
        flags.browser_host_off,
        Some("the server runs as root; pass --browser-host-no-sandbox to turn it on")
    );
    let (flags, _) = LaunchFlags::take_with(args(&["--browser-host-no-sandbox"]), root).unwrap();
    assert_eq!(
        flags.browser_host,
        Some(BrowserHostOptions {
            no_sandbox: true,
            allow_internal: false,
        })
    );
    assert_eq!(
        flags.browser_host_no_sandbox_because,
        Some("--browser-host-no-sandbox was given")
    );
    assert!(!flags.browser_host_tabs_will_fail);
    let (flags, _) = LaunchFlags::take_with(args(&["--browser-host"]), root).unwrap();
    assert_eq!(flags.browser_host, Some(SANDBOXED_EXTERNAL));
    assert_eq!(flags.browser_host_no_sandbox_because, None);
    assert!(flags.browser_host_tabs_will_fail);
}

#[test]
fn a_sandboxed_host_has_no_sandbox_warning_and_working_tabs() {
    let (flags, _) = take(&["--desktop"]).unwrap();
    assert_eq!(flags.browser_host_no_sandbox_because, None);
    assert!(!flags.browser_host_tabs_will_fail);
    let (flags, _) = take(&["--no-browser-host", "--browser-host-no-sandbox"]).unwrap();
    assert_eq!(flags.browser_host, None);
    assert_eq!(flags.browser_host_no_sandbox_because, None);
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
