use std::sync::mpsc;
use std::time::Duration;

use client::ws::{Command, Output};
use rune::Runtime;
use rune::image::encode_png_rgba8;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::*;
use crate::chat_cards::CardIn;
use crate::crew::face_picker::DROP;
use crate::crew::group_composer::brings_only_a_file;
use crate::crew::group_transcript::{hooks, portrait};
use crate::crew_initiative_tests::rect;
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
    // A wide one keeps all its rows, and only one as long as a street loses some.
    let size = |w: u32, h: u32| open(&plain(w, h, [9, 9, 9, 255])).map(|(w, h, _)| (w, h));
    assert_eq!(size(4000, 600), Ok((4000, 600)));
    assert_eq!(size(600, 4000), Ok((600, 4000)));
    assert_eq!(size(8192, 200), Ok((4096, 100)));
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

const RED: [u8; 4] = [200, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 200, 255];

fn form(s: &mut State) -> &mut Editor {
    s.crew_ui.editor.as_mut().expect("open editor")
}

/// A hire of Sari in Crew.
fn hiring() -> State {
    let mut s = crew();
    s.edit_crew_member(None);
    form(&mut s).name = rune::TextEdit::new("Sari");
    form(&mut s).agent = "assistant".into();
    s
}

/// A hire of Rani among Code's panes, with a picture.
fn hiring_in_code() -> State {
    let mut s = State::default();
    crate::crew::code_hire_profile_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew.takes.pictures = true;
    s.session.sync.sent.clear();
    choose(&mut s, plain(30, 30, RED));
    s
}

fn told(s: &State, title: &str) -> Option<String> {
    s.toasts.visible().iter().find(|t| t.title == title).map(|t| t.description.clone().unwrap_or_default())
}

fn saves_nothing(s: &State) -> bool {
    [WsRequestType::CrewPictureAdd, WsRequestType::CrewMemberUpsert].into_iter().all(|kind| sent(s, kind).is_empty())
}

/// The first pixel of the only picture that was sent.
fn sent_ink(s: &State) -> Vec<u8> {
    let sent = sent(s, WsRequestType::CrewPictureAdd);
    assert_eq!(sent.len(), 1);
    let png = ui::composer::base64_decode(sent[0].1["data"].as_str().expect("data")).expect("base64");
    open(&png).expect("a picture").2[..4].to_vec()
}

#[test]
fn a_hire_with_only_a_picture_asks_before_it_is_lost() {
    let mut s = crew();
    s.edit_crew_member(None);
    s.face_tab(true);
    assert!(!form(&mut s).filled());
    s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
    assert!(form(&mut s).filled(), "one that opens counts too");
    s.crew_pictures_tick();
    s.leave_hire();
    assert!(s.crew_ui.throw_away.is_some() && own(&s).photo().is_some());
}

#[test]
fn save_waits_for_a_picture_that_opens_and_goes_on_by_itself() {
    let mut s = hiring();
    s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
    s.save_crew_member(false);
    assert!(form(&mut s).saving);
    assert!(saves_nothing(&s), "the character does not go");
    assert!(s.crew_pictures_tick());
    assert_eq!(sent_ink(&s), RED);
    reply(&mut s, WsRequestType::CrewPictureAdd, Ok(json!({ "picture": MARK })));
    let (_, hire) = sent(&s, WsRequestType::CrewMemberUpsert).pop().expect("the teammate");
    assert_eq!(hire["member"]["picture"], MARK);
}

#[test]
fn the_picture_that_opens_is_saved_and_not_the_one_before_it() {
    let mut s = editing(crew());
    choose(&mut s, plain(30, 30, RED));
    s.open_face_picture(Source::Bytes(plain(30, 30, BLUE)));
    s.save_crew_member(false);
    s.crew_pictures_tick();
    assert_eq!(sent_ink(&s), BLUE);

    let mut s = editing(with_picture(MARK));
    s.remove_face_picture();
    s.open_face_picture(Source::Bytes(plain(30, 30, BLUE)));
    s.save_crew_member(false);
    assert!(sent(&s, WsRequestType::CrewMemberUpsert).is_empty(), "the old one is not taken away");
    s.crew_pictures_tick();
    assert_eq!(sent_ink(&s), BLUE);
}

#[test]
fn a_save_that_waited_ends_with_what_is_wrong_with_the_picture() {
    for (mut s, words) in [(hiring(), Some(UNREADABLE)), (editing(crew()), None)] {
        s.open_face_picture(Source::Bytes(b"no picture at all".to_vec()));
        s.save_crew_member(false);
        s.crew_pictures_tick();
        assert!(saves_nothing(&s));
        let e = form(&mut s);
        assert!(!e.saving);
        // An edit says it under the square, which is in view.
        assert_eq!((e.own.problem, e.error.as_deref()), (Some(UNREADABLE), words));
        s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
        assert_eq!(form(&mut s).error, None);
    }
}

#[test]
fn a_save_that_waits_ends_when_the_link_closes() {
    let mut s = hiring();
    s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
    s.save_crew_member(false);
    form(&mut s).link_lost();
    assert_eq!((form(&mut s).saving, form(&mut s).error.as_deref()), (false, Some(DROPPED)));
    assert!(s.crew_pictures_tick() && own(&s).photo().is_some());
    assert!(saves_nothing(&s), "nobody pressed Save on this link");
}

#[test]
fn a_hire_that_waits_for_its_picture_is_kept_when_something_else_opens() {
    let waits = |mut s: State| {
        s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
        s.save_crew_member(false);
        let hire = form(&mut s);
        assert!(hire.saving && hire.filled(), "nothing of it was sent");
        s
    };
    // In Code an edit opens over it, from About in another pane.
    let mut s = waits(hiring_in_code());
    s.edit_crew_member(Some("mia"));
    assert_eq!(form(&mut s).id.as_deref(), Some("mia"));
    s.crew_pictures_tick();
    assert!(saves_nothing(&s));
    crate::crew::editor::close_editor(&mut s);
    let back = form(&mut s);
    assert_eq!((back.id.as_deref(), back.name.text.as_str(), back.saving), (None, "Rani", false));
    s.crew_pictures_tick();
    assert!(own(&s).photo().is_some() && saves_nothing(&s), "the person presses Hire again");

    // In Crew it waits for "Hire someone".
    let mut s = waits(hiring());
    assert!(s.keep_crew_hire());
    s.edit_crew_member(None);
    let back = form(&mut s);
    assert_eq!((back.name.text.as_str(), back.saving), ("Sari", false));
    s.crew_pictures_tick();
    assert!(own(&s).photo().is_some());
}

#[test]
fn a_hire_that_waits_for_its_picture_is_not_sent_once_the_person_goes_out_of_it() {
    let waits = |mut s: State| {
        s.open_face_picture(Source::Bytes(plain(30, 30, RED)));
        s.save_crew_member(false);
        assert!(form(&mut s).saving);
        s
    };
    for hire in [hiring, hiring_in_code] {
        // The question is open, and the picture comes in meanwhile.
        let mut s = waits(hire());
        s.leave_hire();
        assert!(s.crew_ui.editor.is_some() && !form(&mut s).saving);
        s.crew_pictures_tick();
        assert!(own(&s).photo().is_some() && saves_nothing(&s), "the person presses Hire again");

        // "Throw away", before the picture is open.
        let mut s = waits(hire());
        s.leave_hire();
        (crate::crew::hire_kept::FORM.close)(&mut s);
        assert!(s.crew_ui.editor.is_none());
        s.crew_pictures_tick();
        assert!(saves_nothing(&s));
    }
    // The phone's arrow goes back to the jobs.
    let mut s = waits(hiring());
    form(&mut s).on_form = true;
    s.hire_back();
    let back = form(&mut s);
    assert!(!back.on_form && !back.saving);
    s.crew_pictures_tick();
    assert!(saves_nothing(&s));
}

#[test]
fn a_picture_that_opens_says_so_and_moves_nothing_when_it_is_there() {
    let mut s = editing(crew());
    s.face_tab(true);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    let says = |rt: &Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Opening the picture…"));
    assert!(!says(&rt));
    change(&mut rt, |s| s.open_face_picture(Source::Bytes(plain(300, 200, RED))));
    assert!(says(&rt));
    let keys = ["crew-face-crop", "crew-face-choose", "crew-face-remove", "crew-face-sizes"];
    let places = keys.map(|key| rect(&rt, key));
    change(&mut rt, |s| _ = s.crew_pictures_tick());
    assert!(!says(&rt));
    assert_eq!(keys.map(|key| rect(&rt, key)), places);
}

#[test]
fn two_fingers_move_the_picture_and_a_second_one_does_not_make_it_jump() {
    use rune::TouchPhase::{Ended, Moved, Started};
    let mut s = editing(crew());
    choose(&mut s, plain(300, 300, RED));
    s.move_face_picture(|crop| crop.zoom_in_place(3.0));
    let mut rt = runtime_with(s, (1440.0, 900.0));
    rt.settle_all();
    rt.frame(0.048);
    let [x, y, w, h] = rect(&rt, "crew-face-crop");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let crop = |rt: &Runtime<State>| own(&rt.state).photo().expect("a photo").crop;
    let start = crop(&rt).at();

    let mut clock = 0.0;
    let mut touch = |rt: &mut Runtime<State>, id: u64, phase, x: f32, y: f32| {
        clock += 0.016;
        rt.touch(id, phase, x, y, clock);
        rt.frame(0.016);
    };
    touch(&mut rt, 1, Started, x - 50.0, y);
    for step in 1..=5 {
        touch(&mut rt, 1, Moved, x - 50.0 + 6.0 * step as f32, y);
    }
    let dragged = crop(&rt).at();
    assert!(dragged[0] - start[0] > 15.0, "one finger moves it: {start:?} {dragged:?}");
    touch(&mut rt, 2, Started, x + 50.0, y);
    assert_eq!(crop(&rt).at(), dragged, "it stays when the second one lands");
    for step in 1..=10 {
        let y = y + 4.0 * step as f32;
        touch(&mut rt, 1, Moved, x - 20.0, y);
        touch(&mut rt, 2, Moved, x + 50.0, y);
    }
    let moved = crop(&rt);
    assert!(moved.at()[1] - dragged[1] > 20.0, "it goes where the fingers go: {dragged:?} {moved:?}");
    assert!((moved.zoom() - 3.0).abs() < 0.1, "they kept their distance: {moved:?}");
    touch(&mut rt, 2, Ended, x + 50.0, y + 40.0);
    touch(&mut rt, 1, Ended, x - 20.0, y + 40.0);
}

#[test]
fn names_in_a_message_show_the_picture_and_are_drawn_again_when_it_changes() {
    const OTHER: &str = "bbbb";
    let (woke, wakes) = mpsc::channel();
    let mut s = crew();
    s.crew_faces = ui::crew_face::Faces::new(Arc::new(move || _ = woke.send(())));
    let wait = |s: &State, done: &dyn Fn(&State) -> bool| {
        while !done(s) {
            wakes.recv_timeout(Duration::from_secs(30)).expect("the pixels");
        }
    };
    let look = |s: &State| hooks(s, s.tokens(), &CardIn::NoTalk, ui::type_::sans(14.0, 400.0, 20.0)).mentions.expect("the names").key;
    let side = |s: &State| portrait(s, &s.crew.members[0]).map(|pixels| pixels.size().0);
    wait(&s, &|s| s.crew.members.iter().all(|m| portrait(s, m).is_some()));
    let character = look(&s);

    let has = |s: &mut State, mark: &str| _ = s.crew.members[0].rest.insert("picture".into(), json!(mark));
    has(&mut s, MARK);
    s.crew_faces.picture_landed(MARK, Some(plain(64, 64, RED)));
    wait(&s, &|s| s.crew_faces.picture_pixels(MARK).is_some());
    assert_eq!(side(&s), Some(64));
    let first = look(&s);
    assert_ne!(first, character);

    has(&mut s, OTHER);
    assert_ne!(look(&s), first, "the character is back until it is here");
    s.crew_faces.picture_landed(OTHER, Some(plain(32, 32, BLUE)));
    wait(&s, &|s| s.crew_faces.picture_pixels(OTHER).is_some());
    assert_eq!(side(&s), Some(32));
    assert!(look(&s) != first && look(&s) != character);
}

#[test]
fn a_refused_picture_is_said_where_the_person_is() {
    const TITLE: &str = "Rani couldn't be hired";
    let mut s = hiring_in_code();
    s.save_crew_member(false);
    reply(&mut s, WsRequestType::CrewPictureAdd, Err("internal"));
    assert_eq!(form(&mut s).error.as_deref(), Some(NOT_SENT));
    assert_eq!(told(&s, TITLE), None, "the form on screen says it");

    // Another tab is in front.
    s.save_crew_member(false);
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-9".into(), None));
    reply(&mut s, WsRequestType::CrewPictureAdd, Err("internal"));
    assert_eq!(told(&s, TITLE).as_deref(), Some(NOT_SENT));
    assert_eq!(form(&mut s).error.as_deref(), Some(NOT_SENT));

    // Its tab is closed.
    let mut s = hiring_in_code();
    s.save_crew_member(false);
    s.leave_code_tab("crew-hire");
    reply(&mut s, WsRequestType::CrewPictureAdd, Err("internal"));
    assert!(s.crew_ui.editor.is_none());
    assert_eq!(told(&s, TITLE).as_deref(), Some(NOT_SENT));
}

#[test]
fn a_browser_s_file_opens_from_its_choice_on_and_one_that_cannot_be_read_says_so() {
    let mut s = editing(crew());
    let comes = |s: &mut State, arrival: Arrival| {
        own(s).inbox.borrow_mut().push(arrival);
        s.crew_pictures_tick()
    };
    let file = |bytes: Vec<u8>| crate::composer_attach::ReadFile { size: bytes.len(), bytes, ..Default::default() };
    let chosen = |epoch| Arrival { epoch, reading: true, ..Arrival::default() };
    assert!(!comes(&mut s, Arrival::default()), "the picker was closed");
    assert!(comes(&mut s, chosen(1)) && own(&s).opens());
    assert!(comes(&mut s, Arrival { epoch: 1, failed: 1, ..Arrival::default() }));
    assert_eq!((own(&s).problem, own(&s).opens()), (Some(UNREADABLE), false));

    comes(&mut s, chosen(2));
    comes(&mut s, chosen(3));
    comes(&mut s, Arrival { epoch: 2, files: vec![file(plain(30, 30, RED))], ..Arrival::default() });
    assert!(own(&s).photo().is_none(), "another one was chosen after it");
    comes(&mut s, Arrival { epoch: 3, files: vec![file(plain(40, 20, BLUE))], ..Arrival::default() });
    assert_eq!(own(&s).photo().map(|photo| (photo.w, photo.h)), Some((40, 20)));
    assert_eq!(own(&s).problem, None);

    comes(&mut s, chosen(4));
    s.face_tab(false);
    comes(&mut s, Arrival { epoch: 4, files: vec![file(plain(30, 30, RED))], ..Arrival::default() });
    assert!(!own(&s).tab, "the character was picked since");
}

#[test]
fn a_pasted_picture_is_taken_with_the_words_it_brings_along() {
    let picture = rune::ClipboardImage::from_png(plain(30, 30, RED)).expect("a PNG");
    let with = |words: &str| rune::ClipboardContent::new(words).with_image(picture.clone());
    let mut s = editing(crew());
    assert!(s.paste_face_picture(&with("Mia at the sea")));
    assert!(s.crew_pictures_tick() && own(&s).photo().is_some());
    assert!(!s.paste_face_picture(&rune::ClipboardContent::new("Mia")));
    // The Name field takes words, and a picture's file name is none.
    assert!(brings_only_a_file(&with("")) && brings_only_a_file(&with("C:\\Pictures\\mia.png")));
    assert!(!brings_only_a_file(&with("Mia\tWriter")));
}

#[test]
fn a_file_dialog_answers_the_form_that_opened_it() {
    let mut s = hiring();
    let asked = own(&s).reads.clone();
    s.edit_crew_member(Some("mia"));
    s.face_picture_picked(&asked, Ok(Some("picture.png".into())));
    assert!(!own(&s).opens(), "Mia's form did not ask");
    let hire = s.crew_ui.code_tabs.left.as_ref().expect("the hire waits");
    assert!(hire.own.opens());
}
