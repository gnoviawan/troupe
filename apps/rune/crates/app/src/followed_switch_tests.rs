//! An open chat whose agent another window switches: the conversation goes on in a new session there, and it does here too.
use std::collections::BTreeSet;

use client::ws::{Command, Output};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};

const DESKTOP: (f32, f32) = (1280.0, 800.0);

/// The app with a host that answers it. The chat is "old"; another window goes on with it as "new".
struct App {
    rt: Runtime<State>,
    answered: BTreeSet<u64>,
    /// The switch marker "old" has in the host's log.
    marker: Option<Value>,
    /// The host doesn't have the new chat.
    lost: bool,
    /// The host answers nothing about chats for now.
    slow: bool,
    /// The agent works on the last message for now.
    busy: bool,
    /// The next chat the host starts.
    next: &'static str,
}

fn marker(to: &str) -> Value {
    json!({ "id": "switch:seq-9", "seq": 9, "fromConfigId": "claude", "toConfigId": "gemini", "newSessionId": to, "summaryText": "", "timestamp": 9 })
}

impl App {
    /// A chat with Claude that answered once, in a tab beside a file or as a quick chat.
    fn new(quick: bool, size: (f32, f32)) -> Self {
        let mut s = crate::tests::showing_alpha();
        s.apply(crate::tests::read_reply(8, Value::Null));
        s.apply(crate::tests::read_reply(9, Value::Null));
        s.layout.status = model::shell_layout::Status::Ready;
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
        let mut app = Self { rt, answered: BTreeSet::new(), marker: None, lost: false, slow: false, busy: false, next: "old" };
        app.run();
        app
    }

    /// Answers what the app asked until it asks nothing more.
    fn run(&mut self) {
        for _ in 0..16 {
            crate::tests::polled(&mut self.rt);
            for (call, kind, payload) in self.asked() {
                let Some(result) = self.reply(call, kind, &payload) else { continue };
                self.answered.insert(call);
                self.rt.update_if(|s, _| {
                    s.apply(Output::Reply { call, result: result.map(Some) });
                    true
                });
                if kind == WsRequestType::SendPrompt && !self.busy {
                    self.turn_ends(&payload);
                }
            }
        }
    }

    fn asked(&self) -> Vec<(u64, WsRequestType, Value)> {
        let open = |c: &Command| match c {
            Command::Call { call, kind, payload, .. } if !self.answered.contains(call) => Some((*call, *kind, payload.clone())),
            _ => None,
        };
        self.rt.state.session.sync.sent.iter().filter_map(open).collect()
    }

    fn turn_ends(&mut self, prompt: &Value) {
        let (agent, chat, turn) = (&prompt["agentId"], &prompt["sessionId"], &prompt["turnId"]);
        self.step(json!({ "_onPromptComplete": [{ "agentId": agent, "sessionId": chat, "turnId": turn, "stopReason": "end_turn" }, 11] }));
    }

    fn step(&mut self, event: Value) {
        self.rt.update_if(|s, _| {
            s.acp_step(serde_json::from_value(event).expect("an event"));
            true
        });
    }

    fn reply(&mut self, call: u64, kind: WsRequestType, payload: &Value) -> Option<Result<Value, WsError>> {
        Some(Ok(match kind {
            WsRequestType::SpawnAgent => {
                let agent = if payload["config"]["configId"] == "gemini" { "agent-gemini".to_owned() } else { format!("agent-{call}") };
                json!({ "agentId": agent, "capabilities": { "loadSession": true }, "authMethods": [] })
            }
            WsRequestType::CreateSession if payload["ephemeral"] == true => json!({ "sessionId": format!("ahead-{call}") }),
            WsRequestType::CreateSession => json!({ "sessionId": self.next }),
            WsRequestType::SendPrompt => json!({ "receipt": "accepted" }),
            WsRequestType::LoadSession => json!({}),
            WsRequestType::ListAgents => json!([]),
            WsRequestType::GetSessionPayload | WsRequestType::GetSessionPayloadTail => {
                let id = payload["sessionId"].as_str().unwrap_or_default().to_owned();
                if self.slow {
                    return None;
                }
                if self.lost && id == "new" {
                    return Some(Err(WsError { code: "NOT_FOUND".into(), message: "no such chat".into(), details: None }));
                }
                let old = id == "old";
                let config = if old { "claude" } else { "gemini" };
                let message = |id: &str, role: &str, text: &str, seq: u32| {
                    let blocks = json!([{ "type": "text", "text": text }]);
                    json!({ "id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": seq, "seq": seq })
                };
                let messages = if old {
                    vec![message("m1", "user", "hi", 1)]
                } else {
                    vec![message("m2", "user", "carry on", 1), message("m3", "agent", "gladly", 2)]
                };
                json!({
                    "metadata": {
                        "id": id, "agentId": "gone", "agentConfigId": config, "cwd": "/w/alpha", "projectId": "p-a", "title": id,
                        "status": "closed", "createdAt": 5, "lastSeq": 9,
                    },
                    "messages": messages, "toolCalls": [], "switches": self.marker.iter().filter(|_| old).collect::<Vec<_>>(),
                })
            }
            WsRequestType::StoreRead if payload["key"].as_str().is_some_and(|key| key.contains("thread-notes/") || key.contains("chat-draft/")) => {
                json!({ "revision": 0, "value": null })
            }
            WsRequestType::StoreWrite => json!({ "revision": 2 }),
            WsRequestType::RecordAgentSwitch => {
                // The host tells every window, this one too.
                self.told();
                crate::tests::polled(&mut self.rt);
                Value::Null
            }
            _ => return None,
        }))
    }

    /// The other window sends its message to another agent; the host tells this one.
    fn switched_elsewhere(&mut self) {
        self.marker = Some(marker("new"));
        self.told();
        self.run();
    }

    fn told(&mut self) {
        let mut event = marker("new");
        event["sessionId"] = json!("old");
        self.step(json!({ "_onAgentSwitch": [event, 9] }));
    }

    fn tap(&mut self, key: &str) {
        crate::tests::tap(&mut self.rt, key);
        crate::tests::polled(&mut self.rt);
    }

    fn type_text(&mut self, text: &str) {
        self.rt.key(KeyEvent { key: Key::Text(text.into()), mods: Mods::default() });
        crate::tests::polled(&mut self.rt);
    }

    fn enter(&mut self) {
        self.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        self.run();
    }

    fn focused(&mut self) -> Option<String> {
        let mut key = None;
        self.rt.update(|_, tx| key = tx.focused().map(str::to_owned));
        key
    }

    fn draft(&self, chat: &str) -> String {
        self.rt.state.draft(&Host::Chat(chat.into())).map_or(String::new(), |draft| draft.edit.text.clone())
    }

    fn tabs(&self) -> Vec<String> {
        let leaves = model::workspace::leaves(self.rt.state.session.workspace.root());
        leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).map(|tab| tab.id().to_owned()).collect()
    }

    /// The chat and the agent each message went to, after the first.
    fn messages_sent(&self) -> Vec<(String, String)> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let prompt = |c: &Command| match c {
            Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some((text(&payload["sessionId"]), text(&payload["agentId"]))),
            _ => None,
        };
        self.rt.state.session.sync.sent.iter().filter_map(prompt).skip(1).collect()
    }

    fn says(&self, text: &str) -> usize {
        self.rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(text)).count()
    }
}

/// The chat goes on in its place, with the whole conversation, and the next message reaches the agent the user picked.
#[test]
fn an_open_chat_goes_on_when_another_window_switches_its_agent() {
    for quick in [false, true] {
        for size in [DESKTOP, (390.0, 844.0)] {
            let mut app = App::new(quick, size);
            app.switched_elsewhere();
            let at = format!("quick {quick}, {size:?}");
            let tabs = if quick { vec!["edit-/w/alpha/a.md"] } else { vec!["edit-/w/alpha/a.md", "chat-new"] };
            assert_eq!(app.tabs(), tabs, "{at}");
            assert_eq!(app.rt.state.new_chat.quick, quick.then(|| QuickView::Chat("new".into())), "{at}");
            assert!(crate::tests::present(&app.rt, "composer-chat-new-field"), "{at}");
            assert_eq!((app.says("hi"), app.says("gladly")), (1, 1), "{at}: the conversation shows whole");
            app.tap("composer-chat-new-field");
            app.type_text("and then?");
            if size == DESKTOP { app.enter() } else { app.tap("composer-chat-new-send"); app.run() }
            assert_eq!(app.messages_sent(), [("new".to_owned(), "agent-gemini".to_owned())], "{at}");
        }
    }
}

/// The user types on while the chat changes under them.
#[test]
fn what_the_user_is_writing_goes_on_with_the_chat() {
    for quick in [false, true] {
        let mut app = App::new(quick, DESKTOP);
        app.tap("tool-strip-notes");
        app.tap("note-quick-add-old");
        app.type_text("half a note");
        app.tap("composer-chat-old-field");
        app.type_text("half a mess");
        app.switched_elsewhere();
        assert_eq!(app.focused().as_deref(), Some("composer-chat-new-field"), "quick {quick}: the keyboard stays");
        app.type_text("age");
        assert_eq!(app.draft("new"), "half a message", "quick {quick}");
        let note = app.rt.state.session.chat.notes.drafts.get("new").map(|draft| draft.text.clone());
        assert_eq!(note.as_deref(), Some("half a note"), "quick {quick}");
        assert!(app.messages_sent().is_empty(), "quick {quick}: nothing was sent");
    }
}

/// The chat is still being changed over. What the user sends now must not end up with the old agent.
#[test]
fn a_message_sent_while_the_chat_changes_over_reaches_the_new_agent() {
    let mut app = App::new(false, DESKTOP);
    app.slow = true;
    app.switched_elsewhere();
    app.tap("composer-chat-old-field");
    app.type_text("and then?");
    app.enter();
    assert!(app.messages_sent().is_empty(), "it waits");
    app.slow = false;
    app.run();
    assert_eq!(app.messages_sent(), [("new".to_owned(), "agent-gemini".to_owned())]);
}

/// The user is busy in another pane. The chat beside it goes on, but it does not take the pane, the keyboard or the address.
#[test]
fn a_chat_beside_the_users_pane_goes_on_quietly() {
    let mut app = App::new(false, DESKTOP);
    app.rt.update_if(|s, _| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        let file = model::workspace::Tab::Editor { id: "edit-/w/alpha/b.md".into(), file_path: "/w/alpha/b.md".into() };
        let side = serde_json::from_value(json!("right")).expect("a side");
        let split = model::workspace::Event::SplitPane(pane, model::workspace::Direction::Horizontal, file, side, None);
        s.session.workspace.step(split);
        true
    });
    app.run();
    let pane = app.rt.state.session.workspace.tree().active_pane_id.clone();
    let writes = app.rt.state.session.chat_route.writes.clone();
    app.switched_elsewhere();
    assert!(app.tabs().contains(&"chat-new".to_owned()), "{:?}", app.tabs());
    assert_eq!(app.rt.state.session.workspace.tree().active_pane_id, pane);
    assert_eq!(app.rt.state.session.chat_route.writes, writes);
}

/// The chat's project is not on screen when the switch happens. It goes on once the user comes back.
#[test]
fn a_chat_of_another_project_goes_on_once_it_shows() {
    let mut app = App::new(false, DESKTOP);
    app.rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    app.run();
    app.switched_elsewhere();
    app.rt.update_if(|s, _| {
        s.select_project("p-a");
        true
    });
    app.run();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-new"]);
}

/// The new chat can't be opened here. The old one stays as it is, and the app does not try for ever.
#[test]
fn a_chat_that_cannot_go_on_stays() {
    let mut app = App::new(false, DESKTOP);
    app.lost = true;
    app.tap("composer-chat-old-field");
    app.type_text("half a message");
    app.switched_elsewhere();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-old"]);
    assert_eq!(app.draft("old"), "half a message");
    let loads = app.rt.state.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::LoadSession, .. })).count();
    assert_eq!(loads, 0, "the old chat still runs: it is not started again");
    let reads = |app: &App| {
        let read = |c: &&Command| matches!(c, Command::Call { kind: WsRequestType::GetSessionPayload | WsRequestType::GetSessionPayloadTail, .. });
        app.rt.state.session.sync.sent.iter().filter(read).count()
    };
    let asked = reads(&app);
    app.run();
    assert_eq!(reads(&app), asked, "it is quiet now");
    assert!(crate::tests::present(&app.rt, "composer-chat-old-field"));
}

/// The host tells of a switch before its log shows it.
#[test]
fn a_chat_goes_on_although_its_log_does_not_show_the_switch_yet() {
    let mut app = App::new(false, DESKTOP);
    app.told();
    app.run();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-new"]);
}

/// The old agent is still answering a message sent from here. The answer comes first, and then the chat goes on.
#[test]
fn a_running_turn_ends_before_the_chat_goes_on() {
    let mut app = App::new(false, DESKTOP);
    app.busy = true;
    app.tap("composer-chat-old-field");
    app.type_text("one more thing");
    app.enter();
    app.switched_elsewhere();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-old"]);
    let turn = app.rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.clone()),
        _ => None,
    });
    let turn = turn.expect("the message");
    app.turn_ends(&turn);
    app.run();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-new"]);
}

/// The user switches the agent here, with a note half written.
#[test]
fn a_half_typed_note_goes_along_with_a_switch_made_here() {
    let mut app = App::new(false, DESKTOP);
    app.next = "new";
    app.tap("tool-strip-notes");
    app.tap("note-quick-add-old");
    app.type_text("half a note");
    let host = Host::Chat("old".into());
    app.rt.update_if(|s, tx| {
        s.composer_switch(&host, ui::composer::agent_menu::SwitchAct::Agent("gemini".into()), tx);
        true
    });
    app.run();
    app.tap("composer-chat-old-field");
    app.type_text("carry on");
    app.enter();
    assert_eq!(app.tabs(), ["edit-/w/alpha/a.md", "chat-new"]);
    assert_eq!(app.rt.state.session.chat.notes.drafts.get("new").map(|draft| draft.text.as_str()), Some("half a note"));
    assert_eq!((app.draft("old"), app.draft("new")), (String::new(), String::new()), "the sent message is not left behind");
    assert_eq!(app.focused().as_deref(), Some("composer-chat-new-field"), "the keyboard stays");
    let read = |c: &Command| matches!(c, Command::Call { kind: WsRequestType::GetSessionPayload, payload, .. } if payload["sessionId"] == "old");
    assert!(!app.rt.state.session.sync.sent.iter().any(read), "it is not followed as a switch made elsewhere");
}

/// A chat's own window is registered under its chat, so it can't go on as another one yet. It must stay whole: with only half
/// of it moved, a message would go to a chat this window doesn't show.
#[test]
fn a_chats_own_window_stays_on_its_chat() {
    let mut app = App::new(false, DESKTOP);
    app.rt.update_if(|s, _| {
        s.route = crate::Route::ThreadWindow("old".into());
        true
    });
    app.run();
    app.switched_elsewhere();
    assert_eq!(app.rt.state.route, crate::Route::ThreadWindow("old".into()));
    app.tap("composer-chat-old-field");
    app.type_text("and then?");
    app.enter();
    assert_eq!(app.messages_sent().iter().map(|(chat, _)| chat.as_str()).collect::<Vec<_>>(), ["old"]);
    assert_eq!(app.says("and then?"), 1, "the message shows here");
}
