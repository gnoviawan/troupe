//! A note leaves Memory on one press, and its notice brings it back.

use serde_json::{Value, json};

use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::rooms::NOT_ANSWERED;
use crate::crew_about_tests::about;
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;

const ADD: &str = "crew_member_memory_add";
const REMOVE: &str = "crew_member_memory_remove";
const READ: &str = "crew_member_memory";
const TITLE: &str = "Removed from what Mia remembers";

fn notes(of: &[(&str, &str)]) -> Value {
    let notes: Vec<Value> = of.iter().map(|(id, text)| json!({"id": id, "text": text})).collect();
    json!({"notes": notes, "file": "MEMORY.md", "truncated": false})
}

/// Mia's Memory, with these notes in it.
fn memory(of: &[(&str, &str)]) -> State {
    let mut s = about();
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    answer(&mut s, READ, Ok(notes(of)));
    s
}

fn two() -> State {
    memory(&[("a", "Likes concise replies"), ("b", "Never promise a date")])
}

/// The notice that says a note went: its number, the words on it, and whether it has an Undo.
fn notice(s: &State) -> Option<(u64, String, bool)> {
    let toast = s.toasts.visible().iter().rev().find(|t| t.title == TITLE)?;
    Some((toast.id, toast.description.clone().unwrap_or_default(), toast.action.as_deref() == Some("Undo")))
}

fn undo(s: &mut State) {
    let (toast, _, offered) = notice(s).expect("a notice");
    assert!(offered, "the notice has a way back");
    s.run_memory_undo(toast);
}

/// Presses "Try again" on the notice that says why it did not work.
fn again(s: &mut State, why: &str) {
    let failed = s.toasts.visible().last().expect("a notice");
    assert_eq!((failed.title.as_str(), failed.description.as_deref()), ("Could not put it back", Some(why)));
    assert_eq!(failed.action.as_deref(), Some("Try again"));
    let toast = failed.id;
    s.run_memory_undo(toast);
}

/// The words and the command id of each add on the wire.
fn added(s: &State) -> Vec<(Value, String)> {
    calls(s, ADD).into_iter().map(|(_, payload, id)| (payload, id.expect("a write has a command id"))).collect()
}

#[test]
fn a_removed_note_comes_back_in_the_same_words() {
    let mut s = two();
    s.crew_ui.memory.add = rune::TextEdit::new("Half a thought");
    s.remove_about_memory("mia", "a");
    assert!(notice(&s).is_none(), "nothing is said before the host did it");
    answer(&mut s, REMOVE, Ok(notes(&[("b", "Never promise a date")])));
    let (toast, words, _) = notice(&s).expect("a notice");
    assert_eq!(words, "Likes concise replies");

    undo(&mut s);
    assert_eq!(added(&s)[0].0, json!({"memberId": "mia", "text": "Likes concise replies"}));
    assert!(!s.toasts.contains(toast));
    s.run_memory_undo(toast);
    assert_eq!(added(&s).len(), 1, "a second press adds it once");

    let reads = calls(&s, READ).len();
    answer(&mut s, ADD, Ok(notes(&[("b", "Never promise a date"), ("c", "Likes concise replies")])));
    s.crew_about_tick(None);
    assert_eq!(calls(&s, READ).len(), reads + 1, "the list is read again, with the note in it");
    assert_eq!(s.crew_ui.memory.add.text, "Half a thought", "what is typed is another note");
}

#[test]
fn an_undo_the_host_did_not_take_is_offered_again() {
    let mut s = two();
    s.remove_about_memory("mia", "a");
    answer(&mut s, REMOVE, Ok(notes(&[("b", "Never promise a date")])));

    undo(&mut s);
    answer(&mut s, ADD, Err((CLOSED, "the link closed")));
    assert!(notice(&s).is_none(), "one notice says that it failed and offers it again");
    again(&mut s, NOT_ANSWERED);
    let sent = added(&s);
    assert_eq!(sent[0], sent[1], "it may have landed, so it is the same command");

    answer(&mut s, ADD, Err(("CREW_MEMORY_WRITE", "The disk is full.")));
    again(&mut s, "The disk is full.");
    let sent = added(&s);
    assert_eq!(sent[2].0, sent[1].0);
    assert_ne!(sent[2].1, sent[1].1, "a refused command is over");
}

#[test]
fn only_a_note_that_went_is_offered_back() {
    let mut s = two();
    s.remove_about_memory("mia", "a");
    answer(&mut s, REMOVE, Err(("CREW_MEMORY_WRITE", "The disk is full.")));
    assert!(notice(&s).is_none(), "the host kept it");

    // The answer is lost with the link, and the next list tells.
    for (after, gone) in [(vec![("a", "Likes concise replies")], false), (vec![], true)] {
        let mut s = memory(&[("a", "Likes concise replies")]);
        s.remove_about_memory("mia", "a");
        answer(&mut s, REMOVE, Err((CLOSED, "the link closed")));
        assert!(notice(&s).is_none(), "nobody knows yet");
        answer(&mut s, READ, Ok(notes(&after)));
        assert_eq!(notice(&s).is_some(), gone);
    }
}

#[test]
fn a_note_a_group_keeps_to_itself_does_not_come_back_as_the_persons_own() {
    let kept = |change: Option<&str>| {
        let mut s = memory(&[]);
        s.crew_ui.memory.stale = true;
        s.crew_about_tick(None);
        let note = json!({"id": "a", "text": "The board meets on Monday", "onlyIn": ["board"]});
        answer(&mut s, READ, Ok(json!({"notes": [note], "file": "MEMORY.md", "truncated": false})));
        s.remove_about_memory("mia", "a");
        let Some(change) = change else {
            answer(&mut s, REMOVE, Err((CLOSED, "the link closed")));
            answer(&mut s, READ, Ok(notes(&[])));
            return s;
        };
        let mut left = notes(&[]);
        left["changeId"] = json!(change);
        answer(&mut s, REMOVE, Ok(left));
        s
    };
    let (_, words, offered) = notice(&kept(None)).expect("it still says what went");
    assert!(!offered && words == "The board meets on Monday");

    // The change knows which group it was of.
    let mut s = kept(Some("c7"));
    undo(&mut s);
    assert!(added(&s).is_empty());
    assert_eq!(calls(&s, "crew_remembered_set")[0].1, json!({"changeId": "c7", "undone": true}));
}

#[test]
fn a_line_the_host_would_not_take_back_has_no_undo() {
    let long = "n".repeat(501);
    let mut s = memory(&[("a", &long)]);
    s.remove_about_memory("mia", "a");
    answer(&mut s, REMOVE, Ok(notes(&[])));
    let (_, words, offered) = notice(&s).expect("it still says what went");
    assert!(!offered);
    assert!(words.ends_with('…') && words.chars().count() == 81, "the notice shows its start");
}
