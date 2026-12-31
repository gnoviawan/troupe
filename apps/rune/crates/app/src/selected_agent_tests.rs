//! The selected agent (`selectedAgentConfigId`): a launcher on screen selects its agent as
//! React's `warm` does, and only the host's `acp/agents` reply counts as the list's first read.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::selector::SelectorAct;

use crate::State;
use crate::composer::Host;
use crate::new_chat::QUICK;
use crate::tests::{read_reply, showing_alpha};

fn selected(s: &State) -> Option<&str> {
    s.session.chat.acp.selected_agent_config_id.as_deref()
}

fn set_alpha_folder(s: &mut State, path: Option<&str>) {
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha").path = path.map(str::to_owned);
}

/// Alpha shown with no folder, two agents read and cfg-b the saved pick: nothing selected.
fn folderless_alpha() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    set_alpha_folder(&mut s, None);
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A", "command": "a" }, { "id": "cfg-b", "name": "B", "command": "b" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-b", "mode": "acp" })));
    assert_eq!(selected(&s), None, "a project with no folder selects no agent");
    s
}

#[test]
fn a_quick_chat_launcher_on_screen_selects_its_agent() {
    let mut s = folderless_alpha();
    s.open_new_quick_chat("test");
    s.session.composer.attach.shown.borrow_mut().push(Host::Launcher(QUICK.into()));
    s.launcher_warm();
    assert_eq!(selected(&s), Some("cfg-b"), "the quick launcher's agent is selected");
}

#[test]
fn a_project_launcher_selects_its_agent_once_the_project_has_a_folder() {
    let mut s = folderless_alpha();
    s.session.composer.attach.shown.borrow_mut().push(Host::Launcher("p-a".into()));
    s.launcher_warm();
    assert_eq!(selected(&s), None, "a launcher with no folder to warm in selects nothing");
    set_alpha_folder(&mut s, Some("/w/alpha"));
    s.launcher_warm();
    assert_eq!(selected(&s), Some("cfg-b"), "with a folder, the launcher's agent is selected");
}

/// #2770: the poll selects the launcher's shown agent only when it changes. An unchanged shown
/// agent is not selected again, so a selection another feature made stands (React's effect runs
/// on its deps, not on every render).
#[test]
fn the_launchers_selected_agent_follows_a_new_pick_and_is_not_re_selected_otherwise() {
    let mut s = folderless_alpha();
    s.session.composer.attach.shown.borrow_mut().push(Host::Launcher("p-a".into()));
    set_alpha_folder(&mut s, Some("/w/alpha"));
    s.launcher_warm();
    assert_eq!(selected(&s), Some("cfg-b"), "the saved pick is selected");

    // Another part of the app selects a different agent: the poll leaves it alone.
    s.select_agent(Some("cfg-a".into()));
    s.launcher_warm();
    assert_eq!(selected(&s), Some("cfg-a"), "an unchanged shown agent is not selected again");

    // A new pick changes the shown agent, so the next poll selects it.
    s.session.composer.picked = Some("cfg-a".into());
    s.launcher_warm();
    s.session.composer.picked = Some("cfg-b".into());
    s.launcher_warm();
    assert_eq!(selected(&s), Some("cfg-b"), "a new pick is selected on the next warm");
}

/// The selector's setup saves the agent list optimistically. Done before the host's
/// `acp/agents` reply, that must not count as the list's first read, or the reply would not
/// select the saved agent.
#[test]
fn an_agent_set_up_before_the_list_is_read_leaves_the_selection_to_the_read() {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.last_agent_loaded(None);
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "gemini", "name": "Gemini", "status": "ready", "installed": { "command": "gemini", "args": ["--acp"] } }
    ]}));
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup("acp-registry:gemini".into()), &mut tx);
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);

    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    let call = s
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == "shared/lww/acp/agents" => Some(*call),
            _ => None,
        })
        .expect("the agent list is read");
    let saved = json!([{ "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} }]);
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 3, "value": { "_version": 1, "data": saved } }))) });
    assert_eq!(selected(&s), Some("agent-1"), "the read selects the saved list's agent");
}
