use super::*;

#[test]
fn derive_host_config_preserves_env() {
    let npx_agent = serde_json::json!({
        "distribution": { "npx": { "package": "pkg-a", "env": { "FOO": "1" } } }
    });
    assert_eq!(
        derive_host_config("npx-agent", "Npx", &npx_agent, None).map(|c| c.env),
        Some(BTreeMap::from([("FOO".to_owned(), "1".to_owned())]))
    );
    let uvx_agent = serde_json::json!({
        "distribution": { "uvx": { "package": "pkg-b", "env": { "BAR": "2" } } }
    });
    assert_eq!(
        derive_host_config("uvx-agent", "Uvx", &uvx_agent, None).map(|c| c.env),
        Some(BTreeMap::from([("BAR".to_owned(), "2".to_owned())]))
    );
    let installed_agent = serde_json::json!({
        "installed": { "command": "inst-cmd", "args": [], "env": { "BAZ": "3" } }
    });
    assert_eq!(
        derive_host_config("inst-agent", "Inst", &installed_agent, None).map(|c| c.env),
        Some(BTreeMap::from([("BAZ".to_owned(), "3".to_owned())]))
    );
}

#[test]
fn resolve_catalog_entries_falls_back_to_binary_target_env_for_installed_archive_agents() {
    let catalog = serde_json::json!({
        "host": { "os": "linux", "arch": "x86_64" },
        "agents": [
            {
                "id": "vtcode",
                "name": "VT Code",
                "status": "ready",
                "installed": { "command": "/bin/vtcode", "args": ["acp"] },
                "distribution": {
                    "binary": {
                        "linux-x86_64": {
                            "cmd": "vtcode",
                            "args": ["acp"],
                            "archive": "https://example.com/vtcode.tar.gz",
                            "env": {
                                "VT_ACP_ENABLED": "1",
                                "VT_ACP_ZED_ENABLED": "1"
                            }
                        }
                    }
                }
            },
            {
                "id": "claude-acp",
                "name": "Claude Agent",
                "status": "ready",
                "installed": { "command": "/bin/claude-acp", "args": [] },
                "distribution": {
                    "binary": {
                        "linux-x86_64": {
                            "cmd": "claude-acp",
                            "archive": "https://example.com/claude.tar.gz",
                            "env": { "SHOULD_NOT_APPLY": "1" }
                        }
                    }
                }
            }
        ]
    });
    let entries = resolve_catalog_entries(Some(&catalog), &[]);
    let vt = entries.iter().find(|e| e.id == "vtcode").expect("vtcode entry");
    assert_eq!(
        vt.config.as_ref().map(|c| &c.env),
        Some(&BTreeMap::from([
            ("VT_ACP_ENABLED".to_owned(), "1".to_owned()),
            ("VT_ACP_ZED_ENABLED".to_owned(), "1".to_owned()),
        ]))
    );
    let claude = entries.iter().find(|e| e.id == "claude-acp").expect("claude entry");
    assert_eq!(claude.config.as_ref().map(|c| &c.env), Some(&BTreeMap::new()));
}

fn pi_catalog(status: &str) -> Value {
    serde_json::json!({
        "host": { "os": "linux", "arch": "x86_64" },
        "agents": [{ "id": "pi-acp", "name": "pi ACP", "version": "0.0.36", "status": status, "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }]
    })
}

fn saved_pi(extra: Value) -> StoredConfig {
    let mut raw = serde_json::json!({ "id": "acp-registry:pi-acp", "configId": "acp-registry:pi-acp", "name": "pi ACP", "command": "npx", "args": ["-y", "pi-acp@0.0.36"], "env": {} });
    raw.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    StoredConfig::from_value(&raw).unwrap()
}

#[test]
fn a_manual_install_pi_entry_gives_the_pi_guide() {
    let entries = resolve_catalog_entries(Some(&pi_catalog("manual-install")), &[]);
    let entry = &entries[0];
    assert_eq!(entry.status, AgentStatus::ManualInstall);
    assert!(entry.config.is_none() && !entry.installable);
    let guide = install_guide(entry).expect("a guide");
    for part in ["Pi must be installed", "0.99 or later", "npm install -g --ignore-scripts @earendil-works/pi-coding-agent", "https://pi.dev", "check again"] {
        assert!(guide.text.contains(part), "{part}");
    }
    assert!(guide.text.contains(guide.command));
    assert_eq!(guide.url, "https://pi.dev");
    assert_eq!(crate::selector::entry_disable_reason(entry).as_deref(), Some(guide.text));
    let ready = resolve_catalog_entries(Some(&pi_catalog("ready")), &[]);
    assert_eq!(install_guide(&ready[0]), None);
    assert_eq!(ready[0].config.as_ref().map(|c| c.command.as_str()), Some("npx"));
}

#[test]
fn a_saved_pi_config_waits_for_the_cli_unless_the_user_changed_it() {
    let catalog = pi_catalog("manual-install");
    let status = |extra: Value| resolve_catalog_entries(Some(&catalog), &[saved_pi(extra)])[0].status;
    assert_eq!(status(serde_json::json!({})), AgentStatus::ManualInstall);
    assert_eq!(status(serde_json::json!({ "env": { "PI_ACP_PI_COMMAND": "/opt/pi" } })), AgentStatus::Ready);
    assert_eq!(status(serde_json::json!({ "command": "/opt/pi-acp" })), AgentStatus::Ready);
    assert_eq!(status(serde_json::json!({ "args": ["-y", "pi-acp@0.0.30"] })), AgentStatus::ManualInstall);
    assert_eq!(status(serde_json::json!({ "args": ["-p", "pi-acp", "-p", "@earendil-works/pi-coding-agent", "-c", "pi-acp"] })), AgentStatus::Ready);
    assert_eq!(status(serde_json::json!({ "id": "my-pi" })), AgentStatus::Ready);
    let ready = resolve_catalog_entries(Some(&pi_catalog("ready")), &[saved_pi(serde_json::json!({}))]);
    assert_eq!(ready[0].status, AgentStatus::Ready);
}
