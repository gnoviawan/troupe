use client::ws::{Command, Output};
use rune::Runtime;
use rune::image::encode_png_rgba8;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::*;
use crate::crew::face_picker::DROP;
use crate::tests::{present, runtime_with, tap};

/// Lies on its side and says so: red is its top once it stands, and blue its bottom.
const TURNED: &[u8] = include_bytes!("turned.jpg");
const MARK: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Mia's crew on a live link, on a computer that keeps pictures.
fn crew() -> State {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew.takes.pictures = true;
    s.session.sync.sent.clear();
    s
}

fn editing(mut s: State) -> State {
    s.edit_crew_member(Some("mia"));
    s
}

fn with_picture(mark: &str) -> State {
    let mut s = crew();
    s.crew.members[0].rest.insert("picture".into(), json!(mark));
    s
}

fn own(s: &State) -> &OwnFace {
    &s.crew_ui.editor.as_ref().expect("open editor").own
}

/// A picture of one colour.
fn plain(w: u32, h: u32, ink: [u8; 4]) -> Vec<u8> {
    encode_png_rgba8(w, h, &ink.repeat((w * h) as usize)).expect("a picture")
}

fn choose(s: &mut State, bytes: Vec<u8>) {
    s.open_face_picture(Source::Bytes(bytes));
    assert!(s.crew_pictures_tick(), "the picture came");
}

/// Changes what a window shows, and draws it again.
fn change(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    rt.settle_all();
    rt.frame(0.048);
}

fn sent(s: &State, want: WsRequestType) -> Vec<(u64, Value)> {
    let calls = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
        _ => None,
    });
    calls.collect()
}

fn reply(s: &mut State, kind: WsRequestType, result: Result<Value, &str>) {
    let (call, _) = sent(s, kind).pop().expect("a request on the wire");
    let result = result.map(Some).map_err(|code| WsError { code: code.into(), message: "no".into(), details: None });
    s.apply(Output::Reply { call, result });
}

#[test]
fn a_phone_photo_that_lies_on_its_side_stands_upright() {
    let (w, h, rgba) = open(TURNED).expect("a photo");
    assert_eq!((w, h), (32, 48));
    let at = |x: u32, y: u32| &rgba[((y * w + x) * 4) as usize..][..3];
    assert!(at(16, 4)[0] > 150 && at(16, 4)[2] < 100, "red is at the top: {:?}", at(16, 4));
    assert!(at(16, 44)[2] > 150 && at(16, 44)[0] < 100, "blue is at the bottom: {:?}", at(16, 44));
}

#[test]
fn a_large_picture_is_kept_smaller_and_a_see_through_one_gets_a_white_ground() {
    let (w, h, _) = open(&plain(3000, 2000, [9, 9, 9, 255])).expect("a picture");
    assert_eq!((w, h), (1536, 1024));
    let (_, _, rgba) = open(&plain(4, 4, [0, 0, 0, 0])).expect("a picture");
    assert!(rgba.iter().all(|n| *n == 255));
}

#[test]
fn what_cannot_be_opened_says_why_and_leaves_what_was_chosen() {
    let mut s = editing(crew());
    choose(&mut s, plain(300, 200, [200, 0, 0, 255]));
    choose(&mut s, b"no picture at all".to_vec());
    assert_eq!(own(&s).problem, Some(UNREADABLE));
    choose(&mut s, vec![0; MAX_BYTES + 1]);
    assert_eq!(own(&s).problem, Some(TOO_BIG));
    assert!(own(&s).photo().is_some());
    choose(&mut s, plain(20, 20, [0, 0, 0, 255]));
    assert_eq!(own(&s).problem, None);
}

#[test]
fn what_is_saved_is_what_stands_in_the_square() {
    // Red on the left and blue on the right, and the square is moved to the blue end.
    let (w, h) = (900, 300);
    let rgba = (0..w * h).flat_map(|n| if n % w < 600 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
    let mut photo = Photo::new((w, h, rgba));
    photo.crop.move_to([-9999.0, 0.0]);
    let (w, h, cut) = open(&photo.cut().expect("a cut")).expect("a picture");
    assert_eq!((w, h), (256, 256));
    assert!(cut.chunks_exact(4).all(|pixel| pixel == [0, 0, 255, 255]));
}

#[test]
fn a_computer_that_keeps_no_pictures_has_no_picture_tab() {
    let mut s = crew();
    s.crew.takes.pictures = false;
    s.crew.members[0].rest.insert("picture".into(), json!(MARK));
    let mut s = editing(s);
    assert!(s.crew_faces.wanted_pictures().is_empty());
    s.open_face_picture(Source::Bytes(plain(20, 20, [0, 0, 0, 255])));
    s.crew_pictures_tick();
    assert!(own(&s).photo().is_none());
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-face-picker"), "the characters stand in the panel");
    assert!(!present(&rt, "crew-face-tab/1") && !present(&rt, DROP));
}

#[test]
fn cancel_changes_nothing_and_sends_nothing() {
    let mut rt = runtime_with(editing(crew()), (1440.0, 900.0));
    tap(&mut rt, "crew-face-tab/1");
    assert!(present(&rt, DROP) && !present(&rt, "crew-face-crop"));
    change(&mut rt, |s| choose(s, plain(300, 200, [200, 0, 0, 255])));
    assert!(present(&rt, "crew-face-crop"));
    tap(&mut rt, "crew-hire-cancel");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(rt.state.crew.members[0].rest.get("picture").is_none());
    let writes = [WsRequestType::CrewPictureAdd, WsRequestType::CrewMemberUpsert];
    assert!(writes.into_iter().all(|kind| sent(&rt.state, kind).is_empty()));
}

#[test]
fn save_sends_the_picture_first_and_then_the_teammate_with_its_mark() {
    let mut s = editing(crew());
    choose(&mut s, plain(300, 200, [200, 0, 0, 255]));
    s.save_crew_member(false);
    assert!(sent(&s, WsRequestType::CrewMemberUpsert).is_empty());
    let (_, add) = sent(&s, WsRequestType::CrewPictureAdd).pop().expect("the picture");
    let png = ui::composer::base64_decode(add["data"].as_str().expect("data")).expect("base64");
    assert_eq!(open(&png).map(|(w, h, _)| (w, h)), Ok((200, 200)));
    reply(&mut s, WsRequestType::CrewPictureAdd, Ok(json!({ "picture": MARK })));
    let (_, upsert) = sent(&s, WsRequestType::CrewMemberUpsert).pop().expect("the teammate");
    assert_eq!(upsert["member"]["picture"], MARK);
    assert!(s.crew_faces.picture_bytes(MARK).is_some(), "it is not fetched back");
}

#[test]
fn a_refused_picture_keeps_the_form_and_a_refused_teammate_sends_it_again() {
    let mut s = editing(crew());
    choose(&mut s, plain(30, 30, [200, 0, 0, 255]));
    s.save_crew_member(false);
    reply(&mut s, WsRequestType::CrewPictureAdd, Err("internal"));
    let e = s.crew_ui.editor.as_ref().expect("the form stays");
    assert!(!e.saving && e.error.as_deref() == Some(NOT_SENT) && e.own.photo().is_some());
    s.save_crew_member(false);
    reply(&mut s, WsRequestType::CrewPictureAdd, Ok(json!({ "picture": MARK })));
    reply(&mut s, WsRequestType::CrewMemberUpsert, Err("internal"));
    s.save_crew_member(false);
    assert_eq!(sent(&s, WsRequestType::CrewPictureAdd).len(), 3);
}

#[test]
fn the_open_tab_says_what_is_saved() {
    let mut s = editing(with_picture(MARK));
    assert!(own(&s).tab, "the panel opens on the picture");
    assert_eq!(own(&s).change(), Change::Nothing);
    s.face_tab(false);
    assert_eq!(own(&s).change(), Change::Gone);
    s.save_crew_member(false);
    let (_, upsert) = sent(&s, WsRequestType::CrewMemberUpsert).pop().expect("the teammate");
    assert_eq!(upsert["member"].get("picture"), Some(&Value::Null));
}

#[test]
fn a_saved_picture_stands_in_the_square_once_it_is_here_and_is_not_a_change() {
    let mut s = editing(with_picture(MARK));
    assert!(own(&s).photo().is_none());
    s.crew_faces.picture_landed(MARK, Some(plain(256, 256, [0, 90, 0, 255])));
    assert!(s.crew_pictures_tick());
    assert!(own(&s).photo().is_some());
    assert_eq!(own(&s).change(), Change::Nothing);
    s.move_face_picture(|crop| crop.zoom_in_place(2.0));
    assert_eq!(own(&s).change(), Change::Send);
    s.remove_face_picture();
    assert_eq!(own(&s).change(), Change::Gone);
    assert!(!s.crew_pictures_tick(), "what was taken out does not come back");
}

#[test]
fn a_picture_is_fetched_once_and_the_character_stands_there_when_it_does_not_come() {
    let mut rt = runtime_with(with_picture(MARK), (1440.0, 900.0));
    for _ in 0..2 {
        change(&mut rt, |s| _ = s.crew_pictures_tick());
    }
    let asked = sent(&rt.state, WsRequestType::CrewPictureGet);
    assert_eq!(asked.iter().map(|(_, get)| get["picture"].as_str()).collect::<Vec<_>>(), [Some(MARK)]);
    change(&mut rt, |s| reply(s, WsRequestType::CrewPictureGet, Err("not_found")));
    change(&mut rt, |s| _ = s.crew_pictures_tick());
    assert_eq!(sent(&rt.state, WsRequestType::CrewPictureGet).len(), 1);
    assert!(rt.state.crew_faces.picture_failed(MARK));
    assert!(present(&rt, "crew-member-mia"));
}

#[test]
fn arrow_keys_move_the_picture_and_save_waits_for_a_change() {
    let mut s = editing(crew());
    s.face_tab(true);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, "crew-hire-save");
    assert!(sent(&rt.state, WsRequestType::CrewMemberUpsert).is_empty(), "there is nothing to save");
    change(&mut rt, |s| choose(s, plain(300, 200, [200, 0, 0, 255])));
    let before = own(&rt.state).photo().expect("a photo").crop.at();
    tap(&mut rt, "crew-face-crop");
    rt.key(rune::KeyEvent { key: rune::Key::Left, mods: rune::Mods::default() });
    rt.frame(0.048);
    let after = own(&rt.state).photo().expect("a photo").crop.at();
    assert_eq!(after, [before[0] - model::crew_picture::ARROW, before[1]]);
    tap(&mut rt, "crew-hire-save");
    assert_eq!(sent(&rt.state, WsRequestType::CrewPictureAdd).len(), 1);
}
