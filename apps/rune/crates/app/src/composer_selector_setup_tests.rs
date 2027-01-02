//! The picker's Install at work (`useAgentSwitch.install`): an agent that needs an install
//! and has no config yet installs on the host, shows "Installing…", then saves its launch
//! config; a failure toasts and saves nothing.

use client::ws::{Command, Output};
use model::selector::{PanelView, SaveState, SetupPhase};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::{NavKey, SelectorAct};

use crate::composer::Host;
use crate::tests::loaded;

pub(crate) const AGY: &str = "acp-registry:agy-test";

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

pub(crate) fn agents_writes(s: &crate::State) -> Vec<(u64, Value)> {
    calls_of(s, WsRequestType::StoreWrite)
        .into_iter()
        .filter(|(_, p)| p["key"] == "shared/lww/acp/agents")
        .collect()
}

/// Agent 1 is saved; the host's catalog lists an agent that needs an install.
pub(crate) fn with_install_required() -> (crate::State, Host) {
    let mut s = loaded();
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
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

pub(crate) fn install_calls(s: &crate::State) -> Vec<(u64, Value)> {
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

/// The earlier write's reply is lost, and the host already holds the list with the installed agent
/// (another device saved the same one): no write goes out, and the install still ends.
#[test]
fn a_queued_install_save_the_host_already_holds_ends_the_install() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.write_shared(crate::sync::Shared::AcpAgents, json!([]));
    let earlier_write = agents_writes(&s).last().unwrap().0;
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let install_call = install_calls(&s)[0].0;
    s.apply(Output::Reply {
        call: install_call,
        result: Ok(Some(json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }))),
    });
    let queued = s.session.sync.queued[&crate::sync::Shared::AcpAgents].clone();
    let closed = WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: earlier_write, result: Err(closed) });

    let read = *s.session.sync.pending.iter()
        .find(|(_, p)| matches!(p, crate::sync::Pending::ReadShared(crate::sync::Shared::AcpAgents)))
        .expect("the list is read back").0;
    let writes = agents_writes(&s).len();
    s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 7, "value": model::persistence::stored(queued) }))) });
    assert_eq!(agents_writes(&s).len(), writes, "the host has it");
    assert_eq!(s.session.sync.revisions[&crate::sync::Shared::AcpAgents], 7);
    assert!(s.session.composer.selector.setup_save.is_none(), "the install ended");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"));
}

/// The read after the lost write is refused: the install ends with an error instead of waiting.
#[test]
fn a_queued_install_save_fails_when_the_saved_list_cannot_be_read() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.write_shared(crate::sync::Shared::AcpAgents, json!([]));
    let earlier_write = agents_writes(&s).last().unwrap().0;
    s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
    let install_call = install_calls(&s)[0].0;
    s.apply(Output::Reply {
        call: install_call,
        result: Ok(Some(json!({ "command": "/data/acp-registry-binaries/agy-test/agy", "args": ["--acp"] }))),
    });
    let closed = WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: earlier_write, result: Err(closed) });
    let read = *s.session.sync.pending.iter()
        .find(|(_, p)| matches!(p, crate::sync::Pending::ReadShared(crate::sync::Shared::AcpAgents)))
        .expect("the list is read back").0;
    let refused = WsError { code: "STORE".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: read, result: Err(refused) });
    assert!(s.session.composer.selector.setup_save.is_none(), "the install ended");
    assert!(s.toasts.visible().iter().any(|t| t.title.starts_with("Failed to install Agy Test")));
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
    s.selector_setup_tick();
    assert!(phase(&s).is_some(), "it waits for the sign-in");

    // Signed in, the agent lists its models: the panel leaves the setup for them.
    let cwd = s.selector_ctx(&host).cwd;
    s.session.chat.acp.prepare_chat_errors.remove(&model::acp::State::prepare_key(OTHER, &cwd));
    let models = json!({ "currentModelId": "m", "availableModels": [{ "modelId": "m", "name": "M" }] });
    s.session.chat.acp.agent_options_cache.insert(OTHER.into(), json!({ "configOptions": [], "models": models }));
    s.selector_setup_tick();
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
    s.selector_setup_tick();
    let setup = s.selector_spec(&host, ui::composer::view::Place::Chat).and_then(|spec| spec.setup).expect("the sign-in stays");
    assert!(matches!(setup.phase, model::selector::SetupPhase::SignIn { .. }));
    assert!(setup.sign_in.is_some());
}

/// Types `query` in the open panel's search field.
fn search(s: &mut crate::State, host: &Host, query: &str) {
    let mut tx = rune::Tx::default();
    s.draft_mut(host).selector_search = rune::TextEdit::new(query);
    s.selector_act(host, SelectorAct::SearchChanged, &mut tx);
}

fn view_of(s: &crate::State, host: &Host) -> PanelView {
    let ctx = s.selector_ctx(host);
    s.selector_projection(host, &ctx).view
}

/// Issue 3335: the launcher's `Install` row cleared the search and did nothing.
#[test]
fn an_install_row_in_the_launchers_search_installs_the_agent_and_shows_it() {
    for enter in [false, true] {
        let (mut s, host) = with_install_required();
        let mut tx = rune::Tx::default();
        s.selector_act(&host, SelectorAct::Open(true), &mut tx);
        s.selector_act(&host, SelectorAct::ShowMore, &mut tx);
        search(&mut s, &host, "agy");
        if enter {
            s.selector_act(&host, SelectorAct::SearchKey(NavKey::Enter), &mut tx);
        } else {
            s.selector_act(&host, SelectorAct::SelectTab(AGY.into()), &mut tx);
        }
        let installs = install_calls(&s);
        assert_eq!(installs.len(), 1, "the row starts the host's install (enter: {enter})");
        assert_eq!(installs[0].1, json!({ "agentId": "agy-test" }));
        match view_of(&s, &host) {
            PanelView::Install { tab, installing, .. } => {
                assert_eq!(tab.config_id, AGY);
                assert!(installing, "the panel shows Installing…");
            }
            other => panic!("the panel shows the install: {other:?}"),
        }
    }
}

#[test]
fn an_agent_installed_from_the_launcher_becomes_its_agent() {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::SelectTab(AGY.into()), &mut tx);
    let call = install_calls(&s)[0].0;
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "command": "/bin/agy", "args": [] }))) });
    assert_ne!(s.shown_agent_id(&host).as_deref(), Some(AGY), "not before its config is saved");
    let write = agents_writes(&s).last().unwrap().0;
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4 }))) });
    assert_eq!(s.shown_agent_id(&host).as_deref(), Some(AGY), "the launcher starts chats on it");
    assert!(matches!(view_of(&s, &host), PanelView::Loading { .. }), "{:?}", view_of(&s, &host));
}

#[test]
fn a_failed_config_save_after_install_says_so_and_offers_install_again() {
    let (mut s, host) = with_install_required();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::SelectTab(AGY.into()), &mut tx);
    let call = install_calls(&s)[0].0;
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "command": "/bin/agy", "args": [] }))) });
    let write = agents_writes(&s).last().unwrap().0;
    let error = WsError { code: "write_failed".into(), message: "disk full".into(), details: None };
    s.apply(Output::Reply { call: write, result: Err(error) });
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to install Agy Test: disk full"));
    assert!(matches!(view_of(&s, &host), PanelView::Install { installing: false, can_install: true, .. }));
}

#[test]
fn an_agent_the_launcher_cannot_install_says_why() {
    let (mut s, host) = with_install_required();
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "agy-test", "name": "Agy Test", "status": "manual-install" }
    ]}));
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::SelectTab(AGY.into()), &mut tx);
    assert!(install_calls(&s).is_empty());
    assert!(matches!(view_of(&s, &host), PanelView::Install { can_install: false, .. }));
}

/// The host's catalog lists an agent on `PATH` that is not set up yet; its setup is open and
/// its config saved, so its start is on the way. Returns the spawn's call.
fn setting_up(s: &mut crate::State, host: &Host) -> u64 {
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "agy-test", "name": "Agy Test", "status": "ready", "installed": { "command": "agy", "args": ["--acp"] } }
    ]}));
    let mut tx = rune::Tx::default();
    s.selector_act(host, SelectorAct::Open(true), &mut tx);
    s.selector_act(host, SelectorAct::OpenSetup(AGY.into()), &mut tx);
    s.selector_act(host, SelectorAct::SetupStart, &mut tx);
    let write = agents_writes(s).last().unwrap().0;
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4 }))) });
    s.flush_chat();
    calls_of(s, WsRequestType::SpawnAgent)
        .into_iter()
        .rev()
        .find(|(_, p)| p["config"]["configId"] == AGY)
        .expect("the saved agent starts")
        .0
}

/// The started agent answers its warm session with two models.
fn answers_models(s: &mut crate::State, spawn: u64) {
    s.apply(Output::Reply { call: spawn, result: Ok(Some(json!({ "agentId": "agent-g", "capabilities": {} }))) });
    s.flush_chat();
    let create = calls_of(s, WsRequestType::CreateSession)
        .into_iter()
        .rev()
        .find(|(_, p)| p["agentId"] == "agent-g")
        .expect("its warm session")
        .0;
    let models = json!({ "currentModelId": "a", "availableModels": [
        { "modelId": "a", "name": "Model A" }, { "modelId": "b", "name": "Model B" }
    ]});
    s.apply(Output::Reply { call: create, result: Ok(Some(json!({ "sessionId": "warm-g", "models": models }))) });
    s.flush_chat();
}

fn names(catalog: &model::selector::ModelCatalog) -> Vec<&str> {
    catalog.options.iter().map(|m| m.name.as_str()).collect()
}

/// Issue 3335: the panel stayed on "Starting…" after the agent's models were known.
#[test]
fn a_finished_setup_shows_the_agents_models_in_the_open_launcher_panel() {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    let spawn = setting_up(&mut s, &host);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    assert!(rt.state.draft(&host).is_some_and(|d| d.selector.setup_config_id.is_some()), "still starting");

    answers_models(&mut rt.state, spawn);
    rt.update_if(|s, tx| crate::poll(s, 0.1, tx));
    rt.frame(0.2);

    let draft = rt.state.draft(&host).expect("draft");
    assert!(draft.agent_open, "the panel stays open");
    assert_eq!(draft.selector.setup_config_id, None, "the setup screen is left");
    assert_eq!(rt.state.shown_agent_id(&host).as_deref(), Some(AGY));
    match view_of(&rt.state, &host) {
        PanelView::Effective { catalog: Some(catalog), .. } => assert_eq!(names(&catalog), ["Model A", "Model B"]),
        other => panic!("its models are listed: {other:?}"),
    }
    assert!(rt.state.session.chat.acp.prepared_sessions.values().any(|id| id == "warm-g"), "the warm session is kept");
}

#[test]
fn a_finished_setup_shows_the_agents_models_in_a_chat_without_arming_the_switch() {
    let (mut rt, host) = crate::composer_selector_tests::live_chat_panel_with(&[]);
    let s = &mut rt.state;
    let chat = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
    chat.rest.insert("cwd".into(), json!("/w/alpha"));
    let spawn = setting_up(s, &host);
    assert!(!s.selector_setup_tick(), "nothing to leave while it starts");
    answers_models(s, spawn);
    assert!(s.selector_setup_tick(), "the open panel draws again");
    assert!(!s.selector_setup_tick(), "once");
    match view_of(s, &host) {
        PanelView::Other { catalog, .. } => assert_eq!(names(&catalog), ["Model A", "Model B"]),
        other => panic!("its models are listed: {other:?}"),
    }
    assert_eq!(s.selector_ctx(&host).armed, None, "only a model pick arms the switch");
}

#[test]
fn a_sign_in_opened_over_a_saved_model_list_stays_until_the_agent_starts() {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    let mut tx = rune::Tx::default();
    s.session.chat.acp.agent_options_cache.insert(
        "agent-1".into(),
        json!({ "models": { "currentModelId": "old", "availableModels": [{ "modelId": "old", "name": "Old" }] },
            "configOptions": [], "updatedAt": crate::ids::now_ms() }),
    );
    let key = model::acp::State::prepare_key("agent-1", "/w/alpha");
    s.session.chat.acp.prepare_chat_errors.insert(key.clone(), json!({ "category": "auth", "label": "Sign in", "detail": "" }));
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::StatusSignIn, &mut tx);
    assert!(!s.selector_setup_tick());
    let view = s.selector_setup_view(&host, s.draft(&host).unwrap()).expect("the sign-in screen stays");
    assert!(matches!(view.phase, SetupPhase::SignIn { .. }), "{:?}", view.phase);

    s.session.chat.acp.prepare_chat_errors.remove(&key);
    assert!(s.selector_setup_tick(), "with the error gone the models show again");
}

#[test]
fn a_quick_chats_setup_ends_with_the_save_as_it_has_no_folder_to_start_in() {
    let (mut s, _) = with_install_required();
    let host = Host::Launcher(crate::new_chat::QUICK.into());
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "agy-test", "name": "Agy Test", "status": "ready", "installed": { "command": "agy", "args": ["--acp"] } }
    ]}));
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(AGY.into()), &mut tx);
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    assert!(!s.selector_setup_tick(), "still saving");
    let write = agents_writes(&s).last().unwrap().0;
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4 }))) });
    assert!(s.selector_setup_tick());
    assert_eq!(s.shown_agent_id(&host).as_deref(), Some(AGY));
}

/// Another device changed the list first: the install ends once the host has its agent, and a
/// refusal then leaves that device's agents on screen.
#[test]
fn an_install_over_another_devices_list_ends_when_the_host_has_it() {
    for refused in [false, true] {
        let (mut s, host) = with_install_required();
        let mut tx = rune::Tx::default();
        let read = s.raw_agents();
        s.session.sync.agreed.insert(crate::sync::Shared::AcpAgents, json!(read));
        s.selector_act(&host, SelectorAct::Open(true), &mut tx);
        s.selector_act(&host, SelectorAct::Install(AGY.into()), &mut tx);
        let install_call = install_calls(&s)[0].0;
        s.apply(Output::Reply {
            call: install_call,
            result: Ok(Some(json!({ "command": "/data/agy", "args": ["--acp"] }))),
        });
        let mut theirs = read.clone();
        theirs.push(json!({ "id": "theirs", "name": "Theirs", "command": "theirs" }));
        let first = agents_writes(&s).last().unwrap().0;
        s.apply(Output::Reply {
            call: first,
            result: Ok(Some(json!({ "revision": 9, "merged": true, "value": model::persistence::stored(json!(theirs)) }))),
        });
        assert!(s.session.composer.selector.setup_save.is_some(), "the host doesn't have the agent yet");
        assert!(!s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"));
        let second = agents_writes(&s).last().unwrap().0;
        assert_ne!(second, first);
        let ids = |s: &crate::State| s.raw_agents().iter().map(|a| a["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let result = if refused {
            Err(WsError { code: "STORE".into(), message: "disk full".into(), details: None })
        } else {
            Ok(Some(json!({ "revision": 10, "merged": false })))
        };
        s.apply(Output::Reply { call: second, result });
        assert!(s.session.composer.selector.setup_save.is_none());
        assert_eq!(s.toasts.visible().iter().any(|t| t.title == "Agy Test installed"), !refused);
        assert!(ids(&s).contains(&"theirs".to_owned()));
        assert_eq!(ids(&s).contains(&AGY.to_owned()), !refused);
    }
}

const PI_COMMAND: &str = "npm install -g --ignore-scripts @earendil-works/pi-coding-agent";

fn pi_catalog(status: &str) -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "pi-acp", "name": "pi ACP", "version": "0.0.36", "status": status, "distribution": { "npx": { "package": "pi-acp@0.0.36" } } }
    ]})
}

const PI: &str = "acp-registry:pi-acp";

#[test]
fn pi_without_its_cli_shows_its_guide_in_the_selector_and_checks_again() {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    s.session.host = Some(crate::host::Host::quiet());
    s.session.composer.selector.acp_catalog = Some(pi_catalog("manual-install"));
    s.selector_act_plain(&host, SelectorAct::Open(true));
    s.selector_act_plain(&host, SelectorAct::SelectTab(PI.into()));
    assert!(install_calls(&s).is_empty());
    assert!(matches!(view_of(&s, &host), PanelView::Install { can_install: false, .. }));
    let mut rt = crate::tests::runtime_with(s, (1280.0, 900.0));
    rt.settle_all();
    rt.frame(0.05);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let key = |name: &str| format!("{}-guide-{name}", host.key());
    assert!(rt.elements().into_iter().any(|e| e.text.is_some_and(|t| t.contains(PI_COMMAND) && t.contains("https://pi.dev"))));
    crate::tests::tap(&mut rt, &key("copy"));
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(PI_COMMAND));
    crate::tests::tap(&mut rt, &key("link"));
    assert!(rt.take_url_requests().iter().any(|url| url.starts_with("https://pi.dev")));
    crate::tests::tap(&mut rt, &key("check-again"));
    let (call, payload) = calls_of(&rt.state, WsRequestType::ListAcpCatalog).pop().expect("a catalog read");
    assert_eq!(payload, json!({ "refresh": true }));
    let mut s = rt.state;
    s.apply(Output::Reply { call, result: Ok(Some(pi_catalog("ready"))) });
    assert_eq!(s.draft(&host).and_then(|d| d.selector.setup_config_id.as_deref()), Some(PI), "the found agent goes on to its setup");
}

#[test]
fn a_recheck_stays_fresh_on_retry_and_leaves_a_newer_search() {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    s.session.host = Some(crate::host::Host::quiet());
    s.session.composer.selector.acp_catalog = Some(pi_catalog("manual-install"));
    s.selector_act_plain(&host, SelectorAct::Open(true));
    s.selector_act_plain(&host, SelectorAct::SelectTab(PI.into()));
    s.recheck_acp_catalog();
    let (call, _) = calls_of(&s, WsRequestType::ListAcpCatalog).pop().expect("a catalog read");
    let closed = WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
    s.apply(Output::Reply { call, result: Err(closed) });
    let (again, payload) = calls_of(&s, WsRequestType::ListAcpCatalog).pop().expect("a retry");
    assert_ne!(again, call);
    assert_eq!(payload, json!({ "refresh": true }));
    s.draft_mut(&host).selector.set_query("sonnet".into());
    s.apply(Output::Reply { call: again, result: Ok(Some(pi_catalog("ready"))) });
    let panel = &s.draft(&host).unwrap().selector;
    assert_eq!(panel.query, "sonnet");
    assert_eq!(panel.setup_config_id, None);
}
