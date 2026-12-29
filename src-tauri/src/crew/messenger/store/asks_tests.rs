#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What was asked is told once, and each message of it says so when it is over,
//! whatever was on its way meanwhile.

use super::super::super::link::plain;
use super::super::super::MessageRef;
use super::super::{Parcel, PressFor, WAITS_FOR_MS};
use super::*;

const NOW: i64 = 1_800_000_000_000;

fn store() -> (MessengerStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (MessengerStore::open(dir.path()).unwrap(), dir)
}

fn ask() -> Ask {
    let press = PressFor::Request {
        request_id: "r-1".to_string(),
        option_id: "yes".to_string(),
    };
    Ask {
        id: "r-1".to_string(),
        asks: Asks::Request,
        out: plain("Send it?"),
        answers: vec![("Send".to_string(), press)],
        opens: None,
        to: Some("mia".to_string()),
        turn_id: None,
    }
}

fn message() -> MessageRef {
    MessageRef("77".to_string())
}

fn next(store: &MessengerStore) -> Option<Parcel> {
    store.next_out(NOW).unwrap().map(|next| next.parcel)
}

/// The change of all that asked it.
fn becomes(words: &str) -> Option<Parcel> {
    Some(Parcel::ChangeAbout("r-1".to_string(), plain(words)))
}

/// Notes the next one as sent.
fn goes(store: &MessengerStore, message: Option<&MessageRef>) {
    let next = store.next_out(NOW).unwrap().unwrap();
    store.sent(&next.id, message, NOW).unwrap();
}

#[test]
fn it_is_told_once_and_not_at_all_when_it_is_over_before() {
    let (store, _dir) = store();
    assert!(store.ask(&ask(), NOW).unwrap());
    assert!(!store.ask(&ask(), NOW).unwrap());
    assert_eq!(store.open_asks().unwrap().len(), 1);
    store.ask_is_over("r-1", &plain("Not sent"), NOW).unwrap();
    assert_eq!(next(&store), becomes("Not sent"), "of no message");
    goes(&store, None);
    assert!(store.open_asks().unwrap().is_empty());
    assert!(!store.ask(&ask(), NOW).unwrap(), "nor later");
    assert_eq!(next(&store), None);
}

#[test]
fn a_message_that_was_on_its_way_is_changed_too() {
    let (store, _dir) = store();
    store.ask(&ask(), NOW).unwrap();
    let on_its_way = store.next_out(NOW).unwrap().unwrap();
    store.ask_is_over("r-1", &plain("Not sent"), NOW).unwrap();
    store
        .sent(&on_its_way.id, Some(&message()), NOW + 5)
        .unwrap();
    assert_eq!(store.arrived_at("r-1").unwrap(), Some(NOW + 5));
    let change = store.next_out(NOW).unwrap().unwrap();
    assert_eq!(Some(change.parcel), becomes("Not sent"));
    assert_eq!(change.about, About::default(), "nothing holds it back");
    assert_eq!(store.shown_for("r-1").unwrap(), [message()]);
    goes(&store, None);
    store.ask_is_over("r-1", &plain("Again"), NOW).unwrap();
    assert_eq!(next(&store), None, "it is over once");
    let about = store.about(&message()).unwrap().unwrap();
    assert_eq!(about.to.as_deref(), Some("mia"));
}

#[test]
fn a_press_on_a_message_that_was_not_changed_changes_it() {
    let (store, _dir) = store();
    store.ask(&ask(), NOW).unwrap();
    goes(&store, Some(&message()));
    let presses = |now: i64| {
        let otherwise = plain("Over");
        store.say_over_again("r-1", &message(), &otherwise, now)
    };
    presses(NOW).unwrap();
    assert_eq!(next(&store), None, "it still waits");

    store.ask_is_over("r-1", &plain("Not sent"), NOW).unwrap();
    let late = NOW + WAITS_FOR_MS + 1;
    store.tidy(late).unwrap();
    assert_eq!(next(&store), None, "that was given up");
    presses(late).unwrap();
    let change = Parcel::Change(message(), plain("Over"));
    assert_eq!(next(&store), Some(change), "nobody knows the text any more");
    goes(&store, None);
    presses(late).unwrap();
    assert_eq!(next(&store), None, "once is enough");
}
