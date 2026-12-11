//! The thread-notes record read, wired: a failed read is not latched for the session; a send,
//! a mutation or reopening the chat reads it again, as React's `hydrateThreadNotes` does.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};

const CHAT: &str = "chat-1";

fn note_reads(rt: &Runtime<State>) -> Vec<u64> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind, payload, .. }
                if *kind == WsRequestType::StoreRead
                    && payload["key"].as_str().is_some_and(|k| k.ends_with(&format!("thread-notes/{CHAT}"))) =>
            {
                Some(*call)
            }
            _ => None,
        })
        .collect()
}

fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: result.map(Some) });
        true
    });
    settle(rt);
}

/// One app poll's notes step (the test runtime does not run `poll`).
fn tick(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.notes_tick();
        true
    });
    settle(rt);
}

fn failed() -> WsError {
    WsError { code: "STORE".into(), message: "read failed".into(), details: None }
}

fn record() -> Value {
    json!({ "revision": 1, "value": { "version": 1, "notes": [
        { "id": "n1", "chatId": CHAT, "kind": "freeform", "color": "amber", "comment": "keep me", "createdAt": 1, "updatedAt": 1 }
    ] } })
}

/// The chat open, its first note read failed.
fn unreadable() -> Runtime<State> {
    let mut rt = claude_chat();
    tick(&mut rt);
    let reads = note_reads(&rt);
    assert_eq!(reads.len(), 1, "opening the chat reads its notes once");
    reply(&mut rt, reads[0], Err(failed()));
    assert!(rt.state.chat.notes.is_unreadable(CHAT));
    tick(&mut rt);
    tick(&mut rt);
    assert_eq!(note_reads(&rt).len(), 1, "the open chat does not re-read every poll");
    rt
}

#[test]
fn a_send_with_note_pills_reads_an_unreadable_record_again() {
    let mut rt = unreadable();
    let pill = ui::composer::doc::note_token("Keep", "n1");
    // React sends on (its pill finds no note); the record is read again for the next send.
    let ready = rt.state.notes_ready_for(CHAT, &pill);
    assert!(ready, "the send is not blocked, as in React");
    let reads = note_reads(&rt);
    assert_eq!(reads.len(), 2, "the failed read is retried");
    assert!(!rt.state.chat.notes.is_unreadable(CHAT));
    reply(&mut rt, reads[1], Ok(record()));
    assert_eq!(rt.state.notes_of(CHAT).iter().map(|n| n.comment.as_str()).collect::<Vec<_>>(), ["keep me"]);
    assert!(rt.state.notes_ready_for(CHAT, &pill), "the read record resolves the pill");
    let wire = ui::composer::send::resolve_note_contexts(&pill, rt.state.notes_of(CHAT));
    assert_eq!(wire.len(), 1, "the note's envelope goes out");
    assert_eq!(note_reads(&rt).len(), 2, "a read record is not read again");
}

#[test]
fn reopening_the_chat_reads_an_unreadable_record_again() {
    let mut rt = unreadable();
    rt.update_if(|s, _| {
        s.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    tick(&mut rt);
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT));
    assert_eq!(note_reads(&rt).len(), 1, "a hidden chat is not read");
    let tab = rt.state.workspace.tree().active_pane_id.clone();
    let chat_tab = model::workspace::find_leaf(rt.state.workspace.root(), &tab)
        .and_then(|leaf| {
            leaf.tabs.iter().find_map(|t| match t {
                model::workspace::Tab::AgentChat { session_id, .. } if session_id == CHAT => Some(t.id().to_owned()),
                _ => None,
            })
        })
        .expect("chat-1's tab");
    rt.update_if(move |s, _| {
        s.workspace.step(model::workspace::Event::SetActiveTab(tab, chat_tab));
        true
    });
    tick(&mut rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT));
    let reads = note_reads(&rt);
    assert_eq!(reads.len(), 2, "opening the chat again retries its failed read");
    reply(&mut rt, reads[1], Ok(record()));
    assert!(!rt.state.chat.notes.is_unreadable(CHAT));
    assert_eq!(rt.state.notes_of(CHAT).len(), 1);
}

#[test]
fn a_saved_excerpt_marks_its_source_row() {
    use model::notes::{NoteColor, NoteKind, ThreadNote};
    let mut s = crate::tests::loaded();
    let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0,
        "blocks": [{ "type": "text", "text": "keep this" }] });
    s.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).expect("a message")]);
    s.chat.notes.by_chat.insert(
        CHAT.into(),
        vec![ThreadNote {
            id: "n1".into(),
            chat_id: CHAT.into(),
            kind: NoteKind::Excerpt,
            color: NoteColor::Amber,
            excerpt: Some("keep this".into()),
            source_message_id: Some("m1".into()),
            comment: String::new(),
            ..ThreadNote::default()
        }],
    );
    let lenses = crate::chat_view::lenses();
    assert_eq!((lenses.note_mark)(&s, CHAT, "msg-m1"), Some(NoteColor::Amber), "the note's row is tinted");
    assert_eq!((lenses.note_mark)(&s, CHAT, "msg-m2"), None, "another row keeps the plain background");
}

#[test]
fn a_refused_save_is_not_reported_written_so_select_mode_stays() {
    let mut rt = unreadable();
    // A reply on screen, so the transcript is laid out under the held selection.
    rt.update_if(|s, _| {
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "keep this" }] });
        s.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.chat.loaded.insert(CHAT.into());
        true
    });
    settle(&mut rt);
    let hold = |rt: &mut Runtime<State>| {
        rt.update_if(|s, _| {
            let context = ui::composer::Context { text: "keep".into(), language: None };
            s.transcript_selected(CHAT, Some(ui::chat::Selected { context, dragging: false, source: None }));
            true
        });
        settle(rt);
    };
    hold(&mut rt);
    assert!(!rt.update_if(|s, tx| s.save_selection_note_written(tx)), "the unreadable record refused it");
    assert!(rt.state.notes_of(CHAT).is_empty());
    assert!(rt.state.chat.selection.held.is_some(), "a refused write keeps the selection");
    assert!(rt.update_if(|s, tx| s.save_selection_note(tx)), "the shortcut still counts as handled");
}
