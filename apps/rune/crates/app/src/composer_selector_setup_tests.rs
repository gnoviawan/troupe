//! The picker's Install at work (`useAgentSwitch.install`): an agent that needs an install
//! and has no config yet installs on the host, shows "Installing…", then saves its launch
//! config; a failure toasts and saves nothing.

use client::ws::{Command, Output};
use model::selector::SaveState;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::SelectorAct;

use crate::composer::Host;
use crate::tests::loaded;

const AGY: &str = "acp-registry:agy-test";

fn calls_of(s: &crate::State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn agents_writes(s: &crate::State) -> Vec<(u64, Value)> {
    calls_of(s, WsRequestType::StoreWrite)
        .into_iter()
        .filter(|(_, p)| p["key"] == "shared/lww/acp/agents")
        .collect()
}

/// Agent 1 is saved; the host's catalog lists an agent that needs an install.
fn with_install_required() -> (crate::State, Host) {
    let mut s = loaded();
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents);
    let read = calls_of(&s, WsRequestType::StoreRead)
        .into_iter()
        .rev()
        .find(|(_, p)| p["key"] == "shared/lww/acp/agents")
        .map(|(c, _)| c)
        .expect("the agent configs were read");
    let saved = json!([{ "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} }]);
    s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 3, "value": { "_version": 1, "data": saved } }))) });
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "agy-test", "name": "Agy Test", "status": "install-required" }
    ]}));
    (s, Host::Launcher("p-a".into()))
}

fn install_calls(s: &crate::State) -> Vec<(u64, Value)> {
    calls_of(s, WsRequestType::InstallAcpAgent)
}

#[test]
fn install_sends_the_host_install_and_shows_installing() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);

    let installs = install_calls(&s);
    assert_eq!(installs.len(), 1, "one install goes to the host");
    assert_eq!(installs[0].1, json!({ "agentId": "agy-test" }));
    assert_eq!(s.session.composer.selector.installing.as_ref().map(|i| i.config_id.as_str()), Some(AGY));

    // The agent's tab reads "Installing…" while it runs.
    let spec = s.selector_spec(&host, ui::composer::view::Place::Start).expect("the selector draws");
    assert_eq!(spec.badges.get(AGY).map(String::as_str), Some("Installing…"));

    // A second press while it runs sends nothing more.
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    assert_eq!(install_calls(&s).len(), 1);
}

#[test]
fn an_answered_install_saves_the_launch_config_and_toasts() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let call = install_calls(&s)[0].0;
    let writes_before = agents_writes(&s).len();

    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }))),
    });

    assert!(s.session.composer.selector.installing.is_none(), "the install settled");
    let writes = agents_writes(&s);
    assert_eq!(writes.len(), writes_before + 1, "the launch config is saved");
    let write_call = writes.last().unwrap().0;
    let saved = writes.last().unwrap().1["value"]["data"].as_array().cloned().unwrap();
    let agy = saved.iter().find(|c| c["id"] == AGY).expect("the installed agent is saved");
    assert_eq!(agy["command"], "/data/acp-registry-binaries/agy-test/agy");
    assert_eq!(agy["args"], json!(["--acp"]));
    assert_eq!(agy["name"], "Agy Test");
    assert!(
        !s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"),
        "toast waits until the launch config write settles"
    );

    s.apply(Output::Reply {
        call: write_call,
        result: Ok(Some(json!({ "revision": 2 }))),
    });
    assert!(s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"));
}

#[test]
fn a_failed_config_save_after_install_does_not_toast_installed() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let call = install_calls(&s)[0].0;

    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }))),
    });
    let write_call = agents_writes(&s).last().unwrap().0;
    let error = WsError { code: "write_failed".into(), message: "disk full".into(), details: None };
    s.apply(Output::Reply { call: write_call, result: Err(error) });

    assert!(
        !s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"),
        "no installed toast when saving the launch config fails"
    );
}

#[test]
fn a_queued_install_save_waits_for_its_own_write_before_toasting() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);

    // Put an earlier AcpAgents write on the wire so the install config waits in sync.queued.
    s.write_shared(crate::sync::Shared::AcpAgents, json!([]));
    let earlier_write = agents_writes(&s).last().unwrap().0;

    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let install_call = install_calls(&s)[0].0;
    s.apply(Output::Reply {
        call: install_call,
        result: Ok(Some(json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }))),
    });

    // The earlier write settles and flushes the queued install config; toast must not fire yet.
    s.apply(Output::Reply {
        call: earlier_write,
        result: Ok(Some(json!({ "revision": 2 }))),
    });
    assert!(
        !s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"),
        "toast must wait for the queued install config write"
    );
    assert!(
        s.session.composer.selector.setup_save.is_some(),
        "pending setup_save remains active while queued write is in flight"
    );

    let queued_write = agents_writes(&s).last().unwrap().0;
    assert_ne!(queued_write, earlier_write, "queued install config write was flushed");
    s.apply(Output::Reply {
        call: queued_write,
        result: Ok(Some(json!({ "revision": 3 }))),
    });
    assert!(
        s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"),
        "toast fires once the queued install config write settles"
    );
}

#[test]
fn a_queued_install_save_toasts_when_earlier_write_fails_and_queued_write_lands() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);

    // Put an earlier AcpAgents write on the wire so the install config waits in sync.queued.
    s.write_shared(crate::sync::Shared::AcpAgents, json!([]));
    let earlier_write = agents_writes(&s).last().unwrap().0;

    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let install_call = install_calls(&s)[0].0;
    s.apply(Output::Reply {
        call: install_call,
        result: Ok(Some(
            json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }),
        )),
    });

    // The earlier write fails and flushes the queued install config; failure must not abort the pending save.
    let error = WsError {
        code: "write_failed".into(),
        message: "stale revision".into(),
        details: None,
    };
    s.apply(Output::Reply {
        call: earlier_write,
        result: Err(error),
    });
    assert!(
        !s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "Agy Test installed"),
        "toast waits for the queued install config write"
    );
    assert!(
        s.session.composer.selector.setup_save.is_some(),
        "pending setup_save remains active while queued write is in flight"
    );
    assert!(
        !matches!(
            s.session.composer.drafts[&host].selector.setup_save,
            SaveState::Failed { .. }
        ),
        "earlier write failure must not mark the queued selector save failed"
    );

    let queued_write = agents_writes(&s).last().unwrap().0;
    assert_ne!(
        queued_write, earlier_write,
        "queued install config write was flushed"
    );
    s.apply(Output::Reply {
        call: queued_write,
        result: Ok(Some(json!({ "revision": 3 }))),
    });
    assert!(
        s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "Agy Test installed"),
        "toast fires once the queued install config write lands"
    );
    assert!(
        s.session.composer.selector.setup_save.is_none(),
        "setup_save clears after queued write lands"
    );
}

#[test]
fn a_failed_install_toasts_and_saves_nothing() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let call = install_calls(&s)[0].0;
    let writes_before = agents_writes(&s).len();

    let error = WsError { code: "install_failed".into(), message: "checksum mismatch".into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });

    assert!(s.session.composer.selector.installing.is_none(), "Install comes back after a failure");
    assert_eq!(agents_writes(&s).len(), writes_before, "nothing is saved");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to install Agy Test: checksum mismatch"));
}

#[test]
fn set_up_on_an_agent_without_a_config_installs_it_first() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(AGY.into()), &mut tx);
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    let installs = install_calls(&s);
    assert_eq!(installs.len(), 1, "Set up starts the host install");
    assert_eq!(installs[0].1["agentId"], "agy-test");
}

/// The sign-in methods a live agent advertises as the picker classifies them
/// (`partitionAuthMethods`, `auth-methods.ts`).
fn method_kinds(methods: Value) -> Vec<(String, String)> {
    let mut s = loaded();
    s.session.chat.acp.agents.insert("agent-live".into(), json!({ "id": "agent-live", "authMethods": methods }));
    s.auth_methods("agent-live").into_iter().map(|m| (m.id, m.kind)).collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

#[test]
fn agent_untyped_and_terminal_methods_run_from_a_button() {
    let got = method_kinds(json!([
        { "id": "browser", "name": "Browser", "type": "agent" },
        { "id": "old", "name": "Old wire" },
        { "id": "login", "name": "Terminal", "type": "terminal", "args": ["--login"] }
    ]));
    assert_eq!(got, pairs(&[("browser", "agent"), ("old", "agent"), ("login", "terminal")]));
}

#[test]
fn only_an_agent_method_that_takes_a_key_shows_the_key_form() {
    let got = method_kinds(json!([
        { "id": "key", "name": "Key", "type": "agent", "takesApiKey": true },
        { "id": "untyped-key", "name": "Key", "takesApiKey": true },
        { "id": "login", "name": "Terminal", "type": "terminal", "takesApiKey": true },
        { "id": "flagless", "name": "Plain", "type": "agent", "takesApiKey": false }
    ]));
    assert_eq!(got, pairs(&[("key", "api-key"), ("untyped-key", "api-key"), ("login", "terminal"), ("flagless", "agent")]));
}

#[test]
fn the_gateway_method_needs_its_url_whatever_its_type() {
    assert_eq!(method_kinds(json!([{ "id": "gateway", "name": "Gateway", "type": "agent" }])), pairs(&[("gateway", "gateway")]));
    assert_eq!(method_kinds(json!([{ "id": "gateway", "name": "Gateway", "type": "env_var" }])), pairs(&[("gateway", "gateway")]));
}

#[test]
fn env_var_and_unknown_types_are_guidance_and_blank_ids_are_dropped() {
    let got = method_kinds(json!([
        { "id": "env", "name": "Env", "type": "env_var", "description": "Set OPENAI_API_KEY" },
        { "id": "future", "name": "Future", "type": "passkey" },
        { "id": "  ", "name": "Blank", "type": "agent" }
    ]));
    assert_eq!(got, pairs(&[("env", "guidance"), ("future", "guidance")]));
}

#[test]
fn archive_install_preserves_catalog_target_env_when_host_outcome_omits_env() {
    let (mut s, host) = with_install_required();
    s.session.composer.selector.acp_catalog = Some(json!({
        "host": { "os": "linux", "arch": "x86_64" },
        "agents": [
            {
                "id": "vtcode",
                "name": "VT Code",
                "status": "install-required",
                "distribution": {
                    "binary": {
                        "linux-x86_64": {
                            "cmd": "vtcode",
                            "args": ["acp"],
                            "archive": "https://example.com/vtcode-linux-x86_64.tar.gz",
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
                "status": "install-required",
                "distribution": {
                    "npx": {
                        "package": "@zed-industries/claude-agent-acp",
                        "env": { "SHOULD_NOT_APPLY": "1" }
                    },
                    "binary": {
                        "linux-x86_64": {
                            "cmd": "claude-acp",
                            "archive": "https://example.com/claude.tar.gz",
                            "env": { "SHOULD_NOT_APPLY_ARCHIVE": "1" }
                        }
                    }
                }
            }
        ]
    }));

    let mut tx = rune::Tx::default();
    let vt_id = "acp-registry:vtcode";
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::Install(vt_id.into()), &mut tx);
    let call = install_calls(&s)[0].0;
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({ "command": "/bin/vtcode", "args": ["acp"] }))),
    });

    let writes = agents_writes(&s);
    let saved = writes.last().unwrap().1["value"]["data"]
        .as_array()
        .cloned()
        .unwrap();
    let vt = saved
        .iter()
        .find(|c| c["id"] == vt_id)
        .expect("vtcode saved");
    assert_eq!(
        vt["env"],
        json!({
            "VT_ACP_ENABLED": "1",
            "VT_ACP_ZED_ENABLED": "1"
        })
    );

    // Clear the previous in-flight setup save so a second install can run cleanly.
    let write_call = writes.last().unwrap().0;
    s.apply(Output::Reply { call: write_call, result: Ok(Some(json!({ "revision": 4 }))) });

    let claude_id = "acp-registry:claude-acp";
    s.selector_act(&host, SelectorAct::Install(claude_id.into()), &mut tx);
    let claude_call = install_calls(&s).last().unwrap().0;
    s.apply(Output::Reply {
        call: claude_call,
        result: Ok(Some(json!({ "command": "/bin/claude-acp", "args": [] }))),
    });
    let writes2 = agents_writes(&s);
    let saved2 = writes2.last().unwrap().1["value"]["data"]
        .as_array()
        .cloned()
        .unwrap();
    let claude = saved2
        .iter()
        .find(|c| c["id"] == claude_id)
        .expect("claude-acp saved");
    assert_eq!(claude["env"], json!({}));
}

#[test]
fn installed_config_filters_non_string_host_outcome_env_values() {
    let mut env = serde_json::Map::new();
    env.insert("VT_ACP_ENABLED".to_owned(), json!("1"));
    env.insert("VT_ACP_ZED_ENABLED".to_owned(), json!("1"));
    let install = super::SelectorInstall {
        host: Host::Launcher("p-a".into()),
        config_id: "acp-registry:vtcode".to_owned(),
        agent_id: "vtcode".to_owned(),
        name: "VT Code".to_owned(),
        env,
    };
    let outcome = json!({
        "command": "/bin/vtcode",
        "args": ["acp"],
        "env": {
            "VT_ACP_ENABLED": "2",
            "EXTRA": "ok",
            "NUM": 42,
            "FLAG": true,
            "NULL": null,
            "OBJ": {},
            "VT_ACP_ZED_ENABLED": 123
        }
    });

    let config = super::installed_config(&install, Some(&outcome)).expect("installed config");
    assert_eq!(
        config["env"],
        json!({
            "VT_ACP_ENABLED": "2",
            "VT_ACP_ZED_ENABLED": "1",
            "EXTRA": "ok"
        })
    );
}

#[test]
fn installed_config_filters_non_string_install_env_before_overrides() {
    let mut env = serde_json::Map::new();
    env.insert("GOOD".to_owned(), json!("1"));
    env.insert("BAD".to_owned(), json!(42));
    let install = super::SelectorInstall {
        host: Host::Launcher("p-a".into()),
        config_id: "acp-registry:vtcode".to_owned(),
        agent_id: "vtcode".to_owned(),
        name: "VT Code".to_owned(),
        env,
    };
    let outcome = json!({
        "command": "/bin/vtcode",
        "args": ["acp"],
        "env": {
            "GOOD": "override",
            "ALSO_BAD": true
        }
    });

    let config = super::installed_config(&install, Some(&outcome)).expect("installed config");
    assert_eq!(config["env"], json!({ "GOOD": "override" }));
}

const OTHER: &str = "agent-2";

/// A live chat on agent 1, its panel open on agent 2, whose models ask for a sign-in.
fn chat_viewing_a_signed_out_agent() -> (crate::State, Host) {
    let mut s = crate::tests::showing_alpha();
    let saved = json!([
        { "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} },
        { "id": OTHER, "name": "Other", "command": "other", "args": [], "env": {} }
    ]);
    s.agents_loaded(Some(saved));
    s.install_new_chat("chat-1", "agent-a");
    s.session.composer.namespaces.insert("chat-1".into(), "config:agent-1".into());
    s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").rest.insert("cwd".into(), json!("/work"));
    let host = Host::Chat("chat-1".into());
    let cwd = s.selector_ctx(&host).cwd;
    let key = model::acp::State::prepare_key(OTHER, &cwd);
    s.session.chat.acp.prepare_chat_errors.insert(key, json!({ "category": "auth", "label": "Authentication required", "detail": "" }));
    let live = match s.project_of(&host) {
        Some(project) => format!("{OTHER}\0{cwd}\0project\0{project}"),
        None => format!("{OTHER}\0{cwd}"),
    };
    s.session.chat.acp.config_to_live_agent.insert(live, json!("live-2"));
    s.session.chat.acp.agents.insert("live-2".into(), json!({ "authMethods": [{ "id": "browser", "name": "Browser" }] }));
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::SelectTab(OTHER.into()), &mut tx);
    (s, host)
}

#[test]
fn a_chat_offers_another_agents_sign_in_and_shows_its_models_after_it() {
    let (mut s, host) = chat_viewing_a_signed_out_agent();
    let place = ui::composer::view::Place::Chat;
    let sign = s.selector_spec(&host, place).and_then(|spec| spec.other_sign_in).expect("the panel offers the sign-in");
    assert_eq!((sign.config_id.as_str(), sign.agent_name.as_str(), sign.methods.len()), (OTHER, "Other", 1));

    // Sign in opens the agent's own sign-in screen, the launcher's.
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::OpenSetup(OTHER.into()), &mut tx);
    let phase = |s: &crate::State| s.selector_spec(&host, place).and_then(|spec| spec.setup.map(|v| v.phase));
    assert!(matches!(phase(&s), Some(model::selector::SetupPhase::SignIn { .. })));
    s.selector_tick(0.0);
    assert!(phase(&s).is_some(), "it waits for the sign-in");

    // Signed in, the agent lists its models: the panel leaves the setup for them.
    let cwd = s.selector_ctx(&host).cwd;
    s.session.chat.acp.prepare_chat_errors.remove(&model::acp::State::prepare_key(OTHER, &cwd));
    let models = json!({ "currentModelId": "m", "availableModels": [{ "modelId": "m", "name": "M" }] });
    s.session.chat.acp.agent_options_cache.insert(OTHER.into(), json!({ "configOptions": [], "models": models }));
    s.selector_tick(0.0);
    assert_eq!(phase(&s), None);
    let spec = s.selector_spec(&host, place).expect("the selector");
    assert_eq!(spec.projection.view_id.as_deref(), Some(OTHER));
    assert!(matches!(spec.projection.view, model::selector::PanelView::Other { .. }));
}

#[test]
fn a_saved_model_list_does_not_hide_the_sign_in_an_agent_asks_for() {
    let (mut s, host) = chat_viewing_a_signed_out_agent();
    let models = json!({ "currentModelId": "m", "availableModels": [{ "modelId": "m", "name": "M" }] });
    s.session.chat.acp.agent_options_cache.insert(OTHER.into(), json!({ "configOptions": [], "models": models }));
    s.selector_act(&host, SelectorAct::OpenSetup(OTHER.into()), &mut rune::Tx::default());
    s.selector_tick(0.0);
    let setup = s.selector_spec(&host, ui::composer::view::Place::Chat).and_then(|spec| spec.setup).expect("the sign-in stays");
    assert!(matches!(setup.phase, model::selector::SetupPhase::SignIn { .. }));
    assert!(setup.sign_in.is_some());
}
