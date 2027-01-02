//! A Send from the launcher takes the warm session the launcher prepared, as `AgentLauncher`
//! claims it before `launchChat`, instead of starting a second agent for the chat.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;
use crate::tests::{read_reply, showing_alpha};

/// Alpha shown and one agent read.
pub(crate) fn ready() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A", "command": "a" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    s
}

pub(crate) fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) fn reply(s: &mut State, kind: WsRequestType, result: Value) {
    let (call, _) = calls(s, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    s.apply(Output::Reply { call, result: Ok(Some(result)) });
    s.flush_chat();
}

/// Answers every read of `config`'s saved picks still out with nothing saved, as a launch
/// holds its picks and first prompt until that read lands.
pub(crate) fn no_saved_picks(s: &mut State, config: &str) {
    let suffix = format!("agents/composer-options/{config}");
    let reads: Vec<u64> = calls(s, WsRequestType::StoreRead)
        .into_iter()
        .filter(|(_, p)| p["key"].as_str().is_some_and(|k| k.ends_with(&suffix)))
        .map(|(call, _)| call)
        .collect();
    for call in reads {
        s.apply(read_reply(call, Value::Null));
    }
    s.flush_chat();
}

/// The launcher on screen, its agent warmed into `warm-1` on `agent-w`.
pub(crate) fn warmed() -> (State, Host) {
    let mut s = ready();
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    s.launcher_warm();
    s.flush_chat();
    reply(&mut s, WsRequestType::SpawnAgent, json!({ "agentId": "agent-w" }));
    reply(&mut s, WsRequestType::CreateSession, json!({ "sessionId": "warm-1" }));
    let cwd = s.selector_ctx(&host).cwd;
    assert!(s.session.chat.acp.prepare_status("cfg-a", &cwd).prepared, "the launcher's agent is warm");
    no_saved_picks(&mut s, "cfg-a");
    (s, host)
}

#[test]
fn a_send_from_the_launcher_takes_the_warm_session_instead_of_starting_another_agent() {
    let (mut s, host) = warmed();
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.flush_chat();
    assert!(s.session.composer.launching.is_none(), "no agent starts for the chat");
    let promoted = calls(&s, WsRequestType::PromoteSession);
    assert_eq!(promoted.last().map(|(_, p)| p["sessionId"].clone()), Some(json!("warm-1")), "the warm session becomes the chat");
    let prompt = calls(&s, WsRequestType::SendPrompt).pop().expect("the first prompt goes");
    assert_eq!((prompt.1["sessionId"].clone(), prompt.1["agentId"].clone()), (json!("warm-1"), json!("agent-w")));
}

/// Puts a `@conversation` pill for a loaded chat in `host`'s draft.
fn mention_loaded_chat(s: &mut State, host: &Host) {
    use ui::composer::Pill;
    use ui::composer::field::{put_pill, trigger};
    let message = serde_json::from_value(json!({
        "id": "u", "role": "user", "blocks": [{ "type": "text", "text": "Fix the build" }],
        "streaming": false, "timestamp": 1.0, "seq": 1,
    }))
    .expect("message");
    s.session.chat.acp.messages.insert("chat-2".into(), vec![message]);
    let draft = s.draft_mut(host);
    draft.edit.insert("see @");
    let t = trigger(&draft.edit, false).expect("mention");
    put_pill(&mut draft.edit, t.range, &Pill::Conversation { title: "Build fix".into(), session_id: "chat-2".into() });
}

#[test]
fn a_warm_launch_clears_the_launch_contexts() {
    let (mut s, host) = warmed();
    mention_loaded_chat(&mut s, &host);
    s.composer_send(&host);
    s.flush_chat();
    let (_, prompt) = calls(&s, WsRequestType::SendPrompt).pop().expect("the warm session took the send");
    assert!(prompt.to_string().contains("<termul-conversation id="), "the contexts rode the send: {prompt}");
    assert!(s.session.composer.launch_chats.is_none(), "no stale contexts outlive the warm launch");
}

#[test]
fn an_empty_panes_launcher_resumes_a_waiting_mention_send() {
    let s = ready();
    assert!(s.session.workspace.tree().agent_launcher_pane_id.is_none(), "no launcher id: the empty pane shows it");
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let host = Host::Launcher("p-a".into());
    mention_send(&mut rt.state, &host);
    assert!(rt.state.session.composer.launching.is_none() && calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "Send waits on the read");
    reply(&mut rt.state, WsRequestType::GetSessionPayloadTail, json!({ "messages": [], "toolCalls": [] }));
    assert!(!calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "the shown launcher's Send resumed and started the agent");
}

#[test]
fn the_quick_view_hides_an_empty_panes_launcher_and_drops_its_waiting_send() {
    let mut rt = crate::tests::runtime_with(ready(), (1280.0, 800.0));
    let host = Host::Launcher("p-a".into());
    mention_send(&mut rt.state, &host);
    // New quick chat: the quick view replaces the workspace; the empty pane is still there.
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher);
        true
    });
    rt.frame(0.1);
    reply(&mut rt.state, WsRequestType::GetSessionPayloadTail, json!({ "messages": [], "toolCalls": [] }));
    assert!(calls(&rt.state, WsRequestType::SpawnAgent).is_empty(), "the hidden launcher starts nothing");
    assert!(rt.state.draft(&host).is_some_and(|d| !d.edit.text.is_empty()), "its draft is kept");
    assert!(!rt.state.session.composer.mention_reads.contains_key(&host), "the dropped Send's read is cleared");
}

fn mention_send(s: &mut State, host: &Host) {
    let draft = s.draft_mut(host);
    draft.edit.insert("see @");
    let t = ui::composer::field::trigger(&draft.edit, false).expect("mention");
    let pill = ui::composer::Pill::Conversation { title: "Build fix".into(), session_id: "chat-2".into() };
    ui::composer::field::put_pill(&mut draft.edit, t.range, &pill);
    s.composer_send(host);
}
