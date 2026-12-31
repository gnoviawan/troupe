//! A quick chat's agent switch (`RemapChatTab`): the conversation goes on as another chat, and the quick view goes with it. A
//! quick chat has no tab, so nothing may open in the project behind it.
use client::ws::{Command, Output};
use model::chat_route::Write;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};

fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    let of = |c: &Command| match c {
        Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
        _ => None,
    };
    s.session.sync.sent.iter().filter_map(of).collect()
}

fn answer(rt: &mut Runtime<State>, kind: WsRequestType, result: Value) {
    let (call, _) = calls(&rt.state, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(result)) });
        true
    });
    crate::tests::polled(rt);
    crate::tests::polled(rt);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut key = None;
    rt.update(|_, tx| key = tx.focused().map(str::to_owned));
    key
}

const DESKTOP: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn tap(rt: &mut Runtime<State>, key: &str) {
    crate::tests::tap(rt, key);
    crate::tests::polled(rt);
}

/// A chat with Claude that the launcher started and that answered once: a quick chat, or one in a tab. A note is open in the
/// project.
fn claude_chat(quick: bool, size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([
        { "id": "claude", "name": "Claude", "command": "claude-acp" },
        { "id": "gemini", "name": "Gemini", "command": "gemini-acp" },
    ])));
    s.last_agent_loaded(Some(json!({ "agentId": "claude", "mode": "acp" })));
    s.session.workspace.step(model::workspace::Event::AddEditorTab("/w/alpha/a.md".into(), None));
    s.session.host = Some(crate::host::Host::quiet());
    if quick { s.open_new_quick_chat("test") } else { s.open_new_chat(None, None, "test") }
    let launcher = Host::Launcher(if quick { QUICK.into() } else { "p-a".into() });
    let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    crate::tests::polled(&mut rt);
    rt.update_if(|s, _| {
        s.draft_mut(&launcher).edit.insert("hi");
        s.composer_send(&launcher);
        crate::launch_claim_tests::no_saved_picks(s, "claude");
        true
    });
    crate::tests::polled(&mut rt);
    answer(&mut rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-1", "capabilities": {}, "authMethods": [] }));
    answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "old" }));
    answer(&mut rt, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    let turn = calls(&rt.state, WsRequestType::SendPrompt).pop().expect("the first prompt").1["turnId"].clone();
    let done = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "old", "turnId": turn, "stopReason": "end_turn" }, 4] });
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(done).expect("an event"));
        true
    });
    crate::tests::polled(&mut rt);
    rt
}

/// Picks Gemini in the chat's agent menu, writes "carry on" and sends it. The new agent starts; its chat doesn't exist yet.
fn sent_to_gemini(quick: bool, size: (f32, f32)) -> Runtime<State> {
    let mut rt = claude_chat(quick, size);
    let started = json!({ "agentId": "agent-2", "capabilities": {}, "authMethods": [] });
    let host = Host::Chat("old".into());
    rt.update_if(|s, tx| {
        s.composer_switch(&host, ui::composer::agent_menu::SwitchAct::Agent("gemini".into()), tx);
        true
    });
    crate::tests::polled(&mut rt);
    if !quick {
        // A tab's chat warms the new agent up. A quick chat can't.
        answer(&mut rt, WsRequestType::SpawnAgent, started.clone());
    }
    tap(&mut rt, "composer-chat-old-field");
    rt.key(KeyEvent { key: Key::Text("carry on".into()), mods: Mods::default() });
    crate::tests::polled(&mut rt);
    tap(&mut rt, "composer-chat-old-field");
    if size == PHONE {
        tap(&mut rt, "composer-chat-old-send");
    } else {
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        crate::tests::polled(&mut rt);
    }
    if quick {
        answer(&mut rt, WsRequestType::SpawnAgent, started);
    }
    rt
}

/// The host makes the new chat and notes the switch.
fn switched(rt: &mut Runtime<State>) {
    answer(rt, WsRequestType::CreateSession, json!({ "sessionId": "new" }));
    answer(rt, WsRequestType::RecordAgentSwitch, Value::Null);
    let (_, sent) = calls(&rt.state, WsRequestType::SendPrompt).pop().expect("the message");
    assert_eq!(sent["sessionId"], "new", "the message goes to the new agent");
    answer(rt, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    for _ in 0..3 {
        crate::tests::polled(rt);
    }
}

fn tabs(rt: &Runtime<State>) -> Vec<String> {
    let leaves = model::workspace::leaves(rt.state.session.workspace.root());
    leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).map(|tab| tab.id().to_owned()).collect()
}

#[test]
fn a_quick_chats_agent_switch_stays_in_the_quick_view() {
    for size in [DESKTOP, PHONE] {
        let mut rt = sent_to_gemini(true, size);
        switched(&mut rt);
        assert_eq!(rt.state.new_chat.quick, Some(QuickView::Chat("new".into())), "{size:?}: the view shows the chat that goes on");
        assert_eq!(tabs(&rt), ["edit-/w/alpha/a.md"], "{size:?}: nothing opens in the project behind it");
        assert!(crate::tests::present(&rt, "composer-chat-new-field"), "{size:?}");
        assert!(!crate::tests::present(&rt, "composer-chat-old-field"), "{size:?}");
        let draft = |id: &str| rt.state.draft(&Host::Chat(id.into())).map_or(String::new(), |draft| draft.edit.text.clone());
        assert_eq!((draft("old"), draft("new")), (String::new(), String::new()), "{size:?}: the message is sent, not left behind");
    }
}

/// Back must not stop at the chat that ended: it would only lead forward again.
#[test]
fn a_switched_quick_chat_takes_over_the_old_ones_address() {
    let mut rt = sent_to_gemini(true, DESKTOP);
    switched(&mut rt);
    assert_eq!(rt.state.session.chat_route.writes, [Write::Push("#/c/old".into()), Write::Replace("#/c/new".into())]);
}

/// The user opened another page meanwhile: its address stays, and so does the page.
#[test]
fn a_quick_chat_switched_behind_another_page_leaves_that_page_alone() {
    let mut rt = sent_to_gemini(true, DESKTOP);
    rt.update_if(|s, _| {
        s.open_snapshots();
        true
    });
    crate::tests::polled(&mut rt);
    let writes = rt.state.session.chat_route.writes.clone();
    assert_eq!(writes.last(), Some(&Write::Push("#/snapshots".into())));
    switched(&mut rt);
    assert_eq!(rt.state.route, crate::Route::Snapshots);
    assert_eq!(rt.state.session.chat_route.writes, writes);
    assert_eq!(rt.state.new_chat.quick, Some(QuickView::Chat("new".into())), "it is behind the page");
}

/// The user goes on typing after the switch, in a tab as in a quick chat.
#[test]
fn the_keyboard_stays_in_the_composer_through_an_agent_switch() {
    for quick in [true, false] {
        let mut rt = sent_to_gemini(quick, DESKTOP);
        switched(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some("composer-chat-new-field"), "quick {quick}");

        // The user went elsewhere meanwhile.
        let mut rt = sent_to_gemini(quick, DESKTOP);
        rt.update_if(|_, tx| {
            tx.focus("tool-strip-explorer", false);
            true
        });
        crate::tests::polled(&mut rt);
        switched(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some("tool-strip-explorer"), "quick {quick}");
    }
}

/// The switch goes on while the user is somewhere else. It must not take the screen, or add a tab.
#[test]
fn a_quick_chat_left_during_its_agent_switch_stays_away() {
    let elsewhere: [(&str, fn(&mut State)); 3] = [
        ("the project", |s| s.leave_quick_view("test")),
        ("another quick chat", |s| s.new_chat.quick = Some(QuickView::Chat("other".into()))),
        ("a new quick chat", |s| s.open_new_quick_chat("test")),
    ];
    for (place, go) in elsewhere {
        for polled in [true, false] {
            let mut rt = sent_to_gemini(true, DESKTOP);
            answer(&mut rt, WsRequestType::CreateSession, json!({ "sessionId": "new" }));
            rt.update_if(|s, _| {
                go(s);
                true
            });
            if polled {
                crate::tests::polled(&mut rt);
            }
            let shown = rt.state.new_chat.quick.clone();
            answer(&mut rt, WsRequestType::RecordAgentSwitch, Value::Null);
            assert_eq!(rt.state.new_chat.quick, shown, "{place}");
            assert_eq!(tabs(&rt), ["edit-/w/alpha/a.md"], "{place}");
        }
    }
}

/// The agent was switched in another window. The quick chat opens here from its old address or an old window, and its history
/// says where it goes on.
#[test]
fn a_quick_chat_switched_in_another_window_goes_on_in_the_quick_view() {
    let mut rt = claude_chat(true, DESKTOP);
    let marker = json!([{ "id": "switch:seq-3", "seq": 3, "fromConfigId": "claude", "toConfigId": "gemini", "newSessionId": "theirs", "summaryText": "", "timestamp": 3 }]);
    let history = |id: &Value| {
        let (config, switches) = if *id == "shut" { ("claude", marker.clone()) } else { ("gemini", json!([])) };
        json!({
            "metadata": { "id": id, "agentId": "gone", "agentConfigId": config, "cwd": "/q", "kind": "quick", "title": id, "status": "closed", "createdAt": 5, "lastSeq": 3 },
            "messages": [], "toolCalls": [], "switches": switches,
        })
    };
    let mut answered: std::collections::BTreeSet<u64> = Default::default();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(QuickView::Chat("shut".into()));
        s.sync_chats();
        s.reopen_chat("shut");
        true
    });
    for _ in 0..12 {
        for kind in [WsRequestType::GetSessionPayloadTail, WsRequestType::GetSessionPayload, WsRequestType::ListAgents, WsRequestType::SpawnAgent, WsRequestType::LoadSession] {
            for (call, asked) in calls(&rt.state, kind) {
                // The first agent runs since the chat before.
                if asked["config"]["configId"] == "claude" || !answered.insert(call) {
                    continue;
                }
                let result = match kind {
                    WsRequestType::ListAgents => json!([]),
                    WsRequestType::SpawnAgent => json!({ "agentId": "agent-9", "capabilities": { "loadSession": true }, "authMethods": [] }),
                    WsRequestType::LoadSession => json!({}),
                    _ => history(&asked["sessionId"]),
                };
                rt.update_if(|s, _| {
                    s.apply(Output::Reply { call, result: Ok(Some(result)) });
                    true
                });
            }
        }
        crate::tests::polled(&mut rt);
    }
    assert_eq!(rt.state.new_chat.quick, Some(QuickView::Chat("theirs".into())));
    assert_eq!(tabs(&rt), ["edit-/w/alpha/a.md"]);
}
