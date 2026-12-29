use client::ws::Output;
use model::crew_group_files::ADD_AGAIN;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;
use ui::composer::view::AttachAct;

use super::*;
use crate::crew::rooms::GroupRoom;
use crate::composer_attach::ReadFile;
use crate::crew;
use crate::crew::take_back::LastMessage;
use crate::crew_rooms_tests::{rect, says, update};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const FILE: &str = "crew_group_file";
const SEND: &str = "crew_group_send";
const TAKE_BACK: &str = "crew_message_take_back";

pub(in crate::crew) fn page(entries: &Value, takes_files: bool) -> Value {
    json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": takes_files})
}

/// Shop team's page, on a computer that takes files.
pub(in crate::crew) fn open() -> State {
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

pub(in crate::crew) fn host() -> Host {
    Host::Group(GROUP.into())
}

pub(in crate::crew) fn picture(name: &str) -> ReadFile {
    let bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    ReadFile { name: name.into(), mime: Some("image/png".into()), size: bytes.len(), bytes }
}

pub(in crate::crew) fn sheet(name: &str) -> ReadFile {
    ReadFile { name: name.into(), mime: Some("text/csv".into()), size: 3, bytes: b"a,b".to_vec() }
}

pub(in crate::crew) fn room(s: &State) -> &GroupRoom {
    s.crew_ui.rooms.group(GROUP).expect("the room")
}

pub(in crate::crew) fn staged(s: &State) -> Vec<&str> {
    s.group_attachments(GROUP).iter().map(Attachment::name).collect()
}

/// The host's ids of the files it was given, in order.
pub(in crate::crew) fn given(s: &State) -> Vec<String> {
    let id = |(_, payload, _): (u64, Value, Option<String>)| payload["fileId"].as_str().expect("an id").to_owned();
    calls(s, FILE).into_iter().map(id).collect()
}

pub(in crate::crew) fn took(s: &mut State) {
    answer(s, FILE, Ok(json!({"file": {}})));
}

/// The group's last message as the host has it, waiting for Bima.
pub(in crate::crew) fn posted(files: &[String]) -> Value {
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

    took(&mut s);
    let message = calls(&s, SEND)[0].1.clone();
    assert_eq!(message, json!({"groupId": GROUP, "text": "", "mentions": [], "files": given(&s)}));
    assert_eq!(staged(&s), ["a.png"], "it stays until the group has it");
    let entries = posted(&given(&s));
    answer(&mut s, SEND, Ok(json!({"entries": entries})));
    assert!(staged(&s).is_empty() && !room(&s).is_sending());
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
    took(&mut s);
    let message = calls(&s, SEND)[0].1.clone();
    assert_eq!((&message["text"], &message["files"]), (&json!("For today"), &json!(given(&s))));
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(staged(&s), ["late.png"]);
    s.composer_attachment(&host(), AttachAct::Remove(0));
    assert!(staged(&s).is_empty());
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
fn on_a_phone_the_file_that_was_just_added_is_in_view() {
    let mut s = open();
    let sheets = (0..6).map(|n| sheet(&format!("wholesale-orders-of-september-{n}.csv"))).collect();
    s.attach_files(&host(), sheets);
    let mut rt = runtime_with(s, PHONE);
    rt.update(|s, tx| {
        let (row, tile) = s.take_added_tile().expect("something was added");
        tx.scroll_into_view_in(row, tile);
    });
    rt.settle_all();
    rt.frame(0.1);
    let [x, _, w, _] = rect(&rt, "crew-group-box-shop-team-attachment-5");
    assert!(x > 0.0 && x + w <= PHONE.0, "{x} {w}");
    assert_eq!(rt.state.take_added_tile(), None, "once");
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

/// `sent_a_picture`, taken back while the box has something else in it.
fn taken_back_over(others: Vec<ReadFile>, words: &str) -> State {
    let mut s = sent_a_picture();
    s.attach_files(&host(), others);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert(words);
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    answer(&mut s, TAKE_BACK, Ok(json!({"takenBack": true, "readBy": []})));
    s
}

#[test]
fn a_message_that_is_back_over_another_one_does_not_give_it_its_files() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(taken_back_over(Vec::new(), "Something else"), size);
        assert!(staged(&rt.state).is_empty(), "they are not of what is being written");
        assert!(says(&rt, "1 file"));
        assert!(rt.state.group_files_wait(), "leaving the computer would lose them");
        tap(&mut rt, "crew-group-back-add");
        assert_eq!((staged(&rt.state), room(&rt.state).draft.text.as_str()), (vec!["a.png"], "Something else"));
        assert!(!room(&rt.state).has_offer());

        let mut rt = runtime_with(taken_back_over(vec![sheet("b.csv")], ""), size);
        assert_eq!(staged(&rt.state), ["b.csv"], "a file that waits is another message too");
        tap(&mut rt, "crew-group-back-leave");
        assert_eq!((staged(&rt.state), room(&rt.state).has_offer()), (vec!["b.csv"], false));
    }
}

#[test]
fn files_that_are_back_beside_eight_others_are_not_lost() {
    let eight = (0..MAX_FILES).map(|n| sheet(&format!("{n}.csv"))).collect();
    let mut s = taken_back_over(eight, "Look");
    s.add_words_back(GROUP);
    assert_eq!(staged(&s).len(), MAX_FILES + 1);
    assert!(!s.send_group_message(GROUP));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Up to 8 files can go with one message. Take 1 out to send it."));
    rt.state.composer_attachment(&host(), AttachAct::Remove(0));
    assert!(rt.state.send_group_message(GROUP));
}

#[test]
fn files_for_the_next_message_fit_while_eight_are_on_their_way() {
    let mut s = open();
    s.attach_files(&host(), (0..MAX_FILES).map(|n| sheet(&format!("{n}.csv"))).collect());
    assert!(s.send_group_message(GROUP));
    s.attach_files(&host(), vec![sheet("next.csv")]);
    assert_eq!((staged(&s).len(), room(&s).note), (MAX_FILES + 1, None));
    for _ in 0..MAX_FILES {
        took(&mut s);
    }
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(staged(&s), ["next.csv"]);
}

#[test]
fn the_viewer_takes_nothing_out_of_a_message_on_its_way() {
    let mut s = open();
    s.attach_files(&host(), vec![picture("a.png")]);
    assert!(s.send_group_message(GROUP));
    s.composer_attachment(&host(), AttachAct::View(0));
    let mut rt = runtime_with(s, PHONE);
    rt.settle_all();
    tap(&mut rt, "viewer-remove");
    assert!(present(&rt, "viewer-remove"), "it does not close as if it had");
    assert_eq!(staged(&rt.state), ["a.png"]);
}

#[test]
fn a_message_that_still_waits_keeps_its_files_while_a_newer_one_is_worked_on() {
    let mut s = sent_a_picture();
    let newer = json!([
        {"kind": "message", "id": "m10", "seq": 50, "rev": 50, "at": 3, "text": "And this", "mentions": []},
        {"kind": "turn", "id": "t10", "seq": 51, "rev": 51, "requestId": "m10", "memberId": "raka", "memberName": "Raka",
         "cause": "message", "state": "running", "createdAt": 3, "startedAt": 3},
    ]);
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": newer}), true);
    assert!(room(&s).outbox.last.is_some());
}

/// Some file managers put a picture on the clipboard with its name beside it.
#[test]
fn a_copied_picture_is_a_file_unless_it_comes_with_words() {
    let png = || rune::ClipboardImage::from_png(include_bytes!("scene-label.png").to_vec()).expect("a PNG");
    let paste = |words: &str| {
        let mut rt = runtime_with(open(), DESKTOP);
        tap(&mut rt, "crew-group-words");
        rt.paste_content(rune::ClipboardContent::new(words).with_image(png()));
        rt.frame(0.1);
        (staged(&rt.state).len(), room(&rt.state).draft.text.clone())
    };
    for name in ["", "label front.png", "/home/mia/Pictures/label.jpg"] {
        assert_eq!(paste(name), (1, String::new()), "{name}");
    }
    for words in ["Bags 12", "See label.png\nand the price"] {
        assert_eq!(paste(words), (0, words.to_owned()));
    }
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
        let (mut here, never) = (drawn(crew::group_files_scene, size), drawn(crew::group_files_missing_scene, size));
        for id in ["label-front", "label-back"] {
            let key = format!("crew-file-{id}");
            assert_eq!(rect(&here, &key)[2..], [96.0, 96.0], "{size:?}");
            assert_eq!(rect(&never, &key)[2..], [96.0, 96.0], "{size:?}");
        }
        assert_eq!((rect(&here, "crew-file-shelf")[3], rect(&never, "crew-file-shelf")[3]), (168.0, 168.0), "alone it is larger, and a photo fills its place");
        assert!(!says(&here, "1 picture"), "a picture alone needs no words");
        assert!(says(&here, "orders-this-week.csv") && says(&never, ui::chat::picture::NOT_READ));
        assert!(labelled(&never, "label-front.png. This picture can't be read right now. Try again").is_some());

        let at = decoded(&mut here, "Open image: label-back.png");
        press(&mut here, at);
        let viewer = here.state.session.chat.lightbox.as_ref().expect("the viewer opens");
        assert_eq!((viewer.index(), viewer.images.len()), (1, 2), "on the pressed one of its message");
    }
}

/// As the snapshot runner draws a scene: the scene fills the state, then the app is set up, and
/// nothing is drawn again when a decoder is done.
fn in_a_picture(of: fn(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    of(&mut s);
    let wake: rune::Waker = std::sync::Arc::new(|| {});
    crate::setup_host_caches(&mut s, &wake);
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

#[test]
fn a_scene_shows_its_pictures() {
    let here = in_a_picture(crew::group_files_scene);
    for name in ["label-front.png", "label-back.png", "shelf.jpg"] {
        assert!(labelled(&here, &format!("Open image: {name}")).is_some(), "{name}");
    }
    let coming = in_a_picture(crew::group_pictures_coming_scene);
    assert!(labelled(&coming, "front.png").is_some() && !says(&coming, ui::chat::picture::NOT_READ), "a sign only");
    let missing = in_a_picture(crew::group_pictures_missing_scene);
    assert!(labelled(&missing, "Open image: sales.png").is_some() && says(&missing, ui::chat::picture::NOT_READ));

    let mut s = State::default();
    crew::group_files_box_scene(&mut s);
    let thumbs = s.attachment_thumbs(s.group_attachments(GROUP));
    assert!(thumbs[..2].iter().all(|thumb| thumb.as_ref().is_some_and(rune::Image::is_ready)), "the box too");
}

/// On a white page a white chin has no edge of its own.
#[test]
fn a_face_on_the_page_has_a_line_around_it_in_the_light_theme() {
    let drawn = |of: fn(&mut State)| in_a_picture(of).state.crew_faces.built();
    let (dark, light) = (drawn(crew::group_picture_words_scene), drawn(crew::group_picture_words_light_scene));
    assert!(dark > 0 && light > dark, "{dark} pictures of faces in the dark theme, {light} in the light one");
}

fn labelled(rt: &Runtime<State>, label: &str) -> Option<[f32; 4]> {
    rt.elements().iter().find(|e| e.label.as_deref() == Some(label) && !e.exiting).map(|e| e.rect)
}

/// Where the picture with this label is, once the decoder is done with it.
fn decoded(rt: &mut Runtime<State>, label: &str) -> [f32; 4] {
    for _ in 0..200 {
        update(rt, |_| {});
        if let Some(at) = labelled(rt, label) {
            return at;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("{label} is not there")
}

fn press(rt: &mut Runtime<State>, [x, y, w, h]: [f32; 4]) {
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

/// As in a chat: the pictures stand on the talk itself, and the words under them in their bubble.
#[test]
fn pictures_stand_over_the_words_and_at_the_right() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_pictures_scene, size);
        let _ = decoded(&mut rt, "Open image: eight.png");
        let words = rt.elements().iter().find(|e| e.text.as_deref() == Some("All of today's.")).expect("the words").rect;
        let of = |id: &str| rect(&rt, &format!("crew-file-{id}"));
        assert!(of("eight")[1] + of("eight")[3] < words[1], "{size:?}");
        let right = |[x, _, w, _]: [f32; 4]| x + w;
        let first_line = if size == PHONE { "three" } else { "four" };
        assert!((right(of(first_line)) - right(of("eight"))).abs() < 1.0, "each line ends at the right");
        let across = if size == PHONE { 3 } else { 4 };
        let ids = ["one", "two", "three", "four", "five", "six", "seven", "eight"];
        assert_eq!(ids.iter().filter(|id| of(id)[1] == of("one")[1]).count(), across, "{size:?}");
    }
}

#[test]
fn a_press_on_a_picture_that_cannot_be_read_asks_the_computer_again() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_pictures_missing_scene, size);
        let store = rt.state.session.chat.images.clone().expect("the pictures");
        let _ = store.take_wanted();
        let at = labelled(&rt, "alone.png. This picture can't be read right now. Try again").expect("it says so");
        press(&mut rt, at);
        update(&mut rt, |_| {});
        assert_eq!(store.take_wanted().files, [files::key(GROUP, "alone")]);
        assert!(labelled(&rt, "alone.png").is_some(), "on its way again");
        assert_eq!(rect(&rt, "crew-file-alone")[2..], at[2..], "in the same place");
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
fn in_code_a_file_opens_under_its_message_and_closes() {
    let mut s = State::default();
    crew::code_scenes::group_tab(&mut s, crew::group_empty_scene);
    s.session.host = Some(crate::host::Host::quiet());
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
