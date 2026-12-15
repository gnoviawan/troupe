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
