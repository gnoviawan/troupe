//! The card of a job that a teammate goes on with until it is done: where it stands in each kind of
//! chat, what its buttons ask of the computer, and that it says nothing the computer did not.

use client::ws::{Command, Output};
use model::crew::{CrewPage, WorkspaceMode};
use model::crew_requests::Heard;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType, WsWatchName};

use crate::crew::{group_silent_scene, until_at_end, until_at_work as at_work, until_job as job, until_next};
use crate::crew_groups_tests::{as_read, disabled, live, says, tells, update};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

pub(crate) const DESKTOP: (f32, f32) = (1440.0, 900.0);
pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
pub(crate) const SMALL_PHONE: (f32, f32) = (360.0, 780.0);
pub(crate) const CARD: &str = "crew-work-beans";
pub(crate) const GO: &str = "crew-work-go-beans";
const NO: &str = "crew-work-no-beans";
pub(crate) const STOP: &str = "crew-work-stop-beans";
const ROUNDS: &str = "crew-work-rounds-beans";
const OFFER: &str = "Not done yet, 2 of 5.";
const MEANS: &str = "Bima can keep going until it is done.";
const WORKING: &str = "2 of 5 · round 3 of 10 · 6 min";
/// The same line on a phone.
const WORKING_SHORT: &str = "2 of 5 · round 3 of 10";
const NEXT: &str = "crew-message-turn:u2";

fn working_at(size: (f32, f32)) -> &'static str {
    if size == DESKTOP { WORKING } else { WORKING_SHORT }
}

/// The offer with the person's next message under it.
fn offer(s: &mut State) {
    crew::until_offer_scene(s);
    until_next(s);
}

pub(crate) fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

pub(crate) fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

pub(crate) fn place(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|text| as_read(text) == words) && !e.exiting);
    found.unwrap_or_else(|| panic!("nothing says {words}")).rect
}

/// How far below the top of its card a text stands.
pub(crate) fn within(rt: &Runtime<State>, words: &str) -> f32 {
    place(rt, words)[1] - rect(rt, CARD)[1]
}

pub(crate) fn hears(rt: &mut Runtime<State>, works: &[Value]) {
    let delta = json!({"works": works, "removed": []});
    update(rt, |s| s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "works".into(), delta }));
}

/// What the computer was asked: the call and what it says.
pub(crate) fn asked(s: &State) -> Vec<(u64, Value)> {
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Call { call, kind: WsRequestType::CrewWorkAnswer, payload, .. } => Some((*call, payload.clone())),
        _ => None,
    })
    .collect()
}

fn reply(rt: &mut Runtime<State>, result: Result<Value, (&str, Option<Value>)>) {
    let call = asked(&rt.state).last().expect("a press on the wire").0;
    let result = result
        .map(|work| Some(json!({"work": work})))
        .map_err(|(code, work)| WsError { code: code.into(), message: String::new(), details: work.map(|work| json!({"work": work})) });
    update(rt, |s| s.apply(Output::Reply { call, result }));
}

fn watches(s: &State) -> usize {
    let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "works");
    s.session.sync.sent.iter().filter(asks).count()
}

pub(crate) fn with(mut work: Value, fields: &Value) -> Value {
    work.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    work
}

#[test]
fn the_card_stands_under_its_answer_and_before_what_was_said_next() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let rt = drawn(offer, size);
        let (said, card, next) = (rect(&rt, "crew-said-a1"), rect(&rt, CARD), rect(&rt, NEXT));
        assert!(said[1] + said[3] <= card[1] && card[1] + card[3] <= next[1], "at {size:?}");
        assert!(says(&rt, "Five suppliers for Gayo beans") && says(&rt, OFFER) && says(&rt, MEANS));
        for key in [GO, NO, ROUNDS] {
            let button = rect(&rt, key);
            assert!(button[0] >= card[0] && button[0] + button[2] <= card[0] + card[2], "{key} in the card at {size:?}");
            assert!(size == DESKTOP || button[3] >= 44.0, "a thumb finds {key}");
        }
    }
}

#[test]
fn an_offer_says_what_a_yes_costs_and_no_other_card_does() {
    let cost = "Each one uses your plan like a message you send.";
    assert!(says(&drawn(offer, DESKTOP), cost));
    for scene in [crew::until_working_scene, crew::until_done_scene] {
        assert!(!says(&drawn(scene, DESKTOP), cost));
    }
}

#[test]
fn keep_going_asks_once_and_the_card_stays_an_offer_until_the_computer_answers() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(offer, size);
        let before = rect(&rt, GO);
        tap(&mut rt, GO);
        assert_eq!(asked(&rt.state)[0].1, json!({"workId": "beans", "rev": 1, "answer": "go_on", "rounds": 10}));
        assert!(says(&rt, OFFER), "nobody works before the computer says so");
        let moved = rect(&rt, GO).iter().zip(before).map(|(now, before)| (now - before).abs()).fold(0.0, f32::max);
        assert!(moved <= 1.0, "the button keeps its place and its width, not {moved} off");
        tap(&mut rt, GO);
        tap(&mut rt, NO);
        assert_eq!(asked(&rt.state).len(), 1, "one press, one request");

        reply(&mut rt, Ok(at_work(&json!({}))));
        assert!(says(&rt, working_at(size)) && !present(&rt, GO) && !present(&rt, NO) && present(&rt, STOP));
    }
}

#[test]
fn the_rows_stay_where_they_are_when_the_work_begins_and_ends() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(offer, size);
        let row = "Koperasi Gayo Mandiri, with prices";
        let before = (within(&rt, "Five suppliers for Gayo beans"), within(&rt, row));
        let five = json!([
            {"text": row, "done": true, "found": "seen"}, {"text": "b", "done": true, "found": "seen"},
        ]);
        for next in [at_work(&json!({})), with(until_at_end(&[]), &json!({"parts": five, "total": 2}))] {
            hears(&mut rt, &[next]);
            assert_eq!((within(&rt, "Five suppliers for Gayo beans"), within(&rt, row)), before, "at {size:?}");
        }
    }
}

#[test]
fn the_picked_number_of_rounds_goes_with_the_yes() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(offer, size);
        tap_settled(&mut rt, ROUNDS);
        let five = place(&rt, "5 rounds");
        let at = (five[0] + five[2] / 2.0, five[1] + five[3] / 2.0);
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
        rt.settle_all();
        rt.frame(0.3);
        assert!(says(&rt, "5 rounds") && !says(&rt, "25 rounds"), "the menu closed and the offer has the number");
        tap(&mut rt, GO);
        assert_eq!(asked(&rt.state)[0].1["rounds"], json!(5));
    }
}

/// The first tick is before the first drawing, when no talk is on screen yet.
#[test]
fn an_open_menu_of_rounds_waits_for_its_talk_and_goes_with_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(crew::until_offer_rounds_scene);
        s.crew_works_tick();
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        update(&mut rt, State::crew_works_tick);
        let last = place(&rt, "25 rounds");
        assert!(last[0] >= 0.0 && last[0] + last[2] <= size.0 && last[1] + last[3] <= size.1, "{last:?} at {size:?}");
        update(&mut rt, |s| s.crew.enter(CrewPage::Today));
        update(&mut rt, State::crew_works_tick);
        assert!(!rt.state.overlays.is_open("crew-work-rounds-menu"), "at {size:?}");
    }
}

#[test]
fn no_thanks_leaves_one_quiet_line() {
    let mut rt = drawn(offer, DESKTOP);
    tap(&mut rt, NO);
    assert_eq!(asked(&rt.state)[0].1, json!({"workId": "beans", "rev": 1, "answer": "no"}));
    reply(&mut rt, Ok(job(&json!({"rev": 2, "state": "ended", "why": "declined", "answers": ["go_on"]}))));
    assert!(says(&rt, "Left at 2 of 5") && !says(&rt, "Five suppliers for Gayo beans") && !present(&rt, NO));
    tap(&mut rt, GO);
    assert_eq!(asked(&rt.state)[1].1, json!({"workId": "beans", "rev": 2, "answer": "go_on"}), "one can still change one's mind");
}

#[test]
fn a_job_the_person_stopped_keeps_its_card_and_can_go_on() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::until_working_scene, size);
        hears(&mut rt, &[at_work(&json!({"rev": 7, "state": "ended", "why": "stopped", "phase": null, "workingSince": null, "answers": ["go_on"]}))]);
        assert!(says(&rt, "Stopped by you at 2 of 5") && says(&rt, "Five suppliers for Gayo beans"));
        assert!(!present(&rt, STOP) && !present(&rt, ROUNDS) && present(&rt, GO), "at {size:?}");
    }
}

#[test]
fn a_press_that_got_lost_says_so_and_can_be_pressed_again() {
    let mut rt = drawn(offer, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Err((CLOSED, None)));
    assert!(says(&rt, "That did not reach your computer. Try again.") && says(&rt, OFFER));
    tap(&mut rt, GO);
    assert_eq!(asked(&rt.state).len(), 2);
    assert!(!says(&rt, "That did not reach your computer. Try again."));
    reply(&mut rt, Err(("CREW_ROOMS_UNAVAILABLE", None)));
    assert!(says(&rt, "Your computer can't do this right now.") && present(&rt, GO));
}

#[test]
fn a_job_that_changed_meanwhile_shows_what_became_of_it() {
    let mut rt = drawn(offer, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Err(("CREW_WORK_CHANGED", Some(at_work(&json!({}))))));
    assert!(says(&rt, WORKING) && !present(&rt, GO));
}

#[test]
fn while_another_job_goes_on_the_offer_says_so_and_has_no_yes() {
    let mut rt = drawn(offer, DESKTOP);
    tap(&mut rt, GO);
    let other = at_work(&json!({"id": "other", "turnId": "u0", "goal": "Another job"}));
    reply(&mut rt, Err(("CREW_WORK_OTHER_RUNS", Some(other.clone()))));
    let words = "Bima works on another job here. Stop that one first.";
    assert!(says(&rt, words) && !present(&rt, GO) && present(&rt, NO));
    hears(&mut rt, &[with(other, &json!({"rev": 20, "state": "ended", "why": "stopped", "answers": []}))]);
    assert!(!says(&rt, words) && present(&rt, GO), "it is free again");
}

#[test]
fn a_job_at_work_has_its_stop_beside_the_line_under_the_title() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut rt = drawn(crew::until_working_scene, size);
        let (card, stop, line) = (rect(&rt, CARD), rect(&rt, STOP), place(&rt, working_at(size)));
        assert!(stop[1] >= card[1] && stop[0] >= line[0] + line[2], "at the right of the words at {size:?}");
        assert!(stop[0] + stop[2] <= card[0] + card[2]);
        assert!(size == DESKTOP || stop[3] >= 44.0);
        assert!(rect(&rt, "part-0")[1] - stop[1] - stop[3] >= 4.0, "clear of the line over the rows at {size:?}");
        hears(&mut rt, &[at_work(&json!({"rev": 8, "phase": "needs_you"}))]);
        assert_eq!(rect(&rt, STOP)[0], stop[0], "it waits in the same place whatever the line says");
        tap(&mut rt, STOP);
        assert_eq!(asked(&rt.state)[0].1, json!({"workId": "beans", "rev": 8, "answer": "stop"}));
        assert!(tells(&rt, "Needs you"), "it is not stopped before the computer says so");
    }
}

#[test]
fn done_says_what_is_only_the_teammates_word_and_has_no_buttons() {
    let sure = drawn(crew::until_done_scene, DESKTOP);
    assert!(says(&sure, "Done, 5 of 5 · 7 rounds · 24 min") && !tells(&sure, "word"));
    for (size, word) in [(DESKTOP, "Done · not checked"), (PHONE, "Not checked")] {
        let rt = drawn(crew::until_done_unchecked_scene, size);
        assert!(says(&rt, "Done, 5 of 5. 1 is only Bima's word.") && says(&rt, word));
        assert!(!present(&rt, GO) && !present(&rt, STOP) && !present(&rt, NO));
    }
}

#[test]
fn a_part_opens_what_proves_it_and_closes_again() {
    let mut rt = drawn(crew::until_done_unchecked_scene, DESKTOP);
    let words = "Bima says: “They told me on the phone”";
    assert!(!says(&rt, words));
    tap(&mut rt, "crew-work-part-beans-4");
    assert!(says(&rt, words) && !present(&rt, "crew-work-open-beans-4"), "nothing to open");
    tap(&mut rt, "crew-work-part-beans-4");
    assert!(!says(&rt, words));
}

#[test]
fn a_page_that_proves_a_part_opens_only_after_a_question() {
    let mut rt = drawn(crew::until_proof_scene, DESKTOP);
    let url = "https://takengon-beans.example/prices";
    assert!(says(&rt, url), "one reads the address first");
    tap(&mut rt, "crew-work-open-beans-1");
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some(url));
    assert!(rt.take_url_requests().is_empty());
}

/// The first part, proved by a file the way teammates write one, and what proves it is open.
fn by_file(scene: fn(&mut State), proof: &str) -> Runtime<State> {
    let mut s = live(scene);
    s.session.host = Some(crate::host::Host::quiet());
    let chat = json!({"sessionId": "crew-bima", "projectId": "__unassigned__", "title": "Bima", "lastActivityAt": 0.0, "cwd": BIMAS});
    s.session.chats.replace(vec![serde_json::from_value(chat).expect("a chat")]);
    let parts = json!([{"text": "The list", "done": true, "found": "seen", "proof": proof, "doneAt": 1}]);
    s.crew_works_watched(&json!({"works": [until_at_end(parts.as_array().expect("parts"))]}), false);
    s.session.chat.reader.toggle_tool("crew-work-part-beans-0");
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

const BIMAS: &str = "/home/owner/.troupe/crew/bima";

#[test]
fn a_file_that_proves_a_part_opens_over_the_talk() {
    for proof in ["prices.md", "`./prices.md`", "[the prices](prices.md)", "~/.troupe/crew/bima/prices.md"] {
        let mut rt = by_file(crew::until_done_scene, proof);
        assert!(says(&rt, "Open") && !says(&rt, "Open in Code"));
        tap(&mut rt, "crew-work-open-beans-0");
        assert!(rt.state.crew.mode == WorkspaceMode::Crew && present(&rt, "crew-viewer"), "{proof}");
        let looks = format!("/fs/info?path={}", ui::composer::encode_query(&format!("{BIMAS}/prices.md")));
        assert_eq!(rt.state.session.host.as_ref().expect("a host").asked(&looks).len(), 1, "the very file of {proof}");
    }
}

#[test]
fn a_file_that_proves_a_part_is_open_file_in_code() {
    let mut rt = by_file(crew::code_until_scene, "prices.md");
    assert!(says(&rt, "Open file"));
    tap(&mut rt, "crew-work-open-beans-0");
    assert!(rt.state.crew.mode == WorkspaceMode::Code && !present(&rt, "crew-viewer"));
}

#[test]
fn a_file_that_is_not_there_is_said_and_the_part_stays_open() {
    let mut rt = drawn(offer, DESKTOP);
    let parts = json!([{"text": "The list", "done": false, "found": "missing", "proof": "prices.xlsx"}]);
    hears(&mut rt, &[job(&json!({"rev": 2, "total": 1, "parts": parts}))]);
    assert!(says(&rt, "Not yet"));
    tap(&mut rt, "crew-work-part-beans-0");
    assert!(says(&rt, "Bima named “prices.xlsx”, but that file is not there.") && !present(&rt, "crew-work-open-beans-0"));
}

#[test]
fn of_many_parts_the_open_ones_show_and_the_others_are_one_row() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::until_working_many_scene, size);
        assert!(says(&rt, "Supplier 13") && says(&rt, "12 done") && !says(&rt, "Supplier 1"));
        update(&mut rt, |s| s.session.chat.reader.toggle_tool("crew-work-done-beans"));
        assert!(says(&rt, "Supplier 1") && says(&rt, "Supplier 12"));
    }
}

/// One question at a time.
#[test]
fn a_routine_of_the_same_answer_waits_until_the_job_is_over() {
    let row = "crew-suggested-row-promo";
    let mut s = live(crew::chat_routine_offer_scene);
    let of_raka = |fields: &Value| with(job(&json!({"memberId": "raka", "chatId": "crew-raka"})), fields);
    s.crew_works_watched(&json!({"works": [of_raka(&json!({}))]}), false);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, CARD) && !present(&rt, row));
    hears(&mut rt, &[of_raka(&json!({"rev": 2, "state": "ended", "why": "declined", "answers": []}))]);
    assert!(rect(&rt, CARD)[1] < rect(&rt, row)[1]);
}

#[test]
fn a_device_that_may_only_look_is_offered_nothing() {
    let mut s = live(offer);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, OFFER) && !says(&rt, MEANS));
    assert!(!present(&rt, GO) && !present(&rt, NO) && !present(&rt, ROUNDS));
    hears(&mut rt, &[at_work(&json!({}))]);
    assert!(says(&rt, WORKING) && !present(&rt, STOP));
}

#[test]
fn without_a_link_the_buttons_take_no_press() {
    let mut rt = drawn(offer, DESKTOP);
    update(&mut rt, |s| s.session.status = client::link::Status::HostOffline);
    assert!(says(&rt, OFFER) && disabled(&rt, GO));
    tap(&mut rt, GO);
    assert!(asked(&rt.state).is_empty());
}

#[test]
fn an_older_host_shows_nothing_and_leaves_no_gap() {
    let next = "crew-message-turn:u2";
    let bare = runtime_with(live(crew::chat_knows_scene), DESKTOP);
    let mut s = live(crew::chat_knows_scene);
    let view = json!({"members": s.crew.members, "groups": []});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "works".into(), state: view });
    let error = WsError { code: "unsupported".into(), message: String::new(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: "works".into(), error });
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(rect(&rt, next), rect(&bare, next));
}

/// To watch promises that somebody sees the offer, or a row that leads to it.
#[test]
fn a_talk_and_a_page_that_tells_of_jobs_watch_and_only_once() {
    let talks = [crew::until_offer_scene as fn(&mut State), crew::code_until_scene, crew::group_until_scene];
    // Today, and Code beside its Crew section with no chat open.
    let pages = [crew::today_quiet_scene as fn(&mut State), crew::code_groups_scene];
    for scene in talks.into_iter().chain(pages) {
        let mut rt = runtime_with(live(scene), DESKTOP);
        rt.state.crew_works_tick();
        rt.state.crew_works_tick();
        assert_eq!(watches(&rt.state), 1);
    }
    let mut rt = runtime_with(live(|_| {}), DESKTOP);
    rt.state.crew_works_tick();
    assert_eq!(watches(&rt.state), 0, "nobody sees a card before there is a crew");
}

#[test]
fn it_is_known_whether_the_computer_told_of_the_jobs_or_has_none() {
    let mut s = live(offer);
    assert_eq!(s.crew_ui.works.heard, Heard::Answer);
    s.crew_works_watched(&json!({"members": [], "groups": []}), false);
    assert_eq!(s.crew_ui.works.heard, Heard::HasNone);
    let mut s = State::default();
    assert!(!s.crew_ui.works.heard.known(), "not read yet is not none");
    s.crew_works_refused(&WsError { code: "BUSY".into(), message: String::new(), details: None });
    assert!(!s.crew_ui.works.heard.known());
    s.crew_works_refused(&WsError { code: "unsupported".into(), message: String::new(), details: None });
    assert_eq!(s.crew_ui.works.heard, Heard::HasNone);
}

#[test]
fn in_code_and_in_a_group_it_is_the_same_card() {
    for size in [DESKTOP, PHONE] {
        for scene in [crew::code_until_scene as fn(&mut State), crew::group_until_scene] {
            let mut rt = drawn(scene, size);
            assert!(says(&rt, OFFER) && present(&rt, ROUNDS));
            tap(&mut rt, GO);
            assert_eq!(asked(&rt.state).len(), 1, "at {size:?}");
        }
        let rt = drawn(crew::group_until_scene, size);
        let (turn, card) = (rect(&rt, "crew-group-turn-t-bima"), rect(&rt, CARD));
        assert!(turn[1] <= card[1] && card[1] + card[3] <= turn[1] + turn[3], "in Bima's answer");
    }
}

#[test]
fn a_silent_answer_with_a_job_has_a_place_in_the_group() {
    let mut s = live(group_silent_scene);
    let work = job(&json!({"memberId": "raka", "chatId": "crew-raka", "turnId": "crew-t-raka", "groupId": "shop-team"}));
    s.crew_works_watched(&json!({"works": [work]}), false);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-turn-t-raka") && present(&rt, CARD));
}

#[test]
fn the_focus_stays_on_stop_when_the_words_change() {
    let mut rt = drawn(crew::until_working_scene, DESKTOP);
    rt.update(|_, tx| tx.focus(STOP.to_owned(), true));
    rt.frame(0.2);
    assert_eq!(rt.presented_focus_key(), Some(STOP));
    hears(&mut rt, &[at_work(&json!({"rev": 7, "rounds": 4}))]);
    assert!(tells(&rt, "round 4 of 10"));
    assert_eq!(rt.presented_focus_key(), Some(STOP));
}
