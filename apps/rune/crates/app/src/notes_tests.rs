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
        .session.sync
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
    assert!(rt.state.session.chat.notes.is_unreadable(CHAT));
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
    assert!(!rt.state.session.chat.notes.is_unreadable(CHAT));
    reply(&mut rt, reads[1], Ok(record()));
    assert_eq!(rt.state.notes_of(CHAT).iter().map(|n| n.comment.as_str()).collect::<Vec<_>>(), ["keep me"]);
    assert!(rt.state.notes_ready_for(CHAT, &pill), "the read record resolves the pill");
    let wire = ui::composer::send::resolve_note_contexts(&pill, &rt.state.notes_of(CHAT));
    assert_eq!(wire.len(), 1, "the note's envelope goes out");
    assert_eq!(note_reads(&rt).len(), 2, "a read record is not read again");
}

#[test]
fn reopening_the_chat_reads_an_unreadable_record_again() {
    let mut rt = unreadable();
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    tick(&mut rt);
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT));
    assert_eq!(note_reads(&rt).len(), 1, "a hidden chat is not read");
    let tab = rt.state.session.workspace.tree().active_pane_id.clone();
    let chat_tab = model::workspace::find_leaf(rt.state.session.workspace.root(), &tab)
        .and_then(|leaf| {
            leaf.tabs.iter().find_map(|t| match t {
                model::workspace::Tab::AgentChat { session_id, .. } if session_id == CHAT => Some(t.id().to_owned()),
                _ => None,
            })
        })
        .expect("chat-1's tab");
    rt.update_if(move |s, _| {
        s.session.workspace.step(model::workspace::Event::SetActiveTab(tab, chat_tab));
        true
    });
    tick(&mut rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT));
    let reads = note_reads(&rt);
    assert_eq!(reads.len(), 2, "opening the chat again retries its failed read");
    reply(&mut rt, reads[1], Ok(record()));
    assert!(!rt.state.session.chat.notes.is_unreadable(CHAT));
    assert_eq!(rt.state.notes_of(CHAT).len(), 1);
}

#[test]
fn a_saved_excerpt_marks_its_source_row() {
    use model::notes::{NoteColor, NoteKind, ThreadNote};
    let mut s = crate::tests::loaded();
    let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0,
        "blocks": [{ "type": "text", "text": "keep this" }] });
    s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).expect("a message")]);
    s.session.chat.notes.by_chat.insert(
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
    let marks = (crate::chat_view::lenses().note_marks)(&s, CHAT);
    assert_eq!(marks, std::collections::HashMap::from([("m1".to_owned(), NoteColor::Amber)]), "only the note's message is tinted");
}

#[test]
fn a_refused_save_is_not_reported_written_so_select_mode_stays() {
    let mut rt = unreadable();
    // A reply on screen, so the transcript is laid out under the held selection.
    rt.update_if(|s, _| {
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "keep this" }] });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.session.chat.loaded.insert(CHAT.into());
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
    assert!(rt.state.session.chat.selection.held.is_some(), "a refused write keeps the selection");
    assert!(rt.update_if(|s, tx| s.save_selection_note(tx)), "the shortcut still counts as handled");
}

/// The notes panel open on one note, its side panel `width` wide.
fn notes_panel(width: f64) -> Runtime<State> {
    use model::notes::{NoteColor, NoteKind, ThreadNote};
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.layout.status = model::shell_layout::Status::Ready;
    s.layout.record.side_panel_width = width;
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.update(|s, _| {
        s.install_new_chat(CHAT, "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        s.session.chat.notes.by_chat.insert(
            CHAT.into(),
            vec![ThreadNote {
                id: "n1".into(),
                chat_id: CHAT.into(),
                kind: NoteKind::Freeform,
                color: NoteColor::Amber,
                comment: "remember this".into(),
                source_author: Some("You".into()),
                created_at: crate::ids::now_ms(),
                ..ThreadNote::default()
            }],
        );
    });
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "tool-strip-notes");
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// React's `NoteCard`: the meta line lives in the card's footer and the actions are hover-gated
/// (`opacity-0 … group-hover/card:opacity-100`).
#[test]
fn a_note_cards_meta_sits_in_its_footer_and_its_actions_show_on_hover() {
    let mut rt = notes_panel(340.0);
    let footer = element(&rt, "note-footer-n1");
    rt.elements()
        .into_iter()
        .find(|e| e.path.starts_with(&footer.path) && e.text.as_deref() == Some("You"))
        .expect("the note's author sits in the footer");
    let body = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("remember this"))
        .expect("the note's text");
    assert!(footer.rect[1] > body.rect[1], "the footer comes after the note's text");
    // The side panel fades in as it mounts, and every opacity below it rides that fade: let
    // it land before reading the actions' opacity.
    for _ in 0..240 {
        let panel = element(&rt, "side-panel");
        if panel.opacity == 1.0 && !panel.moving {
            break;
        }
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(element(&rt, "side-panel").opacity, 1.0, "the side panel finished opening");
    assert_eq!(element(&rt, "note-actions-n1").opacity, 0.0, "the actions rest hidden");
    let body = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("remember this"))
        .expect("the note's text");
    rt.pointer_move(body.rect[0] + body.rect[2] / 2.0, body.rect[1] + body.rect[3] / 2.0);
    for _ in 0..6 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(element(&rt, "note-actions-n1").opacity, 1.0, "hovering the note's text shows them");
    let card = element(&rt, "note-card-n1");
    rt.pointer_move(card.rect[0] + card.rect[2] / 2.0, card.rect[1] + card.rect[3] + 40.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(element(&rt, "note-actions-n1").opacity, 0.0, "leaving the card hides them again");
}

/// React hides the meta line under 220 px (`@[220px]/notes:flex`); the actions stay.
#[test]
fn a_narrow_notes_panel_hides_the_meta_and_keeps_the_actions() {
    let rt = notes_panel(219.0);
    let card = element(&rt, "note-card-n1");
    let meta = rt.elements().into_iter().any(|e| {
        e.path.starts_with(&card.path) && matches!(e.text.as_deref(), Some("You" | "now"))
    });
    assert!(!meta, "the meta line hides on a narrow panel");
    assert!(crate::tests::present(&rt, "note-footer-n1"));
    assert!(crate::tests::present(&rt, "note-actions-n1"), "the actions stay");
}

#[test]
fn the_edit_field_asks_for_the_note_in_reacts_words() {
    use model::notes::NoteKind;
    // `NoteCard.tsx:222`: an excerpt's note and a free note ask differently.
    assert_eq!(crate::notes_view::edit_placeholder(NoteKind::Excerpt), "Add your note…");
    assert_eq!(crate::notes_view::edit_placeholder(NoteKind::Freeform), "Write a note…");
}

#[test]
fn a_press_on_a_link_in_a_note_on_screen_asks_first() {
    let mut rt = notes_panel(340.0);
    rt.update_if(|s, _| {
        s.session.chat.notes.by_chat.get_mut(CHAT).expect("a note")[0].comment = "see [the docs](https://example.com/docs)".into();
        true
    });
    rt.frame(0.1);
    crate::tests::tap(&mut rt, "https://example.com/docs");
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some("https://example.com/docs"));
}
