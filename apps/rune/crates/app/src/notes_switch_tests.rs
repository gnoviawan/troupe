//! Notes through an agent switch: the conversation goes on in a new session, and its Notes panel keeps every note. The tests
//! write, edit and read notes in the panel; a small host keeps the records.
use std::collections::{BTreeMap, BTreeSet};

use client::ws::{Command, Output};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};

/// The app with a host that answers it: chats are named "one", "two" and so on, in the order they start.
struct App {
    rt: Runtime<State>,
    records: BTreeMap<String, Value>,
    answered: BTreeSet<u64>,
    started: Vec<String>,
    /// The next read or write of a note record fails.
    fails: Option<WsRequestType>,
    /// The revision of each record, and the record it is of.
    revisions: BTreeMap<String, (Value, u64)>,
    /// What another window saves right before this one's next write of a record arrives.
    meanwhile: Vec<(String, Value)>,
    /// A host from before it checked the revision of these records.
    old_host: bool,
    /// How many writes came too late.
    refused: usize,
    /// The saved history of a chat, by chat.
    histories: BTreeMap<String, Value>,
}

const NAMES: [&str; 3] = ["one", "two", "three"];

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    crate::tests::polled(rt);
}

impl App {
    /// A window with a project open. Its Notes panel is open once a chat shows.
    fn new() -> Self {
        Self::with(BTreeMap::new())
    }

    fn with(records: BTreeMap<String, Value>) -> Self {
        let mut s = crate::tests::showing_alpha();
        s.apply(crate::tests::read_reply(8, Value::Null));
        s.apply(crate::tests::read_reply(9, Value::Null));
        s.layout.status = model::shell_layout::Status::Ready;
        s.agents_loaded(Some(json!([
            { "id": "claude", "name": "Claude", "command": "claude-acp" },
            { "id": "gemini", "name": "Gemini", "command": "gemini-acp" },
        ])));
        s.last_agent_loaded(Some(json!({ "agentId": "claude", "mode": "acp" })));
        s.session.host = Some(crate::host::Host::quiet());
        let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        Self { rt, records, answered: BTreeSet::new(), started: Vec::new(), fails: None, revisions: BTreeMap::new(), meanwhile: Vec::new(), old_host: false, refused: 0, histories: BTreeMap::new() }
    }

    /// Answers what the app asked until it asks nothing more. Each message is answered at once.
    fn run(&mut self) {
        for _ in 0..12 {
            crate::tests::polled(&mut self.rt);
            let asked: Vec<(u64, WsRequestType, Value)> = self.rt.state.session.sync.sent.iter().filter_map(|c| match c {
                Command::Call { call, kind, payload, .. } if !self.answered.contains(call) => Some((*call, *kind, payload.clone())),
                _ => None,
            }).collect();
            for (call, kind, payload) in asked {
                let Some(result) = self.reply(call, kind, &payload) else { continue };
                self.answered.insert(call);
                self.rt.update_if(|s, _| {
                    s.apply(Output::Reply { call, result: result.map(Some) });
                    true
                });
                if kind == WsRequestType::SendPrompt {
                    self.turn_ends(&payload);
                }
            }
        }
    }

    fn revision(&mut self, chat: &str) -> u64 {
        let Some(now) = self.records.get(chat) else { return 0 };
        let known = self.revisions.entry(chat.to_owned()).or_insert_with(|| (now.clone(), 1));
        if known.0 != *now {
            *known = (now.clone(), known.1 + 1);
        }
        known.1
    }

    fn reply(&mut self, call: u64, kind: WsRequestType, payload: &Value) -> Option<Result<Value, WsError>> {
        let key = payload["key"].as_str().filter(|key| key.contains("thread-notes/"));
        let record = key.map(|key| key.rsplit('/').next().unwrap_or_default().to_owned());
        if record.is_some() && self.fails == Some(kind) {
            self.fails = None;
            return Some(Err(WsError { code: "STORE".into(), message: "the disk is full".into(), details: None }));
        }
        Some(Ok(match (kind, record) {
            (WsRequestType::StoreRead, Some(chat)) => json!({ "revision": self.revision(&chat), "value": self.records.get(&chat) }),
            (WsRequestType::StoreWrite, Some(chat)) => {
                if let Some(at) = self.meanwhile.iter().position(|(of, _)| *of == chat) {
                    self.revision(&chat);
                    let (_, theirs) = self.meanwhile.remove(at);
                    self.records.insert(chat.clone(), theirs);
                }
                let now = self.revision(&chat);
                if !self.old_host && payload["baseRevision"].as_u64().is_some_and(|base| base != now) {
                    self.refused += 1;
                    return Some(Err(WsError { code: "STORE_CAS_FAILED".into(), message: "changed".into(), details: None }));
                }
                self.records.insert(chat.clone(), model::persistence::unwrap_stored(payload["value"].clone()));
                json!({ "revision": self.revision(&chat) })
            }
            (WsRequestType::GetSessionPayload | WsRequestType::GetSessionPayloadBefore, _) => {
                let chat = payload["sessionId"].as_str().unwrap_or_default();
                self.histories.get(chat)?.clone()
            }
            (WsRequestType::SpawnAgent, _) => json!({ "agentId": format!("agent-{call}"), "capabilities": {}, "authMethods": [] }),
            // Started ahead of a pick, never shown.
            (WsRequestType::CreateSession, _) if payload["ephemeral"] == true => json!({ "sessionId": format!("ahead-{call}") }),
            (WsRequestType::CreateSession, _) => {
                self.started.push(NAMES[self.started.len()].to_owned());
                json!({ "sessionId": self.started.last() })
            }
            (WsRequestType::RecordAgentSwitch, _) => Value::Null,
            (WsRequestType::SendPrompt, _) => json!({ "receipt": "accepted" }),
            _ => return None,
        }))
    }

    fn turn_ends(&mut self, prompt: &Value) {
        let (agent, chat, turn) = (&prompt["agentId"], &prompt["sessionId"], &prompt["turnId"]);
        let done = json!({ "_onPromptComplete": [{ "agentId": agent, "sessionId": chat, "turnId": turn, "stopReason": "end_turn" }, 4] });
        self.rt.update_if(|s, _| {
            s.acp_step(serde_json::from_value(done).expect("an event"));
            true
        });
    }

    fn tap(&mut self, key: &str) {
        crate::tests::tap(&mut self.rt, key);
        self.run();
    }

    fn type_text(&mut self, text: &str) {
        press(&mut self.rt, Key::Text(text.into()), Mods::default());
    }

    /// Starts a chat with Claude and opens the Notes panel beside it.
    fn starts_chat(&mut self, quick: bool) {
        let launcher = Host::Launcher(if quick { QUICK.into() } else { "p-a".into() });
        self.rt.update_if(|s, _| {
            if quick { s.open_new_quick_chat("test") } else { s.open_new_chat(None, None, "test") }
            true
        });
        crate::tests::polled(&mut self.rt);
        self.rt.update_if(|s, _| {
            s.draft_mut(&launcher).edit.insert("hi");
            s.composer_send(&launcher);
            crate::launch_claim_tests::no_saved_picks(s, "claude");
            true
        });
        self.run();
        self.tap("tool-strip-notes");
    }

    /// Picks the other agent and sends it a message, so the conversation goes on in a new chat.
    fn switches_to(&mut self, agent: &str) {
        let from = self.started.last().expect("a chat").clone();
        let host = Host::Chat(from.clone());
        self.rt.update_if(|s, tx| {
            s.composer_switch(&host, ui::composer::agent_menu::SwitchAct::Agent(agent.into()), tx);
            true
        });
        self.run();
        self.tap(&format!("composer-chat-{from}-field"));
        self.type_text("carry on");
        self.tap(&format!("composer-chat-{from}-field"));
        press(&mut self.rt, Key::Enter, Mods::default());
        self.run();
    }

    fn writes_note(&mut self, text: &str) {
        let chat = self.rt.state.notes_chat().expect("a chat beside the panel");
        self.tap(&format!("note-quick-add-{chat}"));
        self.type_text(text);
        press(&mut self.rt, Key::Enter, Mods::default());
        self.run();
    }

    /// The id of the note that reads `text`, from the records the host keeps.
    fn id_of(&self, text: &str) -> String {
        let notes = self.records.values().flat_map(|record| record["notes"].as_array().into_iter().flatten());
        let found: Vec<&Value> = notes.filter(|note| note["comment"] == text).collect();
        assert_eq!(found.len(), 1, "{text:?} is saved once");
        found[0]["id"].as_str().expect("an id").to_owned()
    }

    /// Presses the button `label` on the note that reads `text`.
    fn presses(&mut self, text: &str, label: &str) {
        let card = format!("note-card-{}", self.id_of(text));
        let elements = self.rt.elements();
        let found = elements.iter().find(|e| e.key.as_deref() == Some(card.as_str()) && !e.exiting);
        let path = found.unwrap_or_else(|| panic!("no card of {text:?}")).path.clone();
        let button = elements.iter().find(|e| e.path.starts_with(&path) && e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
        let (x, y) = (button.rect[0] + button.rect[2] / 2.0, button.rect[1] + button.rect[3] / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.run();
    }

    /// What the notes on screen read, top first.
    fn notes(&self) -> Vec<String> {
        let elements = self.rt.elements();
        let mut cards: Vec<_> = elements.iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("note-card-")) && !e.exiting).collect();
        cards.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        let said: BTreeSet<String> = self.records.keys().flat_map(|chat| self.record(chat)).collect();
        let words = |path: &_| elements.iter().filter(|e| e.path.starts_with(path)).filter_map(|e| e.text.clone()).find(|text| said.contains(text));
        cards.into_iter().map(|card| words(&card.path).unwrap_or_else(|| "a note that is not saved".into())).collect()
    }

    fn record(&self, chat: &str) -> Vec<String> {
        let notes = self.records.get(chat).and_then(|r| r["notes"].as_array().cloned()).unwrap_or_default();
        notes.iter().map(|note| note["comment"].as_str().unwrap_or_default().to_owned()).collect()
    }

    /// The host's chat list, each chat with the one it continues.
    fn lists(&mut self, chats: &[(&str, Option<&str>)]) {
        let row = |(n, (id, from)): (usize, &(&str, Option<&str>))| json!({
            "sessionId": id, "projectId": "p-a", "title": id, "agentId": "claude", "createdAt": n + 1, "lastActivityAt": n + 1,
            "status": "closed", "messageCount": 2, "toolCount": 0, "lastSeq": 2, "continuedFrom": from,
        });
        let rows: Vec<Value> = chats.iter().enumerate().map(row).collect();
        self.rt.update_if(|s, _| {
            s.chats_listed(Ok(Some(json!(rows))));
            true
        });
    }

    /// Opens a listed chat in a tab, with the Notes panel beside it.
    fn opens(&mut self, chat: &str) {
        self.rt.update_if(|s, _| {
            s.install_new_chat(chat, "agent-1");
            s.session.workspace.step(model::workspace::Event::AddAgentChatTab(chat.into(), None));
            true
        });
        self.run();
        if !crate::tests::present(&self.rt, &format!("notes-panel-{chat}")) {
            self.tap("tool-strip-notes");
        }
    }
}

fn note(chat: &str, id: &str, text: &str, at: u32) -> Value {
    json!({ "id": id, "chatId": chat, "kind": "freeform", "color": "neutral", "comment": text, "createdAt": at, "updatedAt": at })
}

fn record(notes: &[Value]) -> Value {
    json!({ "version": 1, "notes": notes })
}

/// The user writes a note, asks another agent, and still has the note. The newest stays on top, and each is saved once.
#[test]
fn notes_stay_through_every_agent_switch() {
    for quick in [false, true] {
        let mut app = App::new();
        app.starts_chat(quick);
        let shows = |app: &mut App, chat: &str| {
            if quick {
                app.rt.update_if(|s, _| {
                    s.new_chat.quick = Some(QuickView::Chat(chat.into()));
                    true
                });
                app.run();
            }
        };
        app.writes_note("first");
        app.writes_note("second");
        app.switches_to("gemini");
        shows(&mut app, "two");
        assert_eq!(app.rt.state.notes_chat().as_deref(), Some("two"), "quick {quick}");
        assert_eq!(app.notes(), ["second", "first"], "quick {quick}: after one switch");
        app.writes_note("third");
        assert_eq!(app.notes(), ["third", "second", "first"], "quick {quick}");
        app.switches_to("claude");
        shows(&mut app, "three");
        assert_eq!(app.rt.state.notes_chat().as_deref(), Some("three"), "quick {quick}");
        app.writes_note("fourth");
        assert_eq!(app.notes(), ["fourth", "third", "second", "first"], "quick {quick}: after two switches");
        let saved = ["one", "two", "three"].map(|chat| app.record(chat));
        assert_eq!(saved, [vec!["second", "first"], vec!["third"], vec!["fourth"]], "quick {quick}: nothing is copied");
    }
}

/// One conversation of two chats, switched in another window, and one chat that has nothing to do with it.
fn switched_elsewhere() -> App {
    let records = [
        ("one", record(&[note("one", "n2", "second", 2), note("one", "n1", "first", 1)])),
        ("two", record(&[note("two", "n3", "third", 3)])),
        ("apart", record(&[note("apart", "n4", "somewhere else", 4)])),
    ];
    let mut app = App::with(records.map(|(chat, notes)| (chat.to_owned(), notes)).into());
    app.lists(&[("one", None), ("two", Some("one")), ("apart", None)]);
    app
}

/// Notes that seemed lost since an earlier switch are back, also when this window never saw the switch.
#[test]
fn a_chat_switched_in_another_window_shows_all_its_notes() {
    let mut app = switched_elsewhere();
    let before = app.records.clone();
    app.opens("two");
    assert_eq!(app.notes(), ["third", "second", "first"]);
    app.opens("apart");
    assert_eq!(app.notes(), ["somewhere else"], "another chat shows only its own");
    assert_eq!(app.records, before, "looking at notes changes none");
}

/// A note from before the switch can still be changed, deleted and brought back, and no other note moves.
#[test]
fn a_note_from_before_the_switch_is_edited_and_deleted() {
    let mut app = switched_elsewhere();
    app.opens("two");
    app.presses("second", "Edit note");
    app.tap("note-edit-n2");
    press(&mut app.rt, Key::End, Mods::default());
    app.type_text(" thoughts");
    app.presses("second", "Save");
    assert_eq!(app.notes(), ["third", "second thoughts", "first"]);
    app.presses("first", "Delete note");
    assert_eq!(app.notes(), ["third", "second thoughts"]);
    assert_eq!((app.record("one"), app.record("two")), (vec!["second thoughts".to_owned()], vec!["third".to_owned()]));

    let toast = *app.rt.state.session.chat.notes.deleted.keys().next().expect("an Undo");
    app.rt.update_if(|s, _| {
        s.run_note_undo(toast);
        true
    });
    app.run();
    assert_eq!(app.notes(), ["third", "second thoughts", "first"]);
    assert_eq!(app.record("one"), ["second thoughts", "first"]);

    // The last note of the ended chat goes too.
    app.presses("first", "Delete note");
    app.presses("second thoughts", "Delete note");
    assert_eq!(app.notes(), ["third"]);
    assert!(app.record("one").is_empty());
    assert_eq!(app.record("apart"), ["somewhere else"]);
}

/// An older window still shows the ended chat and writes notes there. A change made here must not wipe them.
#[test]
fn a_change_here_keeps_what_another_window_did_to_the_ended_chat() {
    let mut app = switched_elsewhere();
    app.opens("two");
    let theirs = record(&[note("one", "n5", "from the old window", 5), note("one", "n1", "first", 1)]);
    app.records.insert("one".into(), theirs);
    app.presses("first", "Edit note");
    app.tap("note-edit-n1");
    press(&mut app.rt, Key::End, Mods::default());
    app.type_text(" of all");
    app.presses("first", "Save");
    assert_eq!(app.record("one"), ["from the old window", "first of all"], "theirs is kept, and what they deleted stays deleted");
    assert_eq!(app.notes(), ["third", "from the old window", "first of all"]);
}

/// The host lost the ended chat's record. The next change writes back what this window still shows.
#[test]
fn a_record_the_host_lost_takes_no_note_from_the_screen() {
    let mut app = switched_elsewhere();
    app.opens("two");
    let card = format!("note-card-{}", app.id_of("first"));
    app.records.remove("one");
    app.rt.update_if(|s, _| {
        s.note_delete("two", "n1");
        true
    });
    app.run();
    assert_eq!(app.notes(), ["third", "second"]);
    assert_eq!(app.record("one"), ["second"]);
    assert!(!crate::tests::present(&app.rt, &card));
}

/// The host can't be read or the link breaks just when a note from before the switch changes.
#[test]
fn a_failed_read_before_a_change_overwrites_nothing() {
    let mut app = switched_elsewhere();
    app.opens("two");
    let theirs = [note("one", "n5", "from the old window", 5), note("one", "n2", "second", 2), note("one", "n1", "first", 1)];
    app.records.insert("one".into(), record(&theirs));
    let before = app.records.clone();
    app.fails = Some(WsRequestType::StoreRead);
    app.presses("first", "Delete note");
    assert_eq!(app.records, before);
    assert!(app.rt.state.toasts.visible().iter().any(|t| t.title == "Failed to save notes"), "the user is told");
    app.presses("second", "Delete note");
    assert_eq!(app.record("one"), ["from the old window"], "the next change saves both");

    // The link breaks while the record is read: it's read again on the next one.
    let mut app = switched_elsewhere();
    app.opens("two");
    let card = app.id_of("first");
    let out = app.rt.state.saves_out();
    app.rt.update_if(|s, _| {
        s.note_delete("two", &card);
        true
    });
    let mut pending = app.rt.state.session.sync.pending.iter();
    let read = pending.find_map(|(call, p)| matches!(p, crate::sync::Pending::ReadNotes(_)).then_some(*call)).expect("a read");
    assert_eq!(app.rt.state.saves_out(), out + 1, "quitting waits for the change");
    app.answered.insert(read);
    app.rt.update_if(|s, _| {
        s.apply(Output::Reply { call: read, result: Err(WsError { code: "closed".into(), message: String::new(), details: None }) });
        true
    });
    app.run();
    assert_eq!(app.record("one"), ["second"]);
}

/// A note whose save failed is not on the host. It must not count as deleted there after the switch.
#[test]
fn a_note_that_could_not_be_saved_survives_the_switch() {
    let mut app = App::new();
    app.starts_chat(false);
    app.writes_note("saved");
    app.fails = Some(WsRequestType::StoreWrite);
    app.writes_note("not saved");
    assert_eq!(app.record("one"), ["saved"]);
    app.switches_to("gemini");
    app.presses("saved", "Delete note");
    assert_eq!(app.record("one"), ["not saved"]);
    assert_eq!(app.notes(), ["not saved"]);
}

/// The switch fails: the user stays in the chat, and so do the notes.
#[test]
fn a_failed_switch_leaves_the_notes_where_they_are() {
    let mut app = App::new();
    app.starts_chat(false);
    app.writes_note("first");
    let host = Host::Chat("one".into());
    app.rt.update_if(|s, tx| {
        s.composer_switch(&host, ui::composer::agent_menu::SwitchAct::Agent("gemini".into()), tx);
        true
    });
    app.run();
    app.tap("composer-chat-one-field");
    app.type_text("carry on");
    press(&mut app.rt, Key::Enter, Mods::default());
    crate::tests::polled(&mut app.rt);
    let create = |c: &Command| match c {
        Command::Call { call, kind: WsRequestType::CreateSession, .. } if !app.answered.contains(call) => Some(*call),
        _ => None,
    };
    let call = app.rt.state.session.sync.sent.iter().find_map(create).expect("the new chat is asked for");
    app.answered.insert(call);
    app.rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Err(WsError { code: "ACP".into(), message: "no".into(), details: None }) });
        true
    });
    app.run();
    assert_eq!(app.rt.state.notes_chat().as_deref(), Some("one"));
    assert_eq!(app.notes(), ["first"]);
    app.writes_note("second");
    assert_eq!(app.record("one"), ["second", "first"]);
}

/// An excerpt leads back to its message, which the new chat shows as a copy. "hi" is too short to be found by its words.
#[test]
fn an_excerpt_from_before_the_switches_still_leads_to_its_message() {
    let mut app = App::new();
    app.starts_chat(false);
    app.rt.update_if(|s, _| {
        let id = s.session.chat.acp.messages["one"][0].id.clone();
        let source = ui::chat::SelectionSource { message_id: id, sender: "user".into(), label: "You".into(), turn_id: None };
        s.save_message_note("one", "hi", false, Some(&source));
        true
    });
    app.run();
    let before = app.records.clone();
    app.switches_to("gemini");
    app.switches_to("claude");
    let id = before["one"]["notes"][0]["id"].as_str().expect("an id").to_owned();
    assert!(crate::tests::present(&app.rt, &format!("note-rail-dot-{id}")), "the chat marks where it is");
    app.tap(&format!("note-excerpt-{id}"));
    let copy = app.rt.state.session.chat.acp.messages["three"][0].id.clone();
    assert_eq!(app.rt.state.session.chat.notes.flash.as_ref().map(|(message, _)| message), Some(&copy));
    assert_eq!(app.records["one"], before["one"], "the note keeps the message its own chat has");
}

/// A note from before the switch goes into the next message like any other.
#[test]
fn a_note_from_before_the_switch_can_be_mentioned() {
    let mut app = App::new();
    app.starts_chat(false);
    app.writes_note("remember the milk");
    app.switches_to("gemini");
    app.presses("remember the milk", "Mention in the composer");
    press(&mut app.rt, Key::Enter, Mods::default());
    app.run();
    let sent = app.rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.to_string()),
        _ => None,
    });
    let sent = sent.expect("a message");
    assert!(sent.contains("\"two\"") && sent.contains("remember the milk"), "{sent}");
}

/// Another window adds a note in the very moment this one saves. Both stay, for the chat on screen and for the ended one.
#[test]
fn two_windows_that_save_at_once_keep_both_notes() {
    let mut app = switched_elsewhere();
    app.opens("two");
    app.meanwhile.push(("two".into(), record(&[note("two", "t1", "theirs", 7), note("two", "n3", "third", 3)])));
    app.writes_note("mine");
    assert_eq!(app.record("two"), ["theirs", "mine", "third"]);
    assert_eq!(app.notes(), ["theirs", "mine", "third", "second", "first"]);

    app.meanwhile.push(("one".into(), record(&[note("one", "t2", "theirs too", 8), note("one", "n2", "second", 2), note("one", "n1", "first", 1)])));
    app.presses("first", "Delete note");
    assert_eq!(app.record("one"), ["theirs too", "second"], "what was deleted here stays deleted");
    assert_eq!(app.refused, 2);
}

/// The other window saves before each try. This one gives up, says so, and keeps the note for the next save.
#[test]
fn a_note_that_never_gets_through_stays_on_screen() {
    let mut app = switched_elsewhere();
    app.opens("two");
    for n in 10..30 {
        app.meanwhile.push(("two".into(), record(&[note("two", &format!("t{n}"), &format!("theirs {n}"), n), note("two", "n3", "third", 3)])));
    }
    app.writes_note("mine");
    assert!((2..=5).contains(&app.refused), "a few tries: {}", app.refused);
    assert!(app.rt.state.toasts.visible().iter().any(|t| t.title == "Failed to save notes"));
    let shown: Vec<String> = app.rt.state.notes_of("two").iter().map(|n| n.comment.clone()).collect();
    assert!(shown.contains(&"mine".to_owned()), "{shown:?}");
    app.meanwhile.clear();
    let (theirs, refused) = (app.record("two")[0].clone(), app.refused);
    app.writes_note("more");
    assert_eq!(app.refused, refused, "the next save reads first");
    let saved = app.record("two");
    for text in ["more", "mine", "third", theirs.as_str()] {
        assert!(saved.contains(&text.to_owned()), "{text}: {saved:?}");
    }
}

/// Two notes in a row: the second waits for the first one's answer, so this window is never in its own way.
#[test]
fn notes_written_in_a_row_do_not_collide_with_each_other() {
    let mut app = switched_elsewhere();
    app.opens("two");
    app.rt.update_if(|s, _| {
        for text in ["a", "b", "c"] {
            s.session.chat.notes.draft_mut("two").insert(text);
            s.submit_note("two");
        }
        true
    });
    app.run();
    assert_eq!((app.record("two"), app.refused), (["c", "b", "a", "third"].map(str::to_owned).to_vec(), 0));
}

/// A host from before this takes every write, as it always did.
#[test]
fn an_older_host_still_saves_notes() {
    let mut app = switched_elsewhere();
    app.old_host = true;
    app.opens("two");
    app.writes_note("a");
    app.presses("first", "Delete note");
    assert_eq!((app.record("two"), app.record("one")), (vec!["a".to_owned(), "third".to_owned()], vec!["second".to_owned()]));
}

fn said(id: &str, text: &str, seq: u32) -> Value {
    json!({ "id": id, "role": "user", "streaming": false, "timestamp": seq, "seq": seq, "blocks": [{ "type": "text", "text": text }] })
}

/// The excerpt's message is further up than what is loaded, and the chat that goes on has one with the same id. The jump must
/// load on until the copy comes.
#[test]
fn an_excerpt_leads_to_its_message_once_that_is_loaded() {
    let mut app = switched_elsewhere();
    let excerpt = json!({ "id": "e1", "chatId": "one", "kind": "excerpt", "color": "amber", "comment": "", "excerpt": "hi", "sourceMessageId": "m1", "createdAt": 1, "updatedAt": 1 });
    app.records.insert("one".into(), record(&[excerpt]));
    app.opens("two");
    for (chat, text) in [("one", "hi"), ("two", "something else")] {
        app.histories.insert(chat.into(), json!({ "metadata": { "id": chat, "lastSeq": 1 }, "messages": [said("m1", text, 1)], "toolCalls": [] }));
    }
    app.rt.update_if(|s, _| {
        let acp = &mut s.session.chat.acp;
        acp.messages.insert("two".into(), vec![serde_json::from_value(said("m1", "something else", 1)).expect("a message")]);
        acp.agent_switches.insert("two".into(), vec![json!({ "id": "switch-splice:one:switch:seq-2", "seq": 0, "newSessionId": "two" })]);
        true
    });
    app.run();
    assert!(!crate::tests::present(&app.rt, "note-rail-dot-e1"), "the other message is not its source");
    app.tap("note-excerpt-e1");
    let flash = app.rt.state.session.chat.notes.flash.clone();
    assert_eq!(flash.map(|(message, _)| message).as_deref(), Some("switch-splice:one:m1"));
}
