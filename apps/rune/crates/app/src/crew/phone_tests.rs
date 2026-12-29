//! Settings → Your phone, by pressing. The computer is played by its frames and answers; nothing here
//! talks to Telegram, and the key is made up.

use std::time::Duration;

use rune::Runtime;
use troupe_protocol::ws::DeviceAccess;

use super::super::phone_scenes::{dina, told};
use super::super::phone_steps::HELLO;
use super::*;
use crate::crew;
use crate::crew_groups_tests::{disabled, live, says, tells};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap, tap_settled};

/// High enough for the whole page, so each button can be pressed.
const DESKTOP: (f32, f32) = (1440.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 2400.0);
const KEY: &str = "123456789:not-a-real-key-not-a-real-key-xxx";
const CONNECT: &str = "crew_messenger_connect";
const DISCONNECT: &str = "crew_messenger_disconnect";
const FIELD: &str = "crew-your-phone-key";
const PRESS: &str = "crew-your-phone-connect";

fn on(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(scene), size)
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn tick(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| {
        let now = s.now;
        s.crew_phone_tick(now, tx);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn paste(rt: &mut Runtime<State>, words: &str) {
    tap(rt, FIELD);
    rt.paste(words);
    rt.frame(0.1);
}

fn field(rt: &Runtime<State>) -> &str {
    &rt.state.crew_ui.phone.key.text
}

/// The payloads of the connects on the wire.
fn connects(s: &State) -> Vec<Value> {
    calls(s, CONNECT).into_iter().map(|(_, payload, _)| payload).collect()
}

/// The answer to a connect: the key is good, and the code works this much longer.
fn hello(rev: u64, left: u64) -> Value {
    let mut out = told(rev, "hello", &json!({}));
    let until = crate::ids::now_ms() as u64 + left;
    out["code"] = json!({"link": "https://t.me/kopi_arunika_crew_bot?start=K7QM3XPD", "typed": "K7QM3XPD", "until": until});
    out
}

fn top(rt: &Runtime<State>, key: &str) -> f32 {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect[1]
}

#[test]
fn of_a_whole_message_only_the_key_is_sent_and_it_is_gone_once_it_was_taken() {
    for size in [DESKTOP, PHONE] {
        let mut rt = on(crew::phone_steps_scene, size);
        assert!(disabled(&rt, PRESS), "there is nothing to connect with");
        paste(&mut rt, &format!("Done! Congratulations.\nUse this token to access the HTTP API:\n{KEY}\nKeep it secure."));
        tap(&mut rt, PRESS);
        assert_eq!(connects(&rt.state), [json!({"kind": "telegram", "key": KEY})]);
        assert_eq!(calls(&rt.state, CONNECT)[0].2, None, "nothing keeps it to send it again");
        assert!(says(&rt, "Asking Telegram…") && field(&rt) == KEY);

        update(&mut rt, |s| answer(s, CONNECT, Ok(hello(2, 600_000))));
        assert_eq!(field(&rt), "");
        assert!(!present(&rt, FIELD) && says(&rt, "K7QM3XPD"));
        let kept = serde_json::to_string(&rt.state.crew.record()).expect("the saved place");
        assert!(!kept.contains("not-a-real-key"));
        let with_key = rt.state.session.sync.sent.iter().filter(|sent| format!("{sent:?}").contains("not-a-real-key")).count();
        assert_eq!(with_key, 1, "only the request that carries it");
    }
}

#[test]
fn what_is_no_key_is_not_sent() {
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    paste(&mut rt, "123456789");
    tap(&mut rt, PRESS);
    assert!(connects(&rt.state).is_empty());
    assert!(tells(&rt, "That is not the whole key.") && field(&rt) == "123456789");
}

#[test]
fn a_refused_key_stays_in_the_field_with_what_to_do() {
    let cases = [
        ("CREW_MESSENGER_KEY_REFUSED", "Telegram doesn't know this key.", "Connect"),
        ("CREW_MESSENGER_IN_USE", "Another service already uses this contact.", "Connect"),
        ("CREW_MESSENGER_NO_LINE", "No connection right now.", "Try again"),
        ("REMOTE_POLICY_OFF", "Your administrator turned this off.", "Connect"),
        ("REMOTE_POLICY_VIEW_ONLY", "Your administrator lets other devices only look.", "Connect"),
    ];
    for (code, words, button) in cases {
        let mut rt = on(crew::phone_steps_scene, DESKTOP);
        paste(&mut rt, KEY);
        tap(&mut rt, PRESS);
        update(&mut rt, |s| answer(s, CONNECT, Err((code, "the host's own words"))));
        assert!(tells(&rt, words) && says(&rt, button), "{code}");
        assert!(!tells(&rt, "the host's own words") && field(&rt) == KEY, "{code}");
    }
}

#[test]
fn two_presses_send_one_command() {
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    paste(&mut rt, KEY);
    tap(&mut rt, PRESS);
    tap(&mut rt, PRESS);
    update(&mut rt, State::phone_connect);
    assert_eq!(connects(&rt.state).len(), 1);

    let mut rt = on(crew::phone_on_scene, DESKTOP);
    tap(&mut rt, "crew-your-phone-not-me");
    tap(&mut rt, "crew-your-phone-not-me");
    assert_eq!(calls(&rt.state, DISCONNECT).len(), 1);
}

#[test]
fn a_lost_link_keeps_what_was_typed_and_says_that_no_answer_came() {
    let mut s = live(crew::phone_steps_scene);
    s.crew_ui.phone.key = TextEdit::new(KEY);
    s.phone_connect();
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    s.begin();
    let ui = &s.crew_ui.phone;
    assert_eq!((ui.key.text.as_str(), ui.trouble, ui.asked()), (KEY, Some(Trouble::Lost), None));

    // Another computer gets nothing of it.
    s.crew.host = Some("another-host".into());
    s.begin();
    assert!(s.crew_ui.phone.key.text.is_empty() && s.crew_ui.phone.now.is_none());
}

#[test]
fn the_key_goes_when_the_page_is_left() {
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    paste(&mut rt, KEY);
    tick(&mut rt);
    assert_eq!(field(&rt), KEY);
    tap(&mut rt, "crew-settings-nav-initiative");
    tick(&mut rt);
    assert_eq!(field(&rt), "");
}

#[test]
fn a_code_runs_out_by_itself_and_a_new_one_needs_no_key() {
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    paste(&mut rt, KEY);
    tap(&mut rt, PRESS);
    update(&mut rt, |s| answer(s, CONNECT, Ok(hello(2, 400))));
    tick(&mut rt);
    assert!(says(&rt, "Waiting for your hello…") && tells(&rt, "The code works until "));
    std::thread::sleep(Duration::from_millis(450));
    tick(&mut rt);
    assert!(says(&rt, "The code is too old.") && !says(&rt, "K7QM3XPD"));
    tap(&mut rt, "crew-your-phone-new-code");
    assert_eq!(connects(&rt.state).last(), Some(&json!({"kind": "telegram"})));
}

#[test]
fn a_page_that_was_opened_again_has_no_code() {
    let mut rt = on(crew::phone_hello_scene, DESKTOP);
    assert!(says(&rt, "K7QM3XPD"));
    tap(&mut rt, "crew-settings-nav-approvals");
    tick(&mut rt);
    tap(&mut rt, "crew-settings-nav-your-phone");
    assert!(!says(&rt, "K7QM3XPD") && present(&rt, "crew-your-phone-new-code"));
    assert!(!says(&rt, "The code is too old."), "nobody saw it end");
}

#[test]
fn of_an_answer_and_the_watch_the_newer_one_counts() {
    let asked = || {
        let mut s = live(crew::phone_steps_scene);
        s.crew_ui.phone.key = TextEdit::new(KEY);
        s.phone_connect();
        s
    };
    let state = |s: &State| s.crew_ui.phone.now.as_ref().map(|now| now.state);
    // The watch first, then the answer with the code.
    let mut s = asked();
    s.crew_phone_watched(&told(5, "hello", &json!({})), true);
    answer(&mut s, CONNECT, Ok(hello(6, 600_000)));
    assert!(s.crew_ui.phone.code.is_some());
    // An older frame after it changes nothing.
    s.crew_phone_watched(&told(5, "hello", &json!({})), true);
    s.crew_phone_watched(&told(4, "none", &json!({})), true);
    assert!(state(&s) == Some(CrewMessengerState::Hello) && s.crew_ui.phone.code.is_some());
    // A newer one is another device's new code.
    s.crew_phone_watched(&told(7, "hello", &json!({})), true);
    assert!(s.crew_ui.phone.code.is_none());

    // Somebody said hello before the answer came.
    let mut s = asked();
    s.crew_phone_watched(&told(9, "on", &dina()), true);
    answer(&mut s, CONNECT, Ok(hello(6, 600_000)));
    assert!(state(&s) == Some(CrewMessengerState::On) && s.crew_ui.phone.code.is_none());
}

#[test]
fn a_step_that_is_done_moves_nothing() {
    for size in [DESKTOP, PHONE] {
        let mut rt = on(crew::phone_steps_scene, size);
        let tops = |rt: &Runtime<State>| (top(rt, "crew-your-phone-paste"), top(rt, HELLO));
        let before = tops(&rt);
        paste(&mut rt, KEY);
        tap(&mut rt, PRESS);
        assert_eq!(tops(&rt), before, "asking, {size:?}");
        update(&mut rt, |s| answer(s, CONNECT, Ok(hello(2, 600_000))));
        assert_eq!(tops(&rt), before, "the third step opened, {size:?}");
        update(&mut rt, |s| s.crew_phone_watched(&told(3, "on", &dina()), true));
        assert!(says(&rt, "Connected with Dina (@dina_kopi)"));
        assert_eq!(tops(&rt), before, "connected, {size:?}");
    }
}

#[test]
fn a_phone_has_a_button_where_a_computer_has_a_code_to_scan() {
    let codes = ["crew-your-phone-helper-qr", "crew-your-phone-page-qr", "crew-your-phone-hello-qr"];
    let rt = on(crew::phone_hello_scene, DESKTOP);
    assert!(codes.iter().all(|key| present(&rt, key)));
    let mut rt = on(crew::phone_hello_scene, PHONE);
    assert!(!codes.iter().any(|key| present(&rt, key)));
    tap(&mut rt, "crew-your-phone-helper");
    assert_eq!(rt.take_url_requests(), ["https://t.me/BotFather"]);
    tap(&mut rt, "crew-your-phone-open");
    assert_eq!(rt.take_url_requests(), ["https://t.me/kopi_arunika_crew_bot?start=K7QM3XPD"]);
}

#[test]
fn a_device_that_may_not_approve_sees_it_and_may_only_end_it() {
    for size in [DESKTOP, PHONE] {
        let rt = on(crew::phone_not_allowed_scene, size);
        assert!(says(&rt, "This device may not connect a phone. Do it on your computer."));
        assert!(!present(&rt, FIELD) && !present(&rt, "crew-your-phone-disconnect"));

        let mut s = live(crew::phone_elsewhere_scene);
        s.crew_ui.approvals.view_only = true;
        let rt = runtime_with(s, size);
        assert!(disabled(&rt, "crew-your-phone-here"));
        assert!(!disabled(&rt, "crew-your-phone-disconnect") && !disabled(&rt, "crew-your-phone-tells"));

        let mut s = live(crew::phone_on_scene);
        s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
        let rt = runtime_with(s, size);
        assert!(says(&rt, "Connected with Dina (@dina_kopi)") && says(&rt, "This device can only look."));
        assert!(["disconnect", "not-me", "tells"].iter().all(|key| disabled(&rt, &format!("crew-your-phone-{key}"))));
    }
    // The computer says so before this device knew.
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    paste(&mut rt, KEY);
    tap(&mut rt, PRESS);
    update(&mut rt, |s| answer(s, CONNECT, Err(("APPROVE_NOT_ALLOWED", ""))));
    assert!(says(&rt, "This device may not connect a phone. Do it on your computer.") && !present(&rt, FIELD));
}

#[test]
fn where_the_administrator_turned_it_off_only_the_end_is_left() {
    let rt = on(crew::phone_turned_off_scene, DESKTOP);
    assert!(says(&rt, "Your administrator turned this off.") && !present(&rt, FIELD));
    assert!(!disabled(&rt, "crew-your-phone-disconnect") && !present(&rt, "crew-your-phone-tells"));
}

#[test]
fn disconnect_asks_first_and_that_is_not_me_ends_it_at_once() {
    let mut rt = on(crew::phone_on_scene, DESKTOP);
    assert!(says(&rt, "Lost your phone? Press Disconnect here. Then look through your chats and skills."));
    tap_settled(&mut rt, "crew-your-phone-disconnect");
    assert!(calls(&rt.state, DISCONNECT).is_empty() && present(&rt, "crew-your-phone-ask-dialog"));
    assert!(rt.state.close_crew_sheet() && !rt.state.crew_ui.phone.asking, "Back answers no");
    update(&mut rt, |s| s.crew_ui.phone.asking = true);
    tap_settled(&mut rt, "confirm");
    assert_eq!(calls(&rt.state, DISCONNECT).len(), 1);
    let mut left = told(4, "none", &json!({}));
    left["keyLeft"] = json!(true);
    update(&mut rt, |s| answer(s, DISCONNECT, Ok(left)));
    assert!(present(&rt, FIELD) && tells(&rt, "Your computer couldn't throw the old key away."));
    assert!(!present(&rt, "crew-your-phone-goes-on"), "the computer did not say so");

    let mut rt = on(crew::phone_on_scene, DESKTOP);
    tap(&mut rt, "crew-your-phone-not-me");
    assert_eq!(calls(&rt.state, DISCONNECT).len(), 1);
    update(&mut rt, |s| answer(s, DISCONNECT, Ok(told(4, "none", &json!({})))));
    assert!(says(&rt, "Make a new key: send BotFather /token, then paste the new one."));
}

#[test]
fn what_leaves_the_computer_is_said_before_the_key_and_beside_the_switch() {
    const REQUEST: &str = "When somebody needs you, the whole request goes there: the mail, the command or the question.";
    for size in [DESKTOP, PHONE] {
        let rt = on(crew::phone_steps_scene, size);
        assert!(tells(&rt, REQUEST) && tells(&rt, "is kept by Telegram too"));
        assert!(top(&rt, "crew-your-phone-leaves") < top(&rt, FIELD));
        let rt = on(crew::phone_on_scene, size);
        assert!(tells(&rt, REQUEST) && tells(&rt, "What a job or a routine brings goes there too, and so do files that your crew makes or an answer links."));
    }
}

#[test]
fn what_was_begun_from_the_phone_is_told_after_either_end_and_moves_nothing_later() {
    const GOES_ON: &str = "What was begun from there goes on. Stop it in the chat.";
    let gone = || {
        let mut gone = told(4, "none", &json!({}));
        gone["goesOn"] = json!(true);
        gone
    };
    for (size, not_me) in [(DESKTOP, true), (PHONE, false)] {
        let mut rt = on(crew::phone_on_scene, size);
        if not_me {
            tap(&mut rt, "crew-your-phone-not-me");
        } else {
            update(&mut rt, |s| s.phone_disconnect(PhoneCall::Disconnect));
        }
        assert!(!says(&rt, GOES_ON), "nobody knows it yet");
        update(&mut rt, |s| answer(s, DISCONNECT, Ok(gone())));
        assert!(says(&rt, GOES_ON));
        let before = top(&rt, HELLO);
        paste(&mut rt, KEY);
        tap(&mut rt, PRESS);
        update(&mut rt, |s| answer(s, CONNECT, Ok(hello(5, 600_000))));
        assert!(says(&rt, GOES_ON));
        assert_eq!(top(&rt, HELLO), before);
        tap(&mut rt, "crew-your-phone-start-over");
        update(&mut rt, |s| answer(s, DISCONNECT, Ok(told(6, "none", &json!({})))));
        assert!(!says(&rt, GOES_ON), "nothing was begun since");
    }
}

#[test]
fn a_contact_that_went_elsewhere_or_was_blocked_is_taken_back_without_a_key() {
    let cases: [(fn(&mut State), &str); 2] = [(crew::phone_elsewhere_scene, "here"), (crew::phone_blocked_scene, "again")];
    for (scene, button) in cases {
        let mut rt = on(scene, PHONE);
        tap(&mut rt, &format!("crew-your-phone-{button}"));
        assert_eq!(connects(&rt.state), [json!({"kind": "telegram"})]);
        update(&mut rt, |s| answer(s, CONNECT, Ok(told(2, "on", &dina()))));
        assert!(says(&rt, "Connected with Dina (@dina_kopi)"));
    }
}

#[test]
fn a_key_that_was_taken_back_is_asked_for_under_the_connection() {
    let mut s = live(crew::phone_on_scene);
    s.crew_phone_watched(&told(2, "refused", &dina()), true);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Telegram doesn't take the key any more. Paste a new one."));
    paste(&mut rt, KEY);
    tap(&mut rt, PRESS);
    assert_eq!(connects(&rt.state), [json!({"kind": "telegram", "key": KEY})]);
}

#[test]
fn the_switch_says_whether_the_crew_tells_there() {
    let mut rt = on(crew::phone_on_scene, DESKTOP);
    tap(&mut rt, "crew-your-phone-tells");
    let sent = calls(&rt.state, "crew_messenger_set");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"tells": false}));
    assert!(!rt.state.crew_ui.phone.tells());
    update(&mut rt, |s| answer(s, "crew_messenger_set", Err(("CREW_WRITE_FAILED", ""))));
    assert!(rt.state.crew_ui.phone.tells() && tells(&rt, "Your computer couldn't save it."));
}

#[test]
fn a_computer_that_does_not_offer_it_shows_nothing_of_it() {
    let look = |offered: bool| {
        let mut s = live(crew::apps_all_scene);
        s.mcp_ui.catalog.query = TextEdit::new("telegram");
        if offered {
            s.crew_phone_watched(&told(1, "none", &json!({})), false);
        } else {
            s.crew_phone_refused(&WsError { code: "unsupported".into(), message: String::new(), details: None });
        }
        runtime_with(s, DESKTOP)
    };
    let rt = look(false);
    assert!(!present(&rt, "crew-settings-nav-your-phone") && !present(&rt, "crew-apps-your-phone"));

    let mut rt = look(true);
    assert!(present(&rt, "crew-settings-nav-your-phone") && says(&rt, "Telegram, to write with your crew"));
    tap(&mut rt, "crew-apps-your-phone-open");
    assert!(present(&rt, "crew-your-phone-page") && present(&rt, FIELD));

    // The page was open already: an older computer answers with its Crew view.
    update(&mut rt, |s| s.crew_phone_watched(&json!({"members": [], "groups": []}), false));
    assert!(says(&rt, "Update Troupe on your computer to write with your crew from Telegram."));
    assert!(!present(&rt, FIELD) && !present(&rt, "crew-settings-nav-your-phone"));
}

#[test]
fn what_the_computer_can_not_read_is_asked_for_again() {
    let mut rt = on(crew::phone_steps_scene, DESKTOP);
    let watches = |s: &State| {
        let of = |sent: &&client::ws::Command| matches!(sent, client::ws::Command::Watch { scope, .. } if scope == messenger::SCOPE);
        s.session.sync.sent.iter().filter(of).count()
    };
    update(&mut rt, |s| {
        s.crew_ui.phone = PhoneUi::default();
        s.crew_phone_refused(&WsError { code: "CREW_MESSENGER_UNAVAILABLE".into(), message: String::new(), details: None });
    });
    tick(&mut rt);
    tick(&mut rt);
    assert_eq!(watches(&rt.state), 1, "one watch for a link");
    assert!(tells(&rt, "Your computer can't read what it knows about Telegram."));
    tap(&mut rt, "crew-your-phone-unread-retry");
    tick(&mut rt);
    assert_eq!(watches(&rt.state), 2);
}

#[test]
fn todays_line_is_put_away_for_one_reason_and_comes_back_for_another() {
    for size in [DESKTOP, PHONE] {
        let mut rt = on(crew::today_phone_broken_scene, size);
        assert!(says(&rt, "Telegram stopped working. The key is not valid any more."));
        tap(&mut rt, "crew-today-phone-hide");
        assert!(!present(&rt, "crew-today-phone"));
        assert_eq!(rt.state.crew.record().messenger_put_away.as_deref(), Some("refused"), "after a reload too");
        update(&mut rt, |s| s.crew_phone_watched(&told(2, "blocked", &dina()), true));
        assert!(says(&rt, "Your crew can't reach you in Telegram."));
        // What repairs itself is not told.
        update(&mut rt, |s| s.crew_phone_watched(&told(3, "no_line", &dina()), true));
        assert!(!present(&rt, "crew-today-phone"));
        // It worked in between, so the first reason is a new one.
        update(&mut rt, |s| s.crew_phone_watched(&told(4, "on", &dina()), true));
        tick(&mut rt);
        update(&mut rt, |s| s.crew_phone_watched(&told(5, "refused", &dina()), true));
        assert!(present(&rt, "crew-today-phone"));
        tap(&mut rt, "crew-today-phone-fix");
        assert!(present(&rt, "crew-your-phone-page"));
    }
}

#[test]
fn todays_line_stays_away_after_a_restart() {
    let mut rt = on(crew::today_phone_broken_scene, DESKTOP);
    tap(&mut rt, "crew-today-phone-hide");
    let saved = rt.state.crew.record();
    let mut s = live(crew::today_phone_broken_scene);
    s.crew.hydrate(saved);
    let mut rt = runtime_with(s, DESKTOP);
    tick(&mut rt);
    assert!(!present(&rt, "crew-today-phone"), "the same reason");
    update(&mut rt, |s| s.crew_phone_watched(&told(2, "elsewhere", &dina()), true));
    assert!(says(&rt, "Telegram goes to another computer now."));
}

#[test]
fn todays_line_stands_between_a_pause_and_the_headline() {
    let mut s = live(crew::today_phone_broken_scene);
    s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
    let rt = runtime_with(s, DESKTOP);
    let tops = ["crew-record-banner", "crew-today-phone", "crew-today-headline"].map(|key| top(&rt, key));
    assert!(tops.is_sorted(), "{tops:?}");
}
