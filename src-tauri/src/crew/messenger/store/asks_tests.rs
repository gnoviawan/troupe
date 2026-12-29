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

/// What it says in the end, with the name still over it.
fn end() -> Out {
    Out {
        who: Some("Mia".to_string().into()),
        ..plain("Not sent")
    }
}

fn next(store: &MessengerStore) -> Option<Parcel> {
    store.next_out().unwrap().map(|next| next.parcel)
}

#[test]
fn it_is_told_once_and_not_at_all_when_it_is_over_before() {
    let (store, _dir) = store();
    assert!(store.ask(&ask(), NOW).unwrap());
    assert!(!store.ask(&ask(), NOW).unwrap());
    assert_eq!(store.open_asks().unwrap().len(), 1);
    store.ask_is_over("r-1", &plain("Not sent"), NOW).unwrap();
    assert_eq!(next(&store), None);
    assert!(store.open_asks().unwrap().is_empty());
    assert!(!store.ask(&ask(), NOW).unwrap(), "nor later");
}

#[test]
fn a_message_that_was_on_its_way_says_the_end_when_it_arrives() {
    let (store, _dir) = store();
    store.ask(&ask(), NOW).unwrap();
    let on_its_way = store.next_out().unwrap().unwrap();
    store.ask_is_over("r-1", &end(), NOW).unwrap();
    store
        .sent(&on_its_way.id, Some(&message()), NOW + 5)
        .unwrap();
    assert_eq!(store.arrived_at("r-1").unwrap(), Some(NOW + 5));
    let change = store.next_out().unwrap().unwrap();
    assert_eq!(change.parcel, Parcel::Change(message(), end()));
    store.sent(&change.id, Some(&message()), NOW + 6).unwrap();
    let about = store.about(&message()).unwrap().unwrap();
    assert_eq!(about.to.as_deref(), Some("mia"));
    assert_eq!(next(&store), None, "it is changed once");
}

#[test]
fn a_message_that_becomes_one_without_a_name_is_for_nobody() {
    let (store, _dir) = store();
    store.ask(&ask(), NOW).unwrap();
    store.sent("ask:r-1", Some(&message()), NOW).unwrap();
    store.ask_is_over("r-1", &plain("Private"), NOW).unwrap();
    let change = store.next_out().unwrap().unwrap();
    store.sent(&change.id, Some(&message()), NOW).unwrap();
    let about = store.about(&message()).unwrap().unwrap();
    assert_eq!(about.to, None);
    assert_eq!(about.request_id.as_deref(), Some("r-1"));
}

#[test]
fn a_change_that_was_given_up_is_tried_again_at_a_press() {
    let (store, _dir) = store();
    store.ask(&ask(), NOW).unwrap();
    store.sent("ask:r-1", Some(&message()), NOW).unwrap();
    let not_over = store.say_over_again("r-1", &message(), &plain("Over"), NOW);
    not_over.unwrap();
    assert_eq!(next(&store), None, "it still waits");

    store.ask_is_over("r-1", &plain("Not sent"), NOW).unwrap();
    let late = NOW + WAITS_FOR_MS + 1;
    store.tidy(late).unwrap();
    assert_eq!(next(&store), None);
    store
        .say_over_again("r-1", &message(), &plain("Over"), late)
        .unwrap();
    let change = Parcel::Change(message(), plain("Over"));
    assert_eq!(next(&store), Some(change), "nobody knows the text any more");
}
