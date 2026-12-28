use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;
use ui::composer::view::AttachAct;

use super::*;
use crate::composer_attach::ReadFile;
use crate::crew;
use crate::crew::take_back::LastMessage;
use crate::crew_rooms_tests::{rect, says, update};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const FILE: &str = "crew_group_file";
const SEND: &str = "crew_group_send";
const TAKE_BACK: &str = "crew_message_take_back";

fn page(entries: &Value, takes_files: bool) -> Value {
    json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": takes_files})
}

/// Shop team's page, on a computer that takes files.
fn open() -> State {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    s.crew_room_watched("group:shop-team", &page(&json!([]), true), false);
    let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
    saved.key = Some("crew/group-draft/shop-team".into());
    saved.stored = Some(String::new());
    s.session.sync.sent.clear();
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn host() -> Host {
    Host::Group(GROUP.into())
}

fn picture(name: &str) -> ReadFile {
    let bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    ReadFile { name: name.into(), mime: Some("image/png".into()), size: bytes.len(), bytes }
}

fn sheet(name: &str) -> ReadFile {
    ReadFile { name: name.into(), mime: Some("text/csv".into()), size: 3, bytes: b"a,b".to_vec() }
}

fn room(s: &State) -> &GroupRoom {
    s.crew_ui.rooms.group(GROUP).expect("the room")
}

fn staged(s: &State) -> Vec<&str> {
    s.group_attachments(GROUP).iter().map(Attachment::name).collect()
}

/// The host's ids of the files it was given, in order.
fn given(s: &State) -> Vec<String> {
    let id = |(_, payload, _): (u64, Value, Option<String>)| payload["fileId"].as_str().expect("an id").to_owned();
    calls(s, FILE).into_iter().map(id).collect()
}

fn took(s: &mut State) {
    answer(s, FILE, Ok(json!({"file": {}})));
}

/// The group's last message as the host has it, waiting for Bima.
fn posted(files: &[String]) -> Value {
    let files: Vec<Value> = files.iter().map(|id| json!({"id": id, "name": "a.png", "mimeType": "image/png", "size": 9})).collect();
    json!([
        {"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 2, "text": "1 picture", "onlyFiles": true, "mentions": [], "files": files},
        {"kind": "turn", "id": "t9", "seq": 41, "rev": 41, "requestId": "m9", "memberId": "bima", "memberName": "Bima",
         "cause": "message", "state": "queued", "createdAt": 2},
    ])
}

/// A picture without words went out and is in the group.
fn sent_a_picture() -> State {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    assert!(s.send_group_message(GROUP));
    took(&mut s);
    let entries = posted(&given(&s));
    answer(&mut s, SEND, Ok(json!({"entries": entries})));
    s
}

#[test]
fn a_picture_alone_goes_ahead_of_its_message_and_leaves_the_box() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    assert!(s.send_group_message(GROUP), "no words are needed");
    let file = calls(&s, FILE)[0].1.clone();
    assert_eq!((&file["groupId"], &file["name"], &file["mimeType"]), (&json!(GROUP), &json!("a.png"), &json!("image/png")));
    assert!(calls(&s, SEND).is_empty(), "not before the computer has the file");
    assert_eq!(room(&s).sending_files().as_deref(), Some("Sending your file"));

    took(&mut s);
    let message = calls(&s, SEND)[0].1.clone();
    assert_eq!(message, json!({"groupId": GROUP, "text": "", "mentions": [], "files": given(&s)}));
    assert_eq!(staged(&s), ["a.png"], "it stays until the group has it");
    let entries = posted(&given(&s));
    answer(&mut s, SEND, Ok(json!({"entries": entries})));
    assert!(staged(&s).is_empty() && room(&s).sending_files().is_none());
}

#[test]
fn the_files_go_one_after_the_other_and_what_is_added_meanwhile_stays() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png"), sheet("orders.csv")]);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("For today");
    assert!(s.send_group_message(GROUP));
    assert_eq!(calls(&s, FILE).len(), 1);
    s.attach_files(&host(), vec![picture("late.png")]);
    s.composer_attachment(&host(), AttachAct::Remove(0));
    assert_eq!(staged(&s), ["a.png", "orders.csv", "late.png"], "what is on its way is not taken out");
    took(&mut s);
    assert_eq!(calls(&s, FILE)[1].1["data"], json!("YSxi"));
    assert_eq!(room(&s).sending_files().as_deref(), Some("Sending file 2 of 2"));
    took(&mut s);
    let message = calls(&s, SEND)[0].1.clone();
    assert_eq!((&message["text"], &message["files"]), (&json!("For today"), &json!(given(&s))));
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(staged(&s), ["late.png"]);
    s.composer_attachment(&host(), AttachAct::Remove(0));
    assert!(staged(&s).is_empty());
}

#[test]
fn a_message_that_was_not_answered_goes_again_and_its_file_does_not() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.send_group_message(GROUP);
    took(&mut s);
    answer(&mut s, SEND, Err((CLOSED, "")));
    assert_eq!(staged(&s), ["a.png"]);
    assert!(room(&s).error.is_some() && !room(&s).is_sending());

    assert!(s.send_group_message(GROUP));
    assert_eq!(calls(&s, FILE).len(), 1, "the computer has it");
    let sent = calls(&s, SEND);
    assert_eq!((&sent[0].1, &sent[0].2), (&sent[1].1, &sent[1].2), "the same command");

    // The computer lost the file meanwhile: it goes again, as a new one.
    answer(&mut s, SEND, Err(("CREW_FILE_NOT_FOUND", "")));
    assert_eq!(staged(&s), ["a.png"]);
    assert!(s.send_group_message(GROUP));
    let ids = given(&s);
    assert!(ids.len() == 2 && ids[0] != ids[1]);
}

#[test]
fn a_file_that_was_refused_or_lost_keeps_the_box_as_it_was() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("Look");
    s.send_group_message(GROUP);
    answer(&mut s, FILE, Err(("CREW_WRITE_FAILED", "disk")));
    assert_eq!(room(&s).error.as_deref(), Some("Your computer couldn't save it. Its disk may be full."));

    s.send_group_message(GROUP);
    s.crew_ui.rooms.relink();
    assert_eq!(room(&s).error.as_deref(), Some(NOT_ANSWERED), "the old link never answers");
    assert!(!room(&s).is_sending());
    assert_eq!((staged(&s), room(&s).draft.text.as_str()), (vec!["a.png"], "Look"));
    s.send_group_message(GROUP);
    let ids = given(&s);
    assert!(ids.len() == 3 && ids.iter().all(|id| *id == ids[0]), "one file, however often it goes");
    assert!(calls(&s, SEND).is_empty());
}

#[test]
fn eight_files_go_with_a_message_and_the_ninth_is_told() {
    let mut s = open();
    let nine = (0..9).map(|n| picture(&format!("{n}.png"))).collect();
    s.attach_files(&host(), nine);
    assert_eq!(staged(&s).len(), MAX_FILES);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, TOO_MANY));
    let mut s = rt.state;
    s.composer_attachment(&host(), AttachAct::Remove(0));
    assert_eq!(room(&s).note, None);
}

#[test]
fn an_older_computer_is_given_words_only() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    // The same group on a computer that went back to an older Troupe.
    s.crew_room_watched("group:shop-team", &page(&json!([]), false), false);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("Look");
    assert!(!s.send_group_message(GROUP));
    s.attach_files(&host(), vec![picture("b.png")]);
    assert_eq!((staged(&s), room(&s).note), (vec!["a.png"], Some(ONLY_WORDS)));
    s.composer_attachment(&host(), AttachAct::Remove(0));
    assert!(s.send_group_message(GROUP));
    let message = calls(&s, SEND)[0].1.clone();
    assert_eq!(message, json!({"groupId": GROUP, "text": "Look", "mentions": []}), "no field it does not know");
}

#[test]
fn a_message_that_is_taken_back_brings_its_files_back() {
    let mut s = sent_a_picture();
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    answer(&mut s, TAKE_BACK, Ok(json!({"takenBack": true, "readBy": []})));
    assert_eq!((staged(&s), room(&s).draft.text.as_str()), (vec!["a.png"], ""), "not the words the host put there");
    assert_eq!(room(&s).back, None);
    assert!(s.send_group_message(GROUP));
    let ids = given(&s);
    assert_ne!(ids[0], ids[1], "the first one was deleted with its message");
}

#[test]
fn files_from_another_device_are_asked_for_again() {
    let mut s = open();
    s.crew_room_watched("group:shop-team", &page(&posted(&["f1".into()]), true), false);
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    answer(&mut s, TAKE_BACK, Ok(json!({"takenBack": true, "readBy": []})));
    assert!(staged(&s).is_empty());
    assert!(says(&runtime_with(s, DESKTOP), ADD_AGAIN));
}

#[test]
fn a_message_that_is_done_keeps_no_copy_of_its_files() {
    let mut s = sent_a_picture();
    assert!(room(&s).outbox.last.is_some());
    let done = json!({"kind": "turn", "id": "t9", "seq": 41, "rev": 50, "requestId": "m9", "memberId": "bima", "memberName": "Bima",
        "cause": "message", "state": "done", "createdAt": 2, "startedAt": 3, "finishedAt": 4, "text": "Nice"});
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [done]}), true);
    assert!(room(&s).outbox.last.is_none());
}

#[test]
fn a_deleted_group_leaves_nothing_in_its_box() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    let state = json!({"groupId": GROUP, "deleted": true, "entries": []});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state });
    assert!(s.draft(&host()).is_none());
}

#[test]
fn the_plus_opens_the_same_sheet_as_in_a_teammates_chat() {
    let mut rt = runtime_with(open(), PHONE);
    tap(&mut rt, "crew-group-add");
    rt.settle_all();
    for tile in ["camera", "photos", "files"] {
        assert!(present(&rt, &format!("add-tile-{tile}")), "{tile}");
    }
    assert!(!present(&rt, "add-tools"), "the rest is Code's");
}

fn drawn(of: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    of(&mut s);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

#[test]
fn a_picture_has_its_place_before_it_is_here_and_when_it_never_comes() {
    for size in [DESKTOP, PHONE] {
        let (here, never) = (drawn(crew::group_files_scene, size), drawn(crew::group_files_missing_scene, size));
        for id in ["label-front", "label-back"] {
            let key = format!("crew-file-{id}");
            assert_eq!(rect(&here, &key)[2..], [96.0, 96.0], "{size:?}");
            assert_eq!(rect(&never, &key)[2..], [96.0, 96.0], "{size:?}");
        }
        assert!(!says(&here, "1 picture"), "a picture alone needs no words");
        assert!(says(&here, "orders-this-week.csv") && says(&here, "Pak Budi,4,Gayo Wine"));
        assert!(says(&never, files::NOT_READ));
    }
}

#[test]
fn only_a_picture_near_the_screen_is_asked_for() {
    let mut s = open();
    let store = crate::chat_images::ChatImages::new(std::sync::Arc::new(|| {}));
    s.session.chat.images = Some(store.clone());
    let picture = |id: &str, seq: i64| {
        let file = json!({"id": id, "name": "a.png", "mimeType": "image/png", "size": 9});
        json!({"kind": "message", "id": format!("m-{id}"), "seq": seq, "rev": seq, "at": seq, "text": "", "mentions": [], "files": [file]})
    };
    let words = |seq: i64| {
        json!({"kind": "message", "id": format!("m-{seq}"), "seq": seq, "rev": seq, "at": seq, "text": "Another line\nand one more", "mentions": []})
    };
    let mut entries = vec![picture("far", 1)];
    entries.extend((2..80).map(words));
    entries.push(picture("near", 80));
    s.crew_room_watched("group:shop-team", &page(&json!(entries), true), false);
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    update(&mut rt, |_| {});
    assert_eq!(store.take_wanted().files, [files::key(GROUP, "near")]);
}

#[test]
fn a_file_opens_under_its_message_and_closes() {
    let mut s = open();
    let file = json!({"id": "f1", "name": "orders.csv", "mimeType": "text/csv", "size": 3});
    let entry = json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "Hi", "mentions": [], "files": [file]});
    s.crew_room_watched("group:shop-team", &page(&json!([entry]), true), false);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-file-f1");
    assert!(matches!(room(&rt.state).opened.get("f1"), Some(Opened::Reading)));
    let key = files::key(GROUP, "f1");
    update(&mut rt, |s| {
        assert!(!s.group_file_read(&files::key(GROUP, "f2"), &Ok::<_, ()>(vec![1])), "nobody asked for that one");
        assert!(s.group_file_read(&key, &Ok::<_, ()>(b"a,b".to_vec())));
    });
    assert!(says(&rt, "a,b") && present(&rt, "crew-file-f1-save"));
    tap(&mut rt, "crew-file-f1");
    assert!(room(&rt.state).opened.is_empty());
}
