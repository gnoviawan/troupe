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
