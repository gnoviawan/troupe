use serde_json::{Value, json};

use super::*;
use crate::selector::resolve_catalog_entries;

fn agent(id: &str, version: &str, distribution: Value) -> RegistryAgent {
    RegistryAgent { id: id.into(), name: format!("{id} name"), version: version.into(), description: String::new(), distribution: distribution.as_object().cloned().unwrap_or_default() }
}

fn stored(id: &str, command: &str, args: &[&str]) -> StoredConfig {
    StoredConfig::from_value(&json!({ "id": id, "configId": id, "name": id, "command": command, "args": args, "env": {} })).expect("a config")
}

fn entry(id: &str, config: Option<StoredConfig>, installed: Option<&str>) -> SupportedEntry {
    SupportedEntry {
        id: id.into(),
        config_id: registry_config_id(id),
        agent_name: id.into(),
        version: String::new(),
        description: String::new(),
        config,
        status: AgentStatus::Ready,
        installable: false,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: installed.map(str::to_owned),
        external_version: None,
    }
}

#[test]
fn the_bundled_registry_holds_the_snapshot_and_the_overlay() {
    let bundled = bundled_registry();
    assert!(bundled.iter().any(|a| a.id == "claude-acp"));
    assert!(bundled.iter().all(|a| !is_legacy_agent_id(&a.id)));
    let ids: std::collections::BTreeSet<_> = bundled.iter().map(|a| &a.id).collect();
    assert_eq!(ids.len(), bundled.len(), "ids are unique");
}

#[test]
fn a_snapshot_keeps_well_formed_agents_once() {
    let raw = json!([
        { "id": "a", "version": "1", "distribution": {} },
        { "id": "a", "version": "2", "distribution": {} },
        { "id": "b", "name": "", "distribution": {} },
        { "id": "c" },
        "junk",
        { "id": "", "distribution": {} }
    ]);
    let agents = normalize_snapshot(&raw);
    assert_eq!(agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(agents[0].version, "1");
    assert_eq!(agents[1].name, "b", "an empty name falls back to the id");
    assert!(normalize_snapshot(&json!({})).is_empty());
}

#[test]
fn registry_versions_compare_changed_new_and_gone() {
    let bundled = [agent("a", "1", json!({})), agent("b", "1", json!({})), agent("gone", "1", json!({}))];
    let remote = [agent("a", "1", json!({})), agent("b", "2", json!({})), agent("new", "1", json!({}))];
    assert_eq!(compare_registry_versions(&bundled, &remote), (3, vec!["new".to_owned()]));
}

#[test]
fn a_manual_check_reads_the_snapshot_and_says_what_it_found() {
    let mut registry = Registry::default();
    let empty = registry.on_snapshot(CheckReason::Manual, &json!({ "agents": [], "source": "network" }));
    assert!(empty.is_none());
    assert_eq!(check_toast(None, |d| d.to_owned()).1, "Could not check for agent updates.");
    let mut agents: Vec<Value> = bundled_registry().iter().map(|a| json!({ "id": a.id, "name": a.name, "version": a.version, "distribution": a.distribution })).collect();
    let summary = registry.on_snapshot(CheckReason::Manual, &json!({ "agents": agents.clone(), "source": "network", "fetchedAt": "2026-12-01T10:00:00Z" })).expect("a summary");
    assert_eq!(summary.updated_count, 0);
    assert_eq!(check_toast(Some(&summary), |d| d.to_owned()), (ToastTone::Success, "All agents are up to date.".to_owned(), None));
    assert_eq!(registry.last_checked_at.as_deref(), Some("2026-12-01T10:00:00Z"));
    assert!(registry.remote_available());
    assert_eq!(registry.meta("Dec 1").as_deref(), Some("All agents up to date · Checked Dec 1"));

    agents[0]["version"] = json!("999.0.0");
    let summary = registry.on_snapshot(CheckReason::Manual, &json!({ "agents": agents.clone(), "source": "network", "fetchedAt": "x" })).expect("a summary");
    assert_eq!(check_toast(Some(&summary), |d| d.to_owned()).1, "1 agent update available.");
    assert_eq!(registry.meta("then").as_deref(), Some("1 agent update available · Checked then"));

    let cached = registry.on_snapshot(CheckReason::Manual, &json!({ "agents": agents.clone(), "source": "cache", "fetchedAt": "when" })).expect("a summary");
    assert_eq!(
        check_toast(Some(&cached), |d| format!("<{d}>")),
        (ToastTone::Warning, "Couldn't reach the agent registry.".to_owned(), Some("Cached results from <when> show 1 agent update.".to_owned()))
    );
    let background = registry.on_snapshot(CheckReason::Background, &json!({ "agents": agents, "source": "cache" })).expect("a summary");
    assert!(!background.registry_unreachable, "only a manual check reports the cache");
}

#[test]
fn applying_needs_a_snapshot_and_moves_the_target() {
    let mut registry = Registry::default();
    assert!(registry.can_apply().is_err());
    assert!(registry.target().is_empty(), "no drift before a check");
    assert_eq!(registry.active().len(), bundled_registry().len());
    registry.on_snapshot(CheckReason::Background, &json!({ "agents": [{ "id": "x", "version": "2", "distribution": {} }], "source": "network" }));
    assert_eq!(registry.target().len(), 1, "the advisory snapshot is the target");
    assert_eq!(registry.active().len(), bundled_registry().len(), "advisory until applied");
    registry.can_apply().expect("a snapshot");
    registry.applied();
    assert_eq!(registry.active().len(), 1);
    assert!(!registry.remote_available());
    assert_eq!(registry.meta("d"), None, "no fetchedAt, no meta");
}

#[test]
fn a_pin_comes_from_the_launcher_package() {
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(pinned_version("npx", &args(&["-y", "droid@0.218.1", "acp"])).as_deref(), Some("0.218.1"));
    assert_eq!(pinned_version("npx", &args(&["-y", "@scope/agent@1.2.3"])).as_deref(), Some("1.2.3"));
    assert_eq!(pinned_version("npx", &args(&["-y", "@scope/agent"])), None);
    assert_eq!(pinned_version("uvx", &args(&["tool@0.4"])).as_deref(), Some("0.4"));
    assert_eq!(pinned_version("uvx", &args(&["tool@"])), None);
    assert_eq!(pinned_version("/bin/agent", &args(&["-y", "x@1"])), None);
}

#[test]
fn drift_compares_each_spawn_version_with_the_target() {
    let entries = vec![
        entry("pinned", Some(stored("acp-registry:pinned", "npx", &["-y", "pinned@1.0.0"])), None),
        entry("binary", Some(stored("acp-registry:binary", "/opt/binary", &[])), Some("2.0.0")),
        entry("current", Some(stored("acp-registry:current", "npx", &["-y", "current@3.0.0"])), None),
        entry("unsaved", None, Some("1.0.0")),
        entry("unpinned", Some(stored("acp-registry:unpinned", "npx", &["-y", "unpinned"])), None),
    ];
    let mut custom = entry("mine", Some(stored("mine", "/bin/mine", &[])), Some("1"));
    custom.config_id = "mine".into();
    let mut legacy = entry("aliased", Some(stored("acp-registry:old", "npx", &["-y", "aliased@1"])), None);
    legacy.config_id = "acp-registry:old".into();
    let mut all = entries.clone();
    all.push(custom);
    all.push(legacy);
    let basis = spawn_basis(&all);
    assert_eq!(basis.iter().map(|b| b.agent_id.as_str()).collect::<Vec<_>>(), ["pinned", "binary", "current", "aliased"]);
    assert_eq!(basis[3].config_id.as_deref(), Some("acp-registry:old"), "a legacy alias keeps its id");

    let mut registry = Registry::default();
    registry.on_snapshot(
        CheckReason::Background,
        &json!({ "agents": [
            { "id": "pinned", "version": "1.1.0", "distribution": {} },
            { "id": "binary", "version": "2.1.0", "distribution": {} },
            { "id": "current", "version": "3.0.0", "distribution": {} },
            { "id": "aliased", "version": "2", "distribution": {} }
        ], "source": "network" }),
    );
    let drift = drift(&registry, &all);
    assert_eq!(drift.updates.keys().collect::<Vec<_>>(), ["acp-registry:binary", "acp-registry:old", "acp-registry:pinned"]);
    assert_eq!(drift.updates["acp-registry:pinned"].from_version, "1.0.0");
    assert_eq!(drift.updates["acp-registry:pinned"].to_version, "1.1.0");
    assert_eq!(drift.latest, ["acp-registry:current"]);
    assert_eq!(super::drift(&Registry::default(), &all), Drift::default());
}

#[test]
fn launches_derive_npx_then_uvx_then_the_platform_binary() {
    let npx = agent("a", "1", json!({ "npx": { "package": "a@1", "args": ["acp"], "env": { "K": "v" } }, "uvx": { "package": "u" } }));
    assert_eq!(
        derive_agent_config(&npx, "linux-x86_64"),
        Derived::Runnable { name: "a name".into(), command: "npx".into(), args: vec!["-y".into(), "a@1".into(), "acp".into()], env: json!({ "K": "v" }).as_object().cloned().expect("env") }
    );
    let unsafe_npx = agent("b", "1", json!({ "npx": { "package": "-rf" }, "uvx": { "package": "b@2" } }));
    assert!(matches!(derive_agent_config(&unsafe_npx, "x"), Derived::Runnable { ref command, .. } if command == "uvx"));
    let binary = agent("c", "1", json!({ "binary": {
        "linux-x86_64": { "cmd": "./c", "args": ["acp"], "archive": "https://x/c.tar.gz?sig=1" },
        "darwin-aarch64": { "cmd": "./c", "archive": "http://x/c.tar.gz" }
    } }));
    assert!(matches!(derive_agent_config(&binary, "linux-x86_64"), Derived::NeedsInstall { archive_url: Some(ref url), .. } if url == "https://x/c.tar.gz?sig=1"));
    assert!(matches!(derive_agent_config(&binary, "darwin-aarch64"), Derived::NeedsInstall { archive_url: None, .. }), "http is not an archive");
    assert_eq!(derive_agent_config(&binary, "windows-x86_64"), Derived::Unavailable);
    // #3114: the registry ships some agents as the executable itself.
    let url_for = |cmd: &str, archive: &str| match derive_agent_config(&agent("d", "1", json!({ "binary": { "p": { "cmd": cmd, "archive": archive } } })), "p") {
        Derived::NeedsInstall { archive_url, .. } => archive_url,
        other => panic!("a binary: {other:?}"),
    };
    let exe = "https://x/windows-x64/cli_windows_x64.exe";
    assert_eq!(url_for("./cli_windows_x64.exe", exe).as_deref(), Some(exe));
    for (cmd, archive) in [("./goose", "https://x/goose.tar.bz2"), ("./agent.exe", "https://x/setup.exe"), ("./muse", "https://x/download/"), ("./a.exe", "http://x/a.exe")] {
        assert_eq!(url_for(cmd, archive), None, "{archive} for {cmd}");
    }
    assert_eq!(registry_os("macos"), "darwin");
    assert_eq!(platform_arch(&json!({ "host": { "os": "macos", "arch": "aarch64" } })).as_deref(), Some("darwin-aarch64"));
}

fn saved(id: &str, command: &str, env: Value) -> Value {
    json!({ "id": id, "configId": id, "name": "Old", "command": command, "args": ["old"], "env": env, "allowTerminal": true })
}

const CATALOG: &str = r#"{ "host": { "os": "linux", "arch": "x86_64" } }"#;

fn catalog() -> Result<Value, String> {
    Ok(serde_json::from_str(CATALOG).expect("json"))
}

#[test]
fn an_npx_update_opts_in_reads_the_platform_and_saves_the_new_pin() {
    let mut updates = Updates::default();
    let a = agent("droid", "2.0.0", json!({ "npx": { "package": "droid@2.0.0", "env": { "R": "registry", "S": "registry" } } }));
    let existing = saved("acp-registry:droid", "npx", json!({ "S": "mine", "U": "user" }));
    assert_eq!(updates.start("acp-registry:droid", a.clone(), Some(&existing), false, Origin::Settings), Some(Step::OptIn("acp-registry:droid".into())));
    assert_eq!(updates.start("acp-registry:droid", a.clone(), Some(&existing), false, Origin::Settings), None, "a second click joins");
    assert!(updates.running("acp-registry:droid"));
    assert_eq!(updates.opted_in("acp-registry:droid", Ok(())), Some(Step::ReadCatalog));
    let steps = updates.catalog_read(&catalog());
    let [Step::Save(patch)] = steps.as_slice() else { panic!("a save: {steps:?}") };
    // A path edited while the run went stays: the patch goes onto the config as saved now.
    let mut now = existing.clone();
    now["extra"] = json!("edited meanwhile");
    let config = patch.apply(Some(&now)).expect("a config");
    assert_eq!(config["extra"], "edited meanwhile");
    assert_eq!(patch.apply(None), None, "a config removed meanwhile is not re-added");
    assert_eq!(config["command"], "npx");
    assert_eq!(config["args"], json!(["-y", "droid@2.0.0"]));
    assert_eq!(config["name"], "droid name");
    assert_eq!(config["env"], json!({ "R": "registry", "S": "mine", "U": "user" }), "saved values win");
    assert_eq!(config["allowTerminal"], false);
    assert_eq!(
        updates.saved("acp-registry:droid", Ok(())),
        Some(Step::Applied { config_id: "acp-registry:droid".into(), version: "2.0.0".into(), name: "droid name".into(), origin: Origin::Settings })
    );
    assert!(!updates.running("acp-registry:droid"), "a settled run leaves, so a later update starts fresh (#1964)");
    assert_eq!(updates.start("acp-registry:droid", a, Some(&existing), true, Origin::Launcher), Some(Step::ReadCatalog));
}

#[test]
fn a_binary_update_installs_then_saves_the_host_outcome() {
    let mut updates = Updates::default();
    let a = agent("bin", "3", json!({ "binary": { "linux-x86_64": { "cmd": "./bin", "archive": "https://x/bin.zip", "env": { "R": "1" } } } }));
    let existing = saved("acp-registry:bin", "/old/bin", json!({}));
    updates.start("acp-registry:bin", a, Some(&existing), true, Origin::Launcher);
    assert_eq!(updates.catalog_read(&catalog()), [Step::Install { config_id: "acp-registry:bin".into(), agent_id: "bin".into() }]);
    assert_eq!(updates.installed("other", Ok(Some(json!({})))), None);
    let Some(Step::Save(patch)) = updates.installed("acp-registry:bin", Ok(Some(json!({ "command": "/host/bin", "args": ["acp"] })))) else { panic!("a save") };
    let config = patch.apply(Some(&existing)).expect("a config");
    assert_eq!(config["command"], "/host/bin");
    assert_eq!(config["args"], json!(["acp"]));
    assert_eq!(config["env"], json!({ "R": "1" }));
    assert_eq!(config["allowTerminal"], true, "the user's terminal flag stays");
    let failed = updates.saved("acp-registry:bin", Err("disk full".into()));
    assert!(matches!(failed, Some(Step::Failed { ref message, origin: Origin::Launcher, .. }) if message == "disk full"));
}

#[test]
fn claude_updates_through_the_managed_install_without_its_old_key() {
    let mut updates = Updates::default();
    let a = agent("claude-acp", "0.30.0", json!({ "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.30.0" } }));
    let existing = saved("acp-registry:claude-acp", "npx", json!({ "ANTHROPIC_API_KEY": "inline", "KEEP": "1" }));
    updates.start("acp-registry:claude-acp", a, Some(&existing), true, Origin::Settings);
    assert_eq!(updates.catalog_read(&catalog()), [Step::Install { config_id: "acp-registry:claude-acp".into(), agent_id: "claude-acp".into() }]);
    let Some(Step::Save(patch)) = updates.installed("acp-registry:claude-acp", Ok(Some(json!({ "command": "node", "args": ["cli.js"] })))) else { panic!("a save") };
    let config = patch.apply(Some(&existing)).expect("a config");
    assert_eq!(config["env"], json!({ "KEEP": "1" }));
}

#[test]
fn an_update_fails_with_the_reason_react_gives() {
    let failed = |dist: Value, catalog: Result<Value, String>| {
        let mut updates = Updates::default();
        updates.start("c", agent("x", "1", dist), Some(&saved("c", "x", json!({}))), true, Origin::Settings);
        match updates.catalog_read(&catalog).as_slice() {
            [Step::Failed { message, .. }] => message.clone(),
            other => panic!("a failure: {other:?}"),
        }
    };
    assert_eq!(failed(json!({ "binary": { "linux-x86_64": { "cmd": "./x" } } }), catalog()), "Agent x requires a manual install; update it outside Troupe");
    assert_eq!(failed(json!({}), catalog()), "Agent x has no runnable distribution on this platform");
    assert_eq!(failed(json!({}), Err("offline".into())), "offline");
    assert_eq!(failed(json!({}), Ok(json!({}))), "Could not resolve the host catalog");

    let mut updates = Updates::default();
    assert_eq!(updates.start("c", agent("x", "1", json!({})), None, true, Origin::Settings), None, "no saved config: unchanged");
    updates.start("c", agent("x", "1", json!({})), Some(&saved("c", "x", json!({}))), false, Origin::Launcher);
    assert!(matches!(updates.opted_in("c", Err("degraded".into())), Some(Step::Failed { ref message, .. }) if message == "degraded"));
    assert!(!updates.running("c"));
}

#[test]
fn an_install_without_a_command_fails_the_run() {
    let bin = || agent("bin", "3", json!({ "binary": { "linux-x86_64": { "cmd": "./bin", "archive": "https://x/bin.zip" } } }));
    for reply in [None, Some(json!({})), Some(json!({ "command": null, "args": [] })), Some(json!({ "command": " " }))] {
        let mut updates = Updates::default();
        updates.start("c", bin(), Some(&saved("c", "x", json!({}))), true, Origin::Settings);
        updates.catalog_read(&catalog());
        let step = updates.installed("c", Ok(reply.clone()));
        assert!(
            matches!(step, Some(Step::Failed { ref message, .. }) if message == "The install of bin name did not return a command to run."),
            "{reply:?}: {step:?}"
        );
        assert!(!updates.running("c"));
    }
}

#[test]
fn an_applied_update_awaiting_its_restart_is_not_drift() {
    let update = |to: &str| AgentUpdate { agent_id: "x".into(), config_id: "c".into(), from_version: "1".into(), to_version: to.into() };
    let drift = Drift { updates: [("c".to_owned(), update("2"))].into(), latest: vec![] };
    assert!(drift.clone().without_applied(|_| Some("2".into())).updates.is_empty());
    assert_eq!(drift.clone().without_applied(|_| Some("1.5".into())), drift, "a newer release is drift again");
    assert_eq!(drift.clone().without_applied(|_| None), drift);
}

#[test]
fn the_cta_walks_update_updating_restart() {
    assert_eq!(CtaStatus::of(false, false, false).label("2.0"), "Update to 2.0");
    assert_eq!(CtaStatus::of(true, false, true), CtaStatus::Updating);
    assert_eq!(CtaStatus::of(false, true, true).label("2.0"), "Restarting…");
    let ready = CtaStatus::of(false, false, true);
    assert_eq!(ready.label("2.0"), "Restart");
    assert_eq!(ready.a11y("Codex", "2.0"), "Restart Codex with version 2.0");
    assert_eq!(ready.title("Codex", "2.0").as_deref(), Some("Open a new Codex chat on 2.0. Existing chats keep running their current version."));
    assert!(CtaStatus::Updating.busy() && !ready.busy());
    assert_eq!(applied_text(Origin::Settings, "Codex", "2.0"), "Codex updated to 2.0 — your next chat with this agent uses the new version.");
    assert_eq!(applied_text(Origin::Launcher, "Codex", "2.0"), "Codex 2.0 is ready. Your next chat with this agent uses it; existing chats keep running.");
}

#[test]
fn rows_filter_and_show_their_status_and_help() {
    let catalog = json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "claude-acp", "name": "Claude Agent", "version": "1", "description": "Anthropic", "status": "install-required", "distribution": { "npx": { "package": "@x/claude@1" } } },
            { "id": "gemini", "name": "Gemini CLI", "version": "1", "description": "Google", "status": "install-required", "distribution": { "binary": {} } },
            { "id": "vendor", "name": "Vendor", "version": "1", "description": "", "status": "manual-install", "distribution": { "binary": { "linux-x86_64": { "cmd": "vendor", "args": ["--acp"] } } } },
            { "id": "uvtool", "name": "UV", "version": "1", "description": "", "status": "needs-runtime", "distribution": { "uvx": { "package": "uvtool" } } }
        ]
    });
    let entries = resolve_catalog_entries(Some(&catalog), &[stored("mine", "/bin/mine", &[])]);
    assert_eq!(filter(&entries, "  GOOG ").iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["gemini"]);
    assert_eq!(filter(&entries, "").len(), 5);
    let by = |id: &str| entries.iter().find(|e| e.id == id).expect("an entry");
    assert_eq!(warning_line(by("claude-acp"), Some(&catalog)).as_deref(), Some("Open Agent Chat to install the pinned @x/claude@1 package."));
    assert_eq!(warning_line(by("gemini"), Some(&catalog)).as_deref(), Some("Open Agent Chat and choose Install before first use."));
    assert_eq!(warning_line(by("vendor"), Some(&catalog)).as_deref(), Some("Open Agent Chat and save the path to your installed binary."));
    assert_eq!(manual_expected(by("vendor"), Some(&catalog)).as_deref(), Some("Expected: vendor --acp"));
    assert_eq!(status(WarmState::default(), by("uvtool")), ("Needs uv", Tone::Warning, false));
    assert_eq!(status(WarmState::default(), by("vendor")).0, "Manual install");
    let mine = by("mine");
    assert!(is_custom(mine) && !is_custom(by("gemini")));
    assert!(shows_path_editor(mine));
    assert_eq!(status(WarmState { warming: true, ..WarmState::default() }, mine), ("Warming…", Tone::Muted, true));
    assert_eq!(status(WarmState { connected: true, session_ready: true, ..WarmState::default() }, mine).0, "Session ready");
    assert_eq!(status(WarmState { connected: true, ..WarmState::default() }, mine).0, "Warm");
}

#[test]
fn a_path_save_clears_launcher_args_and_export_needs_a_config_id() {
    let launcher = stored("acp-registry:a", "npx", &["-y", "a@1"]);
    assert_eq!(with_path(&launcher, "  ").unwrap_err(), "Enter the path to the ACP binary.");
    let saved = with_path(&launcher, " /bin/a ").expect("a config");
    assert_eq!((saved["command"].clone(), saved["args"].clone()), (json!("/bin/a"), json!([])));
    let binary = stored("acp-registry:b", "/old", &["acp"]);
    assert_eq!(with_path(&binary, "/new").expect("a config")["args"], json!(["acp"]));

    let mine = stored("mine", "/bin/mine", &["x"]);
    let exported: Value = serde_json::from_str(&export_config(&mine).expect("json")).expect("parses");
    assert_eq!(exported, json!({ "configId": "mine", "name": "mine", "command": "/bin/mine", "args": ["x"], "env": {}, "allowTerminal": false }));
    let corrupt = StoredConfig::from_value(&json!({ "id": "c", "name": "C", "command": "c" })).expect("a config");
    assert!(export_config(&corrupt).unwrap_err().contains("configId missing"));

    let list = vec![json!({ "id": "a", "v": 1 }), json!({ "id": "b" })];
    assert_eq!(upsert(&list, json!({ "id": "a", "v": 2 })), [json!({ "id": "a", "v": 2 }), json!({ "id": "b" })]);
    assert_eq!(upsert(&list, json!({ "id": "c" })).len(), 3);
    assert_eq!(without(&list, "a"), [json!({ "id": "b" })]);
}

#[test]
fn failed_background_checks_back_off_and_a_success_throttles() {
    assert_eq!(background_check_allowed_at(None, None, 0), f64::NEG_INFINITY, "the first check runs");
    assert_eq!(background_check_allowed_at(Some(100.0), Some(100.0), 0), 100.0 + MIN_CHECK_INTERVAL_S);
    assert_eq!(background_check_allowed_at(None, Some(10.0), 1), 70.0);
    assert_eq!(background_check_allowed_at(None, Some(10.0), 3), 250.0);
    assert_eq!(background_check_allowed_at(None, Some(10.0), 40), 10.0 + MIN_CHECK_INTERVAL_S, "capped");
    assert_eq!(background_check_allowed_at(Some(0.0), Some(5000.0), 1), 5060.0, "a later failure backs off from itself");
}

#[test]
fn a_standalone_claude_install_does_not_mention_npm() {
    use crate::setup::agents::{Status, detail};
    let catalog = |needs: Value| json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": { "claudeCli": false } },
        "agents": [{ "id": "claude-acp", "name": "Claude Agent", "version": "1", "status": "install-required", "runtimeRequirements": needs,
            "distribution": { "npx": { "package": "@x/claude@1" }, "binary": { "linux-x86_64": { "cmd": "./claude-agent-acp", "archive": "https://x/a.tar.gz" } } } }]
    });
    let standalone = catalog(json!([]));
    let entry = &resolve_catalog_entries(Some(&standalone), &[])[0];
    assert!(entry.installable);
    assert_eq!(detail(entry, Status::Installable), "Troupe downloads and installs it");
    assert_eq!(warning_line(entry, Some(&standalone)).as_deref(), Some("Open Agent Chat and choose Install before first use."));

    let npm = catalog(json!(["node", "npm"]));
    let entry = &resolve_catalog_entries(Some(&npm), &[])[0];
    assert!(entry.installable, "no external Claude CLI is needed");
    assert_eq!(detail(entry, Status::Installable), "Troupe installs it with npm");

    let mut ready = standalone.clone();
    ready["agents"][0]["status"] = json!("ready");
    ready["agents"][0]["installed"] = json!({ "command": "/s/claude-acp/claude-agent-acp", "args": [], "version": "1" });
    let config = resolve_catalog_entries(Some(&ready), &[])[0].config.clone().expect("a launch config");
    assert_eq!(config.command, "/s/claude-acp/claude-agent-acp");
    assert!(config.args.is_empty());
}

#[test]
fn a_manual_install_pi_row_gives_the_pi_guide() {
    let catalog = json!({ "host": { "os": "linux", "arch": "x86_64" }, "agents": [
        { "id": "pi-acp", "name": "pi ACP", "status": "manual-install", "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }
    ]});
    let entries = resolve_catalog_entries(Some(&catalog), &[]);
    let e = &entries[0];
    assert_eq!(status(WarmState::default(), e), ("Manual install", Tone::Warning, false));
    let line = warning_line(e, Some(&catalog)).expect("a warning");
    assert!(line.contains("npm install -g --ignore-scripts @earendil-works/pi-coding-agent"), "{line}");
    assert_eq!(manual_expected(e, Some(&catalog)), None);
    assert!(!shows_path_editor(e));
}
