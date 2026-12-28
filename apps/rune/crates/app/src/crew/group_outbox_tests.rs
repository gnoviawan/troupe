use client::link::Status;
use model::crew::CrewPage;
use serde_json::{Value, json};

use super::*;
use crate::crew::group_files::tests::{given, host, open, picture, room, sheet, staged, took};
use crate::crew_routines_tests::{answer, calls};

const GROUP: &str = "shop-team";
const FILE: &str = "crew_group_file";
const SEND: &str = "crew_group_send";

/// [`open`], on a link that is up.
fn live() -> State {
    let mut s = open();
    s.session.status = Status::Live;
    s
}

fn received(s: &mut State, bytes: usize) {
    answer(s, FILE, Ok(json!({"received": bytes})));
}

/// Where each part began, and how many characters of base64 it had.
fn parts(s: &State) -> Vec<(u64, usize)> {
    let of = |(_, payload, _): (u64, Value, Option<String>)| {
        (payload["offset"].as_u64().expect("an offset"), payload["data"].as_str().expect("the data").len())
    };
    calls(s, FILE).into_iter().map(of).collect()
}

/// A picture of 1,200,000 bytes waits in the box.
fn with_a_big_picture() -> State {
    let mut s = live();
    let mut big = picture("big.png");
    big.bytes.resize(1_200_000, 7);
    big.size = big.bytes.len();
    s.attach_files(&host(), vec![big]);
    s
}

#[test]
fn a_big_file_goes_in_parts_one_after_the_other() {
    let mut s = with_a_big_picture();
    assert!(s.send_group_message(GROUP));
    assert_eq!(parts(&s), [(0, 699_048)], "the next one waits for the answer");
    received(&mut s, 524_286);
    received(&mut s, 1_048_572);
    assert_eq!(parts(&s), [(0, 699_048), (524_286, 699_048), (1_048_572, 201_904)]);
    assert!(calls(&s, FILE).iter().all(|(_, payload, _)| payload["size"] == json!(1_200_000)));
    let whole: String = calls(&s, FILE).iter().map(|(_, payload, _)| payload["data"].as_str().unwrap_or_default().to_owned()).collect();
    assert_eq!(ui::composer::base64_decode(&whole).map(|bytes| bytes.len()), Some(1_200_000));
    assert!(calls(&s, SEND).is_empty());

    answer(&mut s, FILE, Ok(json!({"received": 1_200_000, "file": {"id": "f"}})));
    assert_eq!(calls(&s, SEND).len(), 1);
}

#[test]
fn a_file_goes_on_from_where_the_computer_is() {
    let mut s = with_a_big_picture();
    s.send_group_message(GROUP);
    received(&mut s, 524_286);
    // It was started again and has nothing of it, then it has more than was sent from here.
    received(&mut s, 0);
    received(&mut s, 1_048_573);
    let begins: Vec<u64> = parts(&s).into_iter().map(|(from, _)| from).collect();
    assert_eq!(begins, [0, 524_286, 0, 1_048_572], "base64 is cut at three bytes");
}

#[test]
fn a_computer_that_never_gets_further_ends_the_send() {
    let mut s = with_a_big_picture();
    s.send_group_message(GROUP);
    for _ in 0..5 {
        assert!(room(&s).is_sending());
        received(&mut s, 0);
    }
    assert_eq!(room(&s).error.as_deref(), Some("Your message was not sent. Try again."));
    assert_eq!((calls(&s, FILE).len(), staged(&s)), (5, vec!["big.png"]));

    // An answer that says nothing of the file ends it at once.
    s.send_group_message(GROUP);
    answer(&mut s, FILE, Ok(json!({})));
    assert!(!room(&s).is_sending() && calls(&s, FILE).len() == 6);
}

#[test]
fn an_empty_file_is_one_empty_part() {
    let mut s = live();
    let mut empty = sheet("empty.csv");
    (empty.size, empty.bytes) = (0, Vec::new());
    s.attach_files(&host(), vec![empty]);
    s.send_group_message(GROUP);
    let part = calls(&s, FILE)[0].1.clone();
    assert_eq!((&part["size"], &part["offset"], &part["data"]), (&json!(0), &json!(0), &json!("")));
}

#[test]
fn a_dropped_link_does_not_end_a_send() {
    for replaced in [false, true] {
        let mut s = with_a_big_picture();
        s.send_group_message(GROUP);
        received(&mut s, 524_286);
        // The same link lost its socket, or a new link took its place and the old one says nothing.
        if replaced {
            s.crew_ui.rooms.relink();
        } else {
            answer(&mut s, FILE, Err((CLOSED, "")));
        }
        s.session.status = Status::Connecting;
        assert!(!s.crew_outbox_tick());
        assert!(room(&s).is_sending() && room(&s).error.is_none());
        assert_eq!(calls(&s, FILE).len(), 2, "not before the link is back");

        s.session.status = Status::Live;
        assert!(s.crew_outbox_tick() && !s.crew_outbox_tick(), "once");
        let begins: Vec<u64> = parts(&s).into_iter().map(|(from, _)| from).collect();
        assert_eq!(begins, [0, 524_286, 524_286], "the part that waited");
        let ids = given(&s);
        assert!(ids.iter().all(|id| *id == ids[0]), "the same file");

        received(&mut s, 1_048_572);
        answer(&mut s, FILE, Ok(json!({"received": 1_200_000, "file": {}})));
        assert_eq!(calls(&s, SEND).len(), 1);
    }
}

#[test]
fn an_answer_to_an_earlier_part_changes_nothing() {
    let mut s = with_a_big_picture();
    s.send_group_message(GROUP);
    let old = calls(&s, FILE)[0].0;
    s.crew_ui.rooms.relink();
    s.crew_outbox_tick();
    s.apply(client::ws::Output::Reply { call: old, result: Ok(Some(json!({"received": 524_286}))) });
    assert_eq!(calls(&s, FILE).len(), 2);
    received(&mut s, 524_286);
    assert_eq!(calls(&s, FILE).len(), 3);
}

#[test]
fn a_message_whose_answer_was_lost_goes_again_by_itself_and_is_there_once() {
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.send_group_message(GROUP);
    took(&mut s);
    answer(&mut s, SEND, Err((CLOSED, "")));
    assert!(room(&s).is_sending() && room(&s).error.is_none());
    s.crew_outbox_tick();
    let sent = calls(&s, SEND);
    assert_eq!((&sent[0].1, &sent[0].2), (&sent[1].1, &sent[1].2), "the same command");
    assert_eq!(calls(&s, FILE).len(), 1, "the computer has it");

    // The computer lost the file meanwhile: it goes again, as a new one.
    answer(&mut s, SEND, Err(("CREW_FILE_NOT_FOUND", "")));
    assert_eq!(staged(&s), ["a.png"]);
    assert!(s.send_group_message(GROUP));
    let ids = given(&s);
    assert!(ids.len() == 2 && ids[0] != ids[1]);
}

/// The host keeps a command for a while only. After that nobody knows whether the message is there.
#[test]
fn a_message_the_computer_may_have_forgotten_does_not_go_again_by_itself() {
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.send_group_message(GROUP);
    took(&mut s);
    answer(&mut s, SEND, Err((CLOSED, "")));
    s.crew_ui.rooms.commands.clear();
    s.crew_outbox_tick();
    assert_eq!(calls(&s, SEND).len(), 1);
    assert_eq!((room(&s).error.as_deref(), staged(&s)), (Some(NOT_ANSWERED), vec!["a.png"]));
}

#[test]
fn a_message_that_was_taken_back_elsewhere_does_not_come_again() {
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.send_group_message(GROUP);
    took(&mut s);
    answer(&mut s, SEND, Err((CLOSED, "")));
    let entries = crate::crew::group_files::tests::posted(&given(&s));
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": entries}), true);
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [], "removed": ["m9", "t9"]}), true);
    s.crew_outbox_tick();
    assert_eq!(calls(&s, SEND).len(), 1);
    assert_eq!(room(&s).error.as_deref(), Some(model::crew_box_words::TAKEN_ELSEWHERE));
}

#[test]
fn a_file_that_was_refused_keeps_the_box_as_it_was() {
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("Look");
    s.send_group_message(GROUP);
    answer(&mut s, FILE, Err(("CREW_WRITE_FAILED", "disk")));
    assert_eq!(room(&s).error.as_deref(), Some("Your computer couldn't save it. Its disk may be full."));
    assert!(!room(&s).is_sending());
    assert_eq!((staged(&s), room(&s).draft.text.as_str()), (vec!["a.png"], "Look"));

    s.send_group_message(GROUP);
    let ids = given(&s);
    assert!(ids.len() == 2 && ids[0] == ids[1], "one file, however often it goes");
    assert!(calls(&s, SEND).is_empty());
}

fn notices(s: &State) -> Vec<(u64, String, Option<String>)> {
    s.toasts.visible().iter().map(|t| (t.id, t.title.clone(), t.description.clone())).collect()
}

#[test]
fn a_send_that_fails_is_told_where_the_person_is() {
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.send_group_message(GROUP);
    answer(&mut s, FILE, Err(("CREW_WRITE_FAILED", "disk")));
    assert!(notices(&s).is_empty(), "the box says it");

    s.send_group_message(GROUP);
    s.open_crew_page(CrewPage::Today);
    answer(&mut s, FILE, Err(("CREW_WRITE_FAILED", "disk")));
    let told = notices(&s);
    let why = "Your computer couldn't save it. Its disk may be full.";
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].1.as_str(), told[0].2.as_deref()), ("Your message to Shop team was not sent", Some(why)));

    s.run_group_not_sent(told[0].0);
    assert_eq!(s.groups_on_screen(), [GROUP]);
    assert!(notices(&s).is_empty() && staged(&s) == ["a.png"]);
}

#[test]
fn the_notice_goes_when_the_person_comes_to_the_group() {
    let mut s = live();
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("Look");
    s.send_group_message(GROUP);
    s.open_crew_page(CrewPage::Today);
    answer(&mut s, SEND, Err(("CREW_WRITE_FAILED", "disk")));
    assert_eq!(notices(&s).len(), 1, "words alone are told too");
    s.crew_outbox_tick();
    assert_eq!(notices(&s).len(), 1);
    s.open_crew_page(CrewPage::Group { id: GROUP.into() });
    s.crew_outbox_tick();
    assert!(notices(&s).is_empty());
}

#[test]
fn another_computer_warns_while_files_wait_or_go() {
    let warns = |s: &mut State| {
        s.leave_crew();
        notices(s).iter().any(|(_, title, _)| title == "Some crew changes may not be saved")
    };
    assert!(!warns(&mut live()));
    let mut s = live();
    s.attach_files(&host(), vec![picture("a.png")]);
    assert!(warns(&mut s), "a file is only on this device");
    let mut s = with_a_big_picture();
    s.send_group_message(GROUP);
    assert!(warns(&mut s));
    assert!(!room_is_there(&s), "nothing goes on at the other one");
}

fn room_is_there(s: &State) -> bool {
    s.crew_ui.rooms.group(GROUP).is_some()
}
