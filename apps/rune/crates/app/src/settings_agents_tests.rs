use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::tests::{present, runtime_with, tap};

const DROID: &str = "acp-registry:droid";

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn calls(rt: &Runtime<State>, want: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn agent_writes(rt: &Runtime<State>) -> Vec<(u64, Value)> {
    calls(rt, WsRequestType::StoreWrite).into_iter().filter(|(_, p)| p["key"] == "shared/lww/acp/agents").collect()
}

fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    edit(rt, move |s| s.apply(Output::Reply { call, result: result.map(Some) }));
}

fn catalog() -> Value {
    json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "droid", "name": "Factory Droid", "version": "1.0.0", "description": "Droid agent", "status": "ready", "distribution": { "npx": { "package": "droid@1.0.0" } } },
            { "id": "gemini", "name": "Gemini CLI", "version": "1", "description": "", "status": "install-required", "distribution": { "binary": {} } }
        ]
    })
}

fn saved() -> Value {
    json!([
        { "id": DROID, "configId": DROID, "name": "Factory Droid", "command": "npx", "args": ["-y", "droid@1.0.0"], "env": { "MINE": "1" } },
        { "id": "mine", "configId": "mine", "name": "Mine", "command": "/bin/mine", "args": [], "env": {} }
    ])
}

/// Settings → Agents with the configs read and the catalog in.
fn opened() -> Runtime<State> {
    let mut s = crate::tests::loaded();
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    let read = s
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(*call),
            _ => None,
        })
        .expect("the configs are read");
    s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 3, "value": { "_version": 1, "data": saved() } }))) });
    s.acp_catalog_fetched(Ok(catalog()));
    let mut rt = runtime_with(s, (1280.0, 900.0));
    edit(&mut rt, |s| s.open_settings(Some(model::settings::agents::PAGE)));
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(catalog())));
    rt
}

fn snapshot(version: &str) -> Value {
    json!({ "source": "network", "fetchedAt": "2026-12-01T10:00:00Z", "agents": [
        { "id": "droid", "name": "Factory Droid", "version": version, "distribution": { "npx": { "package": format!("droid@{version}") } } }
    ] })
}

fn check(rt: &mut Runtime<State>, version: &str) {
    tap(rt, "check-updates");
    let (call, payload) = calls(rt, WsRequestType::FetchAcpRegistrySnapshot).pop().expect("a check");
    assert_eq!(payload, json!({ "reason": "manual" }));
    reply(rt, call, Ok(snapshot(version)));
}

fn toasted(rt: &Runtime<State>, title: &str) -> bool {
    rt.state.toasts.visible().iter().any(|t| t.title == title)
}

#[test]
fn the_page_lists_each_agent_with_its_status() {
    let rt = opened();
    for key in ["settings-available-agents", "agents-filter", "agent-row-droid", "agent-row-gemini", "agent-row-mine", "copy-json", "remove"] {
        assert!(present(&rt, key), "the page shows {key}");
    }
    assert!(!present(&rt, "update"), "no drift before a check");
}

#[test]
fn a_filter_with_no_match_offers_to_clear_it() {
    let mut rt = opened();
    edit(&mut rt, |s| s.agents_ui.filter = rune::TextEdit::new("zzz"));
    assert!(present(&rt, "agents-empty"));
    tap(&mut rt, "clear-filter");
    assert!(present(&rt, "agent-row-droid"));
}

#[test]
fn a_manual_check_shows_the_drift_and_the_update_saves_the_new_pin() {
    let mut rt = opened();
    check(&mut rt, "1.1.0");
    // The summary counts against the whole bundled registry, which this snapshot mostly lacks.
    assert!(rt.state.toasts.visible().iter().any(|t| t.title.ends_with("agent updates available.")));
    assert!(present(&rt, "drift"));
    tap(&mut rt, "update");
    let (call, payload) = calls(&rt, WsRequestType::SetCatalogOptIn).pop().expect("the click is the opt-in");
    assert_eq!(payload, json!({ "enabled": true }));
    reply(&mut rt, call, Ok(Value::Null));
    assert!(rt.state.agents_ui.registry.active_remote);
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(catalog())));
    let (write, payload) = agent_writes(&rt).pop().expect("the new launch is saved");
    let saved = &payload["value"]["data"][0];
    assert_eq!(saved["args"], json!(["-y", "droid@1.1.0"]));
    assert_eq!(saved["env"], json!({ "MINE": "1" }));
    reply(&mut rt, write, Ok(json!({ "revision": 4 })));
    assert_eq!(rt.state.session.chat.acp.pending_restart_version(DROID), Some("1.1.0"), "chats on the old version get the banner");
    assert!(toasted(&rt, "Factory Droid updated to 1.1.0 — your next chat with this agent uses the new version."));
    assert!(!rt.state.agents_ui.updates.running(DROID));
    assert!(!present(&rt, "update"), "Update does not come back before the catalog refresh lands");
}

/// An update of droid to 1.1.0 waiting on the catalog read.
fn updating() -> Runtime<State> {
    let mut rt = opened();
    check(&mut rt, "1.1.0");
    tap(&mut rt, "update");
    let (call, _) = calls(&rt, WsRequestType::SetCatalogOptIn).pop().expect("an opt-in");
    reply(&mut rt, call, Ok(Value::Null));
    rt
}

#[test]
fn the_update_saves_onto_the_config_as_saved_now() {
    let mut rt = updating();
    let mut now = saved();
    now[0]["env"] = json!({ "MINE": "2" });
    edit(&mut rt, move |s| s.agents_loaded(Some(now)));
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(catalog())));
    let (_, payload) = agent_writes(&rt).pop().expect("a save");
    let droid = &payload["value"]["data"][0];
    assert_eq!(droid["env"], json!({ "MINE": "2" }), "a change made while the run went stays");
    assert_eq!(droid["args"], json!(["-y", "droid@1.1.0"]));
}

#[test]
fn a_config_removed_during_its_update_is_not_re_added() {
    let mut rt = updating();
    edit(&mut rt, |s| s.agents_loaded(Some(json!([saved()[1].clone()]))));
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(catalog())));
    assert!(agent_writes(&rt).is_empty(), "nothing is written");
    assert!(toasted(&rt, "The agent was removed before its update was saved."));
    assert!(!rt.state.agents_ui.updates.running(DROID));
    assert_eq!(rt.state.session.chat.acp.pending_restart_version(DROID), None);
}

#[test]
fn failed_background_checks_back_off_across_reconnects() {
    let mut rt = opened();
    let checks = |rt: &Runtime<State>| calls(rt, WsRequestType::FetchAcpRegistrySnapshot);
    let reconnect_and_tick = |rt: &mut Runtime<State>, at: f64| {
        edit(rt, move |s| {
            s.now = at;
            s.agents_link_live();
            s.now = at + 5.0;
            s.agents_tick(at + 5.0);
        });
    };
    reconnect_and_tick(&mut rt, 1_000.0);
    let (call, payload) = checks(&rt).pop().expect("a background check");
    assert_eq!(payload, json!({ "reason": "background" }));
    reply(&mut rt, call, Err(WsError { code: "IO".into(), message: "offline".into(), details: None }));
    reconnect_and_tick(&mut rt, 1_010.0);
    assert_eq!(checks(&rt).len(), 1, "a reconnect right after a failure does not ask again");
    assert_eq!(rt.state.agents_ui.next_check, Some(1_065.0), "it retries when the backoff ends");
    edit(&mut rt, |s| {
        s.now = 1_065.0;
        s.agents_tick(1_065.0);
    });
    let (call, _) = checks(&rt).pop().expect("the retry");
    assert_eq!(checks(&rt).len(), 2);
    reply(&mut rt, call, Ok(snapshot("1.0.0")));
    reconnect_and_tick(&mut rt, 1_100.0);
    assert_eq!(checks(&rt).len(), 2, "a success throttles the next for 30 minutes");
}

#[test]
fn an_unreachable_registry_warns_with_the_cached_result() {
    let mut rt = opened();
    tap(&mut rt, "check-updates");
    let (call, _) = calls(&rt, WsRequestType::FetchAcpRegistrySnapshot).pop().expect("a check");
    let mut cached = snapshot("1.0.0");
    cached["source"] = json!("cache");
    reply(&mut rt, call, Ok(cached));
    assert!(toasted(&rt, "Couldn't reach the agent registry."));
    assert!(present(&rt, "latest"), "a current agent says Latest");
}

#[test]
fn a_failed_opt_in_ends_the_update_with_its_reason() {
    let mut rt = opened();
    check(&mut rt, "2.0.0");
    tap(&mut rt, "update");
    let (call, _) = calls(&rt, WsRequestType::SetCatalogOptIn).pop().expect("an opt-in");
    reply(&mut rt, call, Err(WsError { code: "DEGRADED".into(), message: "degraded mode".into(), details: None }));
    assert!(toasted(&rt, "degraded mode"));
    assert!(agent_writes(&rt).is_empty());
    assert!(!rt.state.agents_ui.updates.running(DROID));
}

#[test]
fn removing_a_custom_agent_asks_then_deletes_its_config() {
    let mut rt = opened();
    tap(&mut rt, "remove");
    assert_eq!(rt.state.agents_ui.removing.as_ref().map(|r| r.1.as_str()), Some("Mine"));
    edit(&mut rt, |s| {
        let (id, name) = s.agents_ui.removing.clone().expect("asking");
        s.agents_delete(&id, &name, true);
    });
    let (write, payload) = agent_writes(&rt).pop().expect("the list is saved");
    assert_eq!(payload["value"]["data"].as_array().map(Vec::len), Some(1));
    reply(&mut rt, write, Ok(json!({ "revision": 4 })));
    assert!(toasted(&rt, "Mine removed"));
    assert!(rt.state.agents_ui.removing.is_none());
    assert!(!present(&rt, "agent-row-mine"));
}

#[test]
fn a_failed_path_save_restores_the_list() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.agents_ui.paths.insert("mine".into(), rune::TextEdit::new("/opt/mine"));
        s.agents_save_path("mine");
    });
    assert_eq!(rt.state.session.composer.agents.iter().find(|a| a.id == "mine").map(|a| a.raw["command"].clone()), Some(json!("/opt/mine")));
    let (write, _) = agent_writes(&rt).pop().expect("a save");
    reply(&mut rt, write, Err(WsError { code: "IO".into(), message: "disk full".into(), details: None }));
    assert!(toasted(&rt, "disk full"));
    assert_eq!(rt.state.session.composer.agents.iter().find(|a| a.id == "mine").map(|a| a.raw["command"].clone()), Some(json!("/bin/mine")));
}

#[test]
fn the_launcher_offers_the_update_for_its_agent() {
    let mut rt = opened();
    check(&mut rt, "1.1.0");
    let host = Host::Launcher("p-a".into());
    edit(&mut rt, |s| s.session.composer.picked = Some(DROID.into()));
    let t = theme::tokens(theme::DEFAULT_FAMILY, false);
    assert!(rt.state.launcher_update_cta(t, &host, false).is_some());
    assert!(rt.state.launcher_update_cta(t, &Host::Chat("chat-1".into()), false).is_none());
    edit(&mut rt, |s| s.agents_update(DROID, model::settings::agents::Origin::Launcher));
    assert!(rt.state.agents_ui.updates.running(DROID), "Updating… while the run goes");
}

fn paste(rt: &mut Runtime<State>, text: &str) {
    edit(rt, move |s| s.settings_ui.custom_agent.json = rune::TextEdit::new(text));
}

fn finish_add(rt: &mut Runtime<State>) -> (u64, Value) {
    tap(rt, "save");
    assert!(present(rt, "custom-agent-add-dialog"), "the dialog stays open while the write is out");
    assert!(rt.state.settings_ui.custom_agent.saving);
    agent_writes(rt).pop().expect("the custom agent write")
}

#[test]
fn adding_a_custom_agent_confirms_once_then_writes_the_normalized_config() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    assert!(present(&rt, "custom-agent-add-dialog"));
    paste(&mut rt, r#"{"name":"Internal Helper","command":"node","args":["agent.js"],"env":{"TOKEN":"$TOKEN"}}"#);
    tap(&mut rt, "save");
    assert!(present(&rt, "config-details"));
    let (write, payload) = finish_add(&mut rt);
    let data = payload["value"]["data"].as_array().expect("agents");
    let added = data.iter().find(|a| a["name"] == "Internal Helper").expect("added");
    assert!(added["id"].as_str().is_some_and(|id| id.starts_with("custom-") && id.len() == 15));
    assert_eq!(added["configId"], added["id"]);
    assert_eq!(added["command"], "node");
    assert_eq!(added["args"], json!(["agent.js"]));
    assert_eq!(added["env"], json!({"TOKEN":"$TOKEN"}));
    assert_eq!(added["allowTerminal"], false);
    assert!(added.get("icon").is_none());
    reply(&mut rt, write, Ok(json!({"revision":4})));
    assert!(!present(&rt, "custom-agent-add-dialog"), "a successful save closes the dialog");
    assert!(toasted(&rt, "Agent \"Internal Helper\" saved"));
}

#[test]
fn terminal_access_confirms_twice_and_zed_wrapper_fields_are_dropped() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    paste(
        &mut rt,
        r#"{"agent_servers":{"Zed Mine":{"command":"/bin/mine","allowTerminal":true,"type":"custom","default_mode":"yolo","icon":"<svg viewBox=\"0 0 1 1\" width=\"9\"><path fill=\"currentColor\" d=\"M0 0h1v1z\"/></svg>"}}}"#,
    );
    tap(&mut rt, "save");
    assert!(present(&rt, "config-details"));
    tap(&mut rt, "save");
    assert!(present(&rt, "second-warning"), "the terminal confirmation is the second step");
    let (_, payload) = finish_add(&mut rt);
    let added = payload["value"]["data"].as_array().unwrap().iter().find(|a| a["name"] == "Zed Mine").unwrap().clone();
    assert_eq!(added["allowTerminal"], true);
    assert!(added.get("type").is_none());
    assert!(added.get("default_mode").is_none());
    assert_eq!(added["icon"], "<svg viewBox=\"0 0 1 1\"><path fill=\"currentColor\" d=\"M0 0h1v1z\"/></svg>");
}

#[test]
fn a_pasted_configid_updates_the_existing_agent_instead_of_duplicating_it() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    paste(&mut rt, r#"{"configId":"mine","name":"Mine Renamed","command":"/bin/mine2"}"#);
    tap(&mut rt, "save");
    let (_, payload) = finish_add(&mut rt);
    let data = payload["value"]["data"].as_array().expect("agents");
    assert_eq!(data.len(), 2, "the existing row is replaced, not duplicated");
    let mine = data.iter().find(|a| a["configId"] == "mine").expect("mine");
    assert_eq!(mine["id"], "mine");
    assert_eq!(mine["name"], "Mine Renamed");
    assert_eq!(mine["command"], "/bin/mine2");
}

#[test]
fn invalid_paste_shows_the_validation_error_and_writes_nothing() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    paste(&mut rt, r#"{"name":"Mine","command":"mine","unknown":true}"#);
    tap(&mut rt, "save");
    assert!(present(&rt, "error"));
    assert!(agent_writes(&rt).is_empty());
}

#[test]
fn the_icon_picker_selects_a_bundled_icon_and_can_clear_it() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    tap(&mut rt, "icon-trigger");
    assert!(present(&rt, "custom-agent-icon-picker-dialog"));
    assert!(present(&rt, "upload-svg"));
    assert!(present(&rt, "icon-none"));
    if present(&rt, "icon-choice-factory-droid") {
        tap(&mut rt, "icon-choice-factory-droid");
        assert!(rt.state.settings_ui.custom_agent.icon_touched);
        assert!(!rt.state.settings_ui.custom_agent.icon.is_empty());
    } else {
        panic!("the bundled catalog lists factory-droid");
    }
    tap(&mut rt, "icon-trigger");
    tap(&mut rt, "icon-none");
    assert_eq!(rt.state.settings_ui.custom_agent.icon.as_str(), "");
    assert!(rt.state.settings_ui.custom_agent.icon_touched);
}

#[test]
fn uploaded_svgs_are_size_checked_and_sanitized() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    tap(&mut rt, "icon-trigger");
    edit(&mut rt, |s| {
        s.custom_agent_icon_file(Ok("<svg viewBox=\"0 0 2 2\"><script>alert(1)</script></svg>".into()));
    });
    assert_eq!(rt.state.settings_ui.custom_agent.icon_error.as_deref(), Some("Invalid SVG: must be a single `<svg>` with a `viewBox`."));
    edit(&mut rt, |s| {
        s.custom_agent_icon_file(Ok(format!("<svg viewBox=\"0 0 1 1\">{}</svg>", "x".repeat(70_000))));
    });
    assert_eq!(rt.state.settings_ui.custom_agent.icon_error.as_deref(), Some("Icon file too large (max 64KB)."));
    edit(&mut rt, |s| {
        s.custom_agent_icon_file(Ok("<svg viewBox=\"0 0 1 1\" width=\"4\"><path fill=\"currentColor\" d=\"M0 0h1v1z\"/></svg>".into()));
    });
    assert_eq!(rt.state.settings_ui.custom_agent.icon, "<svg viewBox=\"0 0 1 1\"><path fill=\"currentColor\" d=\"M0 0h1v1z\"/></svg>");
    assert!(!present(&rt, "custom-agent-icon-picker-dialog"), "a valid upload selects and closes");
}

#[test]
fn the_custom_agent_dialog_labels_its_json_field_and_keeps_its_footnote_inside() {
    let mut rt = opened();
    tap(&mut rt, "add-custom-agent");
    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.text.as_deref() == Some("Agent config JSON")),
        "React's visible field label"
    );
    let dialog = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("custom-agent-add-dialog"))
        .expect("the dialog");
    let right = dialog.rect[0] + dialog.rect[2];
    let note = elements
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|text| text.starts_with("Saved agents appear")))
        .expect("the footer hint");
    assert!(
        note.rect[0] + note.rect[2] <= right + 0.5,
        "the hint wraps inside the dialog (hint {:?}, dialog right {right})",
        note.rect
    );
    assert!(note.rect[3] > 20.0, "it wraps onto more than one line: {:?}", note.rect);
    // React's `<ClipboardPaste className="mr-1 inline-block" />` sits on the hint's first line,
    // not centred against the wrapped block.
    let icon = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("note-icon"))
        .expect("the paste glyph");
    assert!(
        icon.rect[1] + icon.rect[3] <= note.rect[1] + 16.0,
        "the paste glyph sits at the start of the first line (glyph {:?}, hint {:?})",
        icon.rect,
        note.rect
    );
}

/// Update switches the host to the newer catalog. A read of the old catalog that was still on its way must not land after
/// that and bring the old versions back.
#[test]
fn a_catalog_read_from_before_the_opt_in_does_not_replace_the_newer_catalog() {
    let versioned = |version: &str| {
        let mut catalog = catalog();
        catalog["agents"][0]["version"] = json!(version);
        catalog
    };
    let shown = |rt: &Runtime<State>| rt.state.session.composer.selector.acp_catalog.as_ref().expect("a catalog")["agents"][0]["version"].clone();
    let mut rt = opened();
    check(&mut rt, "1.1.0");
    edit(&mut rt, |s| {
        s.session.host = Some(crate::host::Host::quiet());
        s.refresh_acp_catalog();
    });
    let (old, _) = calls(&rt, WsRequestType::ListAcpCatalog).pop().expect("a read of the old catalog");
    tap(&mut rt, "update");
    let (opt_in, _) = calls(&rt, WsRequestType::SetCatalogOptIn).pop().expect("the opt-in");
    reply(&mut rt, opt_in, Ok(Value::Null));
    let (new, _) = calls(&rt, WsRequestType::ListAcpCatalog).pop().expect("a read of the new catalog");
    assert_ne!(new, old, "the opt-in reads the catalog again");
    reply(&mut rt, new, Ok(versioned("1.1.0")));
    assert_eq!(shown(&rt), "1.1.0");
    reply(&mut rt, old, Ok(versioned("0.9.0")));
    assert_eq!(shown(&rt), "1.1.0", "the late answer is dropped");
}

/// The catalog lists agents nobody set up here. A new chat starts only one the user configured, whatever was picked last.
#[test]
fn the_launcher_never_falls_back_to_an_agent_that_is_only_in_the_catalog() {
    let mut s = crate::tests::loaded();
    let launcher = Host::Launcher("p-a".into());
    s.acp_catalog_fetched(Ok(catalog()));
    s.last_agent_loaded(Some(json!({ "agentId": DROID, "mode": "acp" })));
    s.agents_loaded(Some(json!([])));
    assert_eq!(s.shown_agent_id(&launcher), None, "nothing is configured: no agent, though the catalog lists two");
    s.agents_loaded(Some(json!([saved()[1]])));
    assert_eq!(s.shown_agent_id(&launcher).as_deref(), Some("mine"), "the saved pick is not configured any more: the configured one");
    s.agents_loaded(Some(saved()));
    assert_eq!(s.shown_agent_id(&launcher).as_deref(), Some(DROID), "configured, the saved pick wins");
}

#[test]
fn acp_v2_is_offered_for_the_agents_that_know_it_and_saved_per_agent() {
    let mut rt = opened();
    for key in ["acp-v2-droid", "acp-v2-gemini", "acp-v2-mine"] {
        assert!(!present(&rt, key), "{key} has no switch");
    }
    let agent = |id: &str| json!({ "id": id, "name": id, "version": "1.0.0", "status": "ready", "distribution": { "npx": { "package": id } } });
    let known = json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [agent("claude-acp"), agent("codex-acp")] });
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(known)));
    let listed = |rt: &Runtime<State>| rt.state.settings.get("acpV2Agents").clone();
    assert_eq!(listed(&rt), Value::Null);
    tap(&mut rt, "acp-v2-codex-acp-switch");
    assert_eq!(listed(&rt), json!(["acp-registry:codex-acp"]));
    tap(&mut rt, "acp-v2-claude-acp-switch");
    assert_eq!(listed(&rt), json!(["acp-registry:codex-acp", "acp-registry:claude-acp"]));
    tap(&mut rt, "acp-v2-codex-acp-switch");
    assert_eq!(listed(&rt), json!(["acp-registry:claude-acp"]));
    edit(&mut rt, |s| s.acp_step(model::acp::Event::PrewarmAgent("acp-registry:claude-acp".into(), "/a".into())));
    assert_eq!(rt.state.session.chat.acp.book.acp_v2_agents, listed(&rt), "the chats know it");
}

#[test]
fn the_acp_v2_switch_saves_the_setting() {
    let mut rt = opened();
    let known = json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "codex-acp", "name": "Codex", "version": "1.0.0", "status": "ready", "distribution": { "npx": { "package": "codex-acp" } } },
    ] });
    edit(&mut rt, |s| s.acp_catalog_fetched(Ok(known)));
    let saved = |rt: &Runtime<State>| -> Vec<Value> {
        let writes = calls(rt, WsRequestType::StoreWrite).into_iter().filter(|(_, p)| p["key"] == "shared/lww/settings/app");
        writes.map(|(_, p)| p["value"]["data"]["acpV2Agents"].clone()).collect()
    };
    assert!(saved(&rt).is_empty());
    tap(&mut rt, "acp-v2-codex-acp-switch");
    assert_eq!(saved(&rt), [json!(["acp-registry:codex-acp"])]);
}

const PI_COMMAND: &str = "npm install -g --ignore-scripts @earendil-works/pi-coding-agent";

fn pi_catalog(status: &str) -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "pi-acp", "name": "pi ACP", "version": "0.0.36", "status": status, "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }
    ]})
}

#[test]
fn pi_without_its_cli_shows_how_to_install_it_and_checks_again() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.session.host = Some(crate::host::Host::quiet());
        s.refresh_acp_catalog();
    });
    let (call, _) = calls(&rt, WsRequestType::ListAcpCatalog).pop().expect("a catalog read");
    reply(&mut rt, call, Ok(pi_catalog("manual-install")));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(rt.elements().into_iter().any(|e| e.text.is_some_and(|t| t.contains(PI_COMMAND) && t.contains("https://pi.dev"))));
    tap(&mut rt, "guide-copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(PI_COMMAND));
    assert!(toasted(&rt, "Command copied"));
    tap(&mut rt, "guide-link");
    assert!(rt.take_url_requests().iter().any(|url| url.starts_with("https://pi.dev")));
    tap(&mut rt, "guide-check-again");
    let (call, payload) = calls(&rt, WsRequestType::ListAcpCatalog).pop().unwrap();
    assert_eq!(payload, json!({ "refresh": true }));
    reply(&mut rt, call, Ok(pi_catalog("ready")));
    assert!(present(&rt, "agent-row-pi-acp"));
    assert!(!present(&rt, "guide-check-again"));
}
