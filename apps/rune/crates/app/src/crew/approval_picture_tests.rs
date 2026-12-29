//! The files on a request's card: nothing moves when one comes, a yes is for the ones that were
//! drawn, and what the card can't show it says.

use client::ws::{Command, Output};
use model::crew_sources::Source;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::MOMENT;
use super::super::approval_picture_scenes::{self as scenes, came, file, post};
use super::super::group_picture_scenes::SHELF;
use crate::crew_approval_guard_tests::{look, wait};
use crate::crew_approvals_tests::requests_frame;
use crate::crew_rooms_tests::{rect, rest, says};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// Half of a window of this size is a narrow pane of Code.
const SPLIT: (f32, f32) = (1024.0, 768.0);

const FRAME: &str = "crew-approval-picture-perm-mia";
const PRESS: &str = "crew-approval-picture-open-perm-mia";
const SHOWN: &str = "crew-approval-picture-shown-perm-mia";
const NEW: &str = "crew-approval-picture-new-perm-mia";
const SEND: &str = "crew-approval-send-perm-mia";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = runtime_with(s, size);
    rest(&mut rt);
    rt
}

fn change(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
}

/// The computer's list with these files on Mia's request.
fn hear(s: &mut State, files: &Value) {
    s.apply(requests_frame(json!([post(files)])));
}

/// What the button is called.
fn yes(rt: &Runtime<State>, id: &str) -> String {
    let key = format!("crew-approval-send-{id}");
    let all = rt.elements();
    let button = all.iter().find(|e| e.key.as_deref() == Some(&key) && !e.exiting).expect("a yes");
    all.iter().filter(|e| !e.exiting && e.path.starts_with(&button.path)).find_map(|e| e.text.clone()).unwrap_or_default()
}

/// The answers that left through the chat or for it, oldest first, with their calls.
fn answers(s: &State) -> Vec<(u64, Value)> {
    let answer = |c: &Command| match c {
        Command::Call { call, kind: WsRequestType::RespondPermission, payload, .. } => Some((*call, payload.clone())),
        _ => None,
    };
    s.session.sync.sent.iter().filter_map(answer).collect()
}

/// The files that the last answer was for.
fn answered_for(s: &State) -> Value {
    answers(s).last().expect("an answer").1["seenFiles"].clone()
}

/// The computer says that the last yes did not count.
fn refuse(rt: &mut Runtime<State>, code: &str) {
    let call = answers(&rt.state).last().expect("an answer").0;
    let result = Err(WsError { code: code.into(), message: "A file was changed.".into(), details: None });
    change(rt, |s| s.apply(Output::Reply { call, result }));
}

/// Where the parts of the card of `id` are that anybody reads or presses.
fn places(rt: &Runtime<State>, id: &str) -> Vec<(String, [f32; 4])> {
    let keys = ["title", "picture", "send", "edit", "reject"].map(|part| format!("crew-approval-{part}-{id}"));
    keys.into_iter().filter(|key| present(rt, key)).map(|key| (key.clone(), rect(rt, &key))).collect()
}

/// `change` moves nothing on the card, on any frame after it.
fn stays(rt: &mut Runtime<State>, id: &str, what: &str, make: impl FnOnce(&mut State)) {
    let before = places(rt, id);
    assert!(before.len() >= 4, "{what}: a card with a frame and buttons: {before:?}");
    change(rt, make);
    for frame in 0..30 {
        rt.frame(if frame < 10 { 0.016 } else { 0.05 });
        assert_eq!(places(rt, id), before, "{what}, frame {frame}");
    }
}

fn many_coming(s: &mut State) {
    scenes::many_scene(s);
    s.session.chat.images = None;
    let ids = ["weekend", "beans", "label-front", "label-back"].map(|id| file(id, "reading"));
    hear(s, &json!(ids));
}

fn panel_coming(s: &mut State) {
    scenes::panel_scene(s);
    s.session.chat.images = None;
    hear(s, &json!([file("weekend", "reading")]));
}

#[test]
fn nothing_on_the_card_moves_when_the_picture_lands() {
    for (scene, size) in [
        (scenes::coming_scene as fn(&mut State), DESKTOP),
        (scenes::coming_scene, PHONE),
        (many_coming, DESKTOP),
        (many_coming, PHONE),
        (panel_coming, SPLIT),
    ] {
        let mut rt = drawn(scene, size);
        assert!(!present(&rt, SHOWN), "nothing is here yet");
        let request = rt.state.crew_ui.approvals.get("perm-mia").expect("a request");
        let ids: Vec<String> = request.files.iter().map(|file| file.id.clone()).collect();
        stays(&mut rt, "perm-mia", &format!("the picture came at {size:?}"), |s| {
            hear(s, &json!(ids.iter().map(|id| file(id, "ready")).collect::<Vec<_>>()));
            for id in &ids {
                came(s, "perm-mia", id, SHELF);
            }
        });
        assert!(present(&rt, SHOWN), "it is there at {size:?}");
    }
}

#[test]
fn a_picture_that_takes_long_says_so_after_a_moment_and_moves_nothing() {
    const COMING: &str = "This picture is still on its way.";
    for size in [DESKTOP, PHONE] {
        // What a card shows whose picture nobody answered yet.
        let mut rt = drawn(scenes::coming_scene, size);
        look(&mut rt);
        assert!(!says(&rt, COMING) && !says(&rt, "could not be read"), "quiet in the first moment at {size:?}");

        let mut rt = drawn(many_coming, size);
        look(&mut rt);
        assert!(!says(&rt, COMING));
        let before = places(&rt, "perm-mia");
        rt.frame(MOMENT + 0.1);
        look(&mut rt);
        assert!(says(&rt, COMING), "at {size:?}");
        assert_eq!(places(&rt, "perm-mia"), before);
        change(&mut rt, |s| {
            hear(s, &json!([file("weekend", "ready")]));
            came(s, "perm-mia", "weekend", SHELF);
        });
        look(&mut rt);
        assert!(!says(&rt, COMING), "still on its way at {size:?}");
        assert!(present(&rt, SHOWN), "not there at {size:?}");
    }
}

#[test]
fn the_frame_has_the_size_of_its_place_and_the_picture_lies_whole_in_it() {
    let size = |rt: &Runtime<State>, id: &str| {
        let [_, _, w, h] = rect(rt, &format!("crew-approval-picture-{id}"));
        [w.round(), h.round()]
    };
    let inside = |rt: &Runtime<State>, id: &str| {
        let ([x, y, w, h], [fx, fy, fw, fh]) = (rect(rt, &format!("crew-approval-picture-shown-{id}")), rect(rt, &format!("crew-approval-picture-{id}")));
        x >= fx - 0.5 && y >= fy - 0.5 && x + w <= fx + fw + 0.5 && y + h <= fy + fh + 0.5 && w > 0.0 && h > 0.0
    };
    let places: [(fn(&mut State), &str); 4] = [
        (scenes::picture_scene, "perm-mia"),
        (scenes::today_scene, "perm-raka"),
        (scenes::group_scene, "perm-raka"),
        (code_chat, "perm-mia"),
    ];
    for (scene, id) in places {
        let rt = drawn(scene, DESKTOP);
        assert_eq!(size(&rt, id), [168.0, 210.0]);
        assert!(inside(&rt, id));
        let words = rect(&rt, &format!("crew-approval-send-{id}"));
        assert!(words[1] >= rect(&rt, &format!("crew-approval-picture-{id}"))[1] + 210.0, "the buttons are under it");

        let rt = drawn(scene, PHONE);
        let [width, height] = size(&rt, id);
        assert_eq!(height, 210.0);
        assert!(width > 250.0, "as wide as the words: {width}");
        assert!(inside(&rt, id));
    }
    let rt = drawn(scenes::panel_scene, SPLIT);
    assert_eq!(size(&rt, "perm-mia"), [72.0, 90.0]);
    assert!(inside(&rt, "perm-mia"));
}

fn code_chat(s: &mut State) {
    super::super::code_tab_scenes::in_code(s, scenes::picture_scene);
    s.show_home_chat_in_code("crew-mia");
}

#[test]
fn an_older_computer_has_the_card_it_always_had() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::approval_chat_scene, size);
        assert!(!present(&rt, FRAME));
        wait(&mut rt);
        tap(&mut rt, SEND);
        let (_, payload) = answers(&rt.state).pop().expect("an answer");
        assert!(payload.get("seenFiles").is_none(), "it refuses what it does not know");
    }
}

#[test]
fn a_yes_names_the_files_that_were_on_the_card_and_no_others() {
    let mut rt = drawn(scenes::picture_scene, DESKTOP);
    wait(&mut rt);
    // The new list is here, and nobody saw it yet.
    change(&mut rt, |s| {
        hear(s, &json!([file("weekend-2", "ready")]));
        s.crew_approval_act("perm-mia", model::crew_requests::Act::Allow);
    });
    assert_eq!(answered_for(&rt.state), json!(["weekend"]));
}

#[test]
fn a_yes_names_those_that_have_no_frame_too() {
    let mut rt = drawn(scenes::picture_scene, DESKTOP);
    change(&mut rt, |s| hear(s, &json!([file("weekend", "ready"), file("prices", "nameOnly"), file("menu", "tooBig")])));
    wait(&mut rt);
    tap(&mut rt, SEND);
    assert_eq!(answered_for(&rt.state), json!(["weekend", "prices", "menu"]));
}

#[test]
fn a_rule_names_them_as_well() {
    let rules = |s: &State| -> Vec<Value> {
        let sent = s.session.sync.sent.iter();
        sent.filter_map(|c| match c {
            Command::RawCall { kind, payload, .. } if kind == "crew_rule_from_request" => Some(payload.clone()),
            _ => None,
        })
        .collect()
    };
    for (files, has) in [(json!([file("weekend", "ready")]), true), (json!([]), false)] {
        let mut rt = drawn(scenes::picture_scene, DESKTOP);
        change(&mut rt, |s| {
            let mut entry = post(&files);
            entry["alwaysAsks"] = Value::Null;
            s.crew_ui.approvals.always_asks.clear();
            s.apply(requests_frame(json!([entry])));
        });
        wait(&mut rt);
        tap(&mut rt, "crew-approval-rule-switch-perm-mia");
        tap(&mut rt, SEND);
        let payload = rules(&rt.state).pop().expect("a rule");
        assert_eq!(payload.get("seenFiles").is_some(), has, "{payload}");
    }
}

#[test]
fn a_yes_that_did_not_count_is_told_in_the_frame_and_the_buttons_stay_and_wait() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::picture_scene, size);
        wait(&mut rt);
        let before = places(&rt, "perm-mia");
        tap(&mut rt, SEND);
        assert_eq!(answers(&rt.state).len(), 1);
        let mut new = file("weekend-2", "ready");
        new["changed"] = json!(true);
        change(&mut rt, |s| {
            hear(s, &json!([new]));
            came(s, "perm-mia", "weekend-2", SHELF);
        });
        refuse(&mut rt, "CREW_FILE_CHANGED");
        look(&mut rt);
        assert!(present(&rt, NEW), "it says so at {size:?}");
        assert!(rt.state.toasts.visible().is_empty(), "and nowhere else");
        assert!(!says(&rt, "A file was changed."), "not in the computer's words under it");
        let sure = |places: Vec<(String, [f32; 4])>| -> Vec<_> { places.into_iter().filter(|(key, _)| !key.contains("picture")).collect() };
        assert_eq!(sure(places(&rt, "perm-mia")), sure(before.clone()), "the buttons stay at {size:?}");
        if size == DESKTOP {
            assert_eq!(places(&rt, "perm-mia"), before);
        }

        tap(&mut rt, SEND);
        assert_eq!(answers(&rt.state).len(), 1, "a second press right after it is for nothing");
        wait(&mut rt);
        tap(&mut rt, SEND);
        assert_eq!(answers(&rt.state).len(), 2);
        assert_eq!(answered_for(&rt.state), json!(["weekend-2"]));
        assert_eq!(yes(&rt, "perm-mia"), "Post");
    }
}

#[test]
fn a_file_that_only_came_to_be_read_holds_no_button_back() {
    let mut rt = drawn(scenes::coming_scene, DESKTOP);
    change(&mut rt, |s| hear(s, &json!([file("weekend", "reading")])));
    wait(&mut rt);
    change(&mut rt, |s| hear(s, &json!([file("weekend", "ready")])));
    look(&mut rt);
    tap(&mut rt, SEND);
    assert_eq!(answers(&rt.state).len(), 1);
}

#[test]
fn what_the_card_cannot_show_it_says_and_the_yes_too() {
    let cases: [(fn(&mut State), &str); 2] = [
        (scenes::unreadable_scene, "This picture could not be read. Look at it before you say yes."),
        (scenes::online_scene, "This picture is on the internet:"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, words) in cases {
            let rt = drawn(scene, size);
            assert!(says(&rt, words), "{words}");
            assert_eq!(yes(&rt, "perm-mia"), "Post anyway");
        }
        // The buttons are where they are with a picture that shows.
        let (plain, none) = (drawn(scenes::picture_scene, size), drawn(scenes::unreadable_scene, size));
        assert_eq!(places(&plain, "perm-mia"), places(&none, "perm-mia"));
    }
}

#[test]
fn the_address_of_a_picture_on_the_internet_is_opened_only_after_a_question() {
    let mut rt = drawn(scenes::online_scene, DESKTOP);
    assert!(rt.state.session.chat.link_confirm.is_none(), "nothing asks for it by itself");
    tap(&mut rt, PRESS);
    assert!(rt.state.session.chat.link_confirm.is_some());
}

#[test]
fn an_address_has_a_line_of_its_own_and_keeps_its_name() {
    for size in [DESKTOP, PHONE, (320.0, 640.0)] {
        let rt = drawn(scenes::online_scene, size);
        let [before, address] = ["says", "place"].map(|part| rect(&rt, &format!("crew-approval-picture-{part}-perm-mia")));
        let frame = rect(&rt, FRAME);
        assert!(address[3] < 25.0 && address[1] >= before[1] + before[3], "one line under the sentence at {size:?}");
        assert!(address[0] >= frame[0] && address[0] + address[2] <= frame[0] + frame[2], "in the frame at {size:?}");
        assert!(says(&rt, "Look at it before you say yes.") && says(&rt, "weekend.png"));
        let all = rt.elements();
        let link = all.iter().find(|e| e.key.as_deref() == Some(PRESS)).expect("the frame");
        assert_eq!(link.label.as_deref(), Some("This picture is on the internet: kopiarunika.example/weekend.png. Look at it before you say yes."));
    }
}

#[test]
fn a_picture_this_device_cannot_read_is_no_picture() {
    let mut rt = drawn(scenes::coming_scene, DESKTOP);
    let key = Source::Asked { request: "perm-mia".into(), file: "weekend".into() }.key();
    stays(&mut rt, "perm-mia", "no picture came", |s| super::super::group_file_scenes::here(s, &key, None));
    assert!(says(&rt, "This picture could not be read."));
    assert_eq!(yes(&rt, "perm-mia"), "Post anyway");
    tap(&mut rt, PRESS);
    let store = rt.state.session.chat.images.clone().expect("a store");
    assert_eq!(store.take_wanted().files, [key], "Try again asks for it");
    assert_eq!(yes(&rt, "perm-mia"), "Post");
}

#[test]
fn what_goes_along_has_its_name_on_one_line() {
    for (scene, size, words) in [
        (scenes::many_scene as fn(&mut State), DESKTOP, "Goes along (4)"),
        (scenes::many_scene, PHONE, "Goes along (4)"),
        (scenes::picture_scene, DESKTOP, "Goes along"),
    ] {
        let rt = drawn(scene, size);
        let all = rt.elements();
        let name = all.iter().find(|e| e.text.as_deref() == Some(words) && !e.exiting).expect("the name of the line");
        let room = rune::text::measure(words, &[], ui::type_::sans(14.0, 400.0, 22.0), None).0;
        assert!(name.rect[3] < 30.0 && name.rect[2] >= room, "{words} at {size:?}: {:?}", name.rect);
    }
}

#[test]
fn several_have_arrows_and_the_card_counts_what_was_seen() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::many_scene, size);
        let seen = |rt: &Runtime<State>, n: u8| says(rt, &format!("4 pictures. You have seen {n}."));
        assert!(says(&rt, "1 of 4") && seen(&rt, 1));
        let before = places(&rt, "perm-mia");
        for at in 2..=4 {
            tap(&mut rt, "crew-approval-picture-next-perm-mia");
            assert!(says(&rt, &format!("{at} of 4")) && seen(&rt, at));
            assert_eq!(places(&rt, "perm-mia"), before);
        }
        tap(&mut rt, "crew-approval-picture-next-perm-mia");
        assert!(says(&rt, "4 of 4"), "it does not go round");
        tap(&mut rt, "crew-approval-picture-before-perm-mia");
        assert!(says(&rt, "3 of 4") && seen(&rt, 4));
        assert!(rt.state.session.chat.lightbox.is_none(), "an arrow opens nothing");
    }
}

#[test]
fn one_that_is_not_here_yet_was_not_seen() {
    let rt = drawn(many_coming, DESKTOP);
    assert!(says(&rt, "4 pictures. You have seen 0."));
}

#[test]
fn a_press_opens_it_large_and_the_card_keeps_it() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::picture_scene, size);
        tap(&mut rt, PRESS);
        let opened = rt.state.session.chat.lightbox.as_ref().map(|viewer| viewer.images[0].source.key().to_owned());
        assert_eq!(opened, Some(Source::Asked { request: "perm-mia".into(), file: "weekend".into() }.key()));
        assert!(present(&rt, SHOWN), "the same picture is still on the card");
    }
}

#[test]
fn a_pdf_has_its_first_page_in_the_frame() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(scenes::pdf_scene, size);
        let ([_, _, _, height], [_, _, _, frame]) = (rect(&rt, SHOWN), rect(&rt, FRAME));
        assert!(height > 100.0 && height <= frame);
        assert_eq!(yes(&rt, "perm-mia"), "Send");
    }
}

#[test]
fn a_picture_changed_after_the_yes_is_told_until_it_is_put_away() {
    const CHANGED: &str = "crew-approval-changed-after-perm-mia";
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::after_scene, size);
        assert!(present(&rt, CHANGED));
        assert!(says(&rt, "The picture was changed after you said yes. Check the post."));
        if size == PHONE {
            let [row, words, dismiss] = ["crew-approval-result-perm-mia", CHANGED, "crew-approval-dismiss-perm-mia"].map(|key| rect(&rt, key));
            assert!(words[1] >= dismiss[1] + dismiss[3], "under the row, not beside \"Dismiss\"");
            assert!(words[2] >= row[2] - 31.0, "over the whole width: {words:?} in {row:?}");
        }
        change(&mut rt, |s| s.open_crew_page(model::crew::CrewPage::Today));
        for _ in 0..4 {
            wait(&mut rt);
            rt.frame(super::super::approvals::RESULT_SECS);
        }
        look(&mut rt);
        assert!(present(&rt, CHANGED), "it stays on Today");
        tap(&mut rt, "crew-approval-dismiss-perm-mia");
        rest(&mut rt);
        assert!(!present(&rt, CHANGED));
    }
}

#[test]
fn a_card_with_everything_says_everything() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(scenes::checks_scene, size);
        let bottom = |key: &str| rect(&rt, key)[1] + rect(&rt, key)[3];
        assert!(bottom("crew-approval-picture-perm-raka") <= rect(&rt, "crew-approval-checks-perm-raka")[1], "the finding is under the picture");
        assert!(bottom("crew-approval-checks-perm-raka") <= rect(&rt, "crew-approval-send-perm-raka")[1], "and over the buttons");
        assert_eq!(yes(&rt, "perm-raka"), "Post anyway");
    }
}
