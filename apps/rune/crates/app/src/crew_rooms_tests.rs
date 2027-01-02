//! Group conversations against the host: when a page watches, what its composer and turns send,
//! and what the screen says after each answer.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType, WsWatchName};

use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SEND: &str = "crew_group_send";
const STEPS: &str = "crew_turn_steps";

pub(crate) fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    s
}

/// The group scopes watched and left, in order: "+group:shop-team", "-group:shop-team".
fn watches(s: &State) -> Vec<String> {
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Watch { watch: WsWatchName::Crew, scope } if scope.starts_with("group") => Some(format!("+{scope}")),
        Command::Unwatch { watch: WsWatchName::Crew, scope } if scope.starts_with("group") => Some(format!("-{scope}")),
        _ => None,
    })
    .collect()
}

/// The crew as the host has it now.
fn crew_frame(s: &State) -> Output {
    let state = json!({"members": s.crew.members, "groups": s.crew.groups});
    Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state }
}

pub(crate) fn room_delta(entries: &Value) -> Output {
    let delta = json!({"groupId": "shop-team", "entries": entries});
    Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta }
}

pub(crate) fn turn(id: &str, rev: i64, fields: &Value) -> Value {
    let mut turn = json!({
        "kind": "turn", "id": id, "seq": rev, "rev": rev, "requestId": "m1", "memberId": "raka", "memberName": "Raka",
        "cause": "message", "state": "running", "chatId": "crew-raka", "chatTurnId": format!("crew-{id}"),
        "createdAt": 1, "startedAt": 1,
    });
    for (key, value) in fields.as_object().expect("fields") {
        turn[key] = value.clone();
    }
    turn
}

pub(crate) fn draft(s: &State) -> &str {
    &s.crew_ui.rooms.group("shop-team").expect("the group's room").draft.text
}

fn write(s: &mut State, words: &str) {
    s.crew_ui.rooms.group_mut("shop-team").draft.insert(words);
}

fn count(rt: &Runtime<State>, key: &str) -> usize {
    rt.elements().iter().filter(|e| e.key.as_deref() == Some(key) && !e.exiting).count()
}

pub(crate) fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)) && !e.exiting)
}

/// Whether a line of who is at work in a group says this to who cannot see it: "Raka is working…".
pub(crate) fn at_work(rt: &Runtime<State>, words: &str) -> bool {
    let lines = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "status" && e.path.contains("crew-group-at-work"));
    lines.filter_map(|e| e.label).any(|label| label == words)
}

/// Open that line to a row for each of them.
pub(crate) fn open_at_work(rt: &mut Runtime<State>) {
    tap(rt, "crew-group-at-work-toggle");
    update(rt, |_| {});
}

pub(crate) fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

pub(crate) fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

/// Time for what moves to land. `settle_all` would also take a talk that is read further up back to
/// its end.
pub(crate) fn rest(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.1);
    }
}

/// [`update`] for a talk that is read further up, or that has to follow its end by itself.
pub(crate) fn update_in_place(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rest(rt);
}

/// Whether the talk of the group is at its end.
pub(crate) fn at_end(rt: &Runtime<State>) -> bool {
    rt.scroll_at_bottom(&ui::chat::scroll_key(&model::crew_rooms::scope("shop-team"))).expect("a talk that scrolls")
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn opening_a_group_watches_it_once_and_a_new_link_watches_again() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_rooms_tick();
    s.crew_rooms_tick();
    assert_eq!(watches(&s), ["+groups", "+group:shop-team"]);

    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    write(&mut s, "Half a sent");
    let crew = crew_frame(&s);
    s.session.sync.sent.clear();
    s.begin();
    assert!(watches(&s).is_empty(), "nothing joins the first requests of a link");
    s.crew_rooms_tick();
    assert!(watches(&s).is_empty(), "the crew is not here yet");
    s.apply(crew);
    s.session.status = client::link::Status::Live;
    s.crew_rooms_tick();
    s.crew_rooms_tick();
    assert_eq!(watches(&s), ["+groups", "+group:shop-team"]);
    assert_eq!(draft(&s), "Half a sent", "the draft outlives the link");
}

#[test]
fn leaving_a_group_stops_its_watch_and_keeps_its_draft() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_rooms_tick();
    write(&mut s, "Later");
    s.open_crew_page(CrewPage::Today);
    s.crew_rooms_tick();
    assert_eq!(watches(&s), ["+groups", "+group:shop-team", "-group:shop-team"]);
    s.open_crew_page(CrewPage::Group { id: "shop-team".into() });
    s.crew_rooms_tick();
    assert_eq!(watches(&s).last().map(String::as_str), Some("+group:shop-team"));
    assert_eq!(draft(&s), "Later");
}

#[test]
fn only_a_crew_of_two_or_more_watches_what_its_groups_do() {
    let mut s = scene(crew::group_empty_rail_scene);
    s.crew.members.truncate(1);
    s.crew_rooms_tick();
    assert!(watches(&s).is_empty(), "one member alone has no group and nobody to hand work to");
    let mut s = scene(crew::group_empty_rail_scene);
    s.crew_rooms_tick();
    assert_eq!(watches(&s), ["+groups"], "two can hand work to each other without a group");
}

#[test]
fn a_group_that_works_has_a_spinner_in_the_rail() {
    let mut rt = runtime_with(scene(crew::group_chat_scene), DESKTOP);
    assert!(present(&rt, "crew-rail-group-shop-team-busy"));
    let state = json!({"groups": [{"groupId": "shop-team", "running": 0, "lastAt": 0}], "handoffsRev": 2});
    update(&mut rt, |s| s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state }));
    assert!(!present(&rt, "crew-rail-group-shop-team-busy"));
}

#[test]
fn an_older_host_says_what_is_missing_and_keeps_the_crew() {
    let mut s = scene(crew::group_empty_scene);
    let members = s.crew.members.len();
    // It answers a scope it does not know with its whole view.
    let state = json!({"members": [], "groups": []});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state });
    assert_eq!(s.crew.members.len(), members);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Your computer has an older Troupe. Update it to use groups.") && !present(&rt, "crew-group-composer"));

    let mut s = scene(crew::group_empty_scene);
    let error = WsError { code: "unsupported".into(), message: "unknown watch scope".into(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: "group:shop-team".into(), error });
    assert!(s.crew_ui.rooms.unsupported && s.crew.unavailable.is_none());
}

#[test]
fn a_host_that_comes_back_newer_shows_the_conversation() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_rooms_tick();
    let error = WsError { code: "unsupported".into(), message: "unknown watch scope".into(), details: None };
    s.apply(Output::WatchRefused { watch: WsWatchName::Crew, scope: "group:shop-team".into(), error });
    s.session.sync.sent.clear();
    s.crew_rooms_tick();
    assert!(watches(&s).is_empty(), "it is not asked again on the same link");
    s.session.status = client::link::Status::HostOffline;
    s.crew_rooms_tick();
    s.session.status = client::link::Status::Live;
    s.crew_rooms_tick();
    assert_eq!(watches(&s), ["+groups", "+group:shop-team"]);
    assert!(!s.crew_ui.rooms.unsupported);

    // A frame with a conversation is proof enough, whatever came before it.
    s.crew_ui.rooms.unsupported = true;
    s.apply(room_delta(&json!([])));
    assert!(!s.crew_ui.rooms.unsupported);
}

#[test]
fn a_message_stays_in_the_field_until_the_host_takes_it() {
    let mut s = scene(crew::group_empty_scene);
    write(&mut s, "  hello ");
    assert!(s.send_group_message("shop-team"));
    assert!(!s.send_group_message("shop-team"), "one at a time");
    answer(&mut s, SEND, Err((CLOSED, "")));
    assert_eq!(draft(&s), "  hello ");
    let room = s.crew_ui.rooms.group("shop-team").expect("the room");
    assert!(room.error.is_some() && !room.is_sending());

    assert!(s.send_group_message("shop-team"));
    let sent = calls(&s, SEND);
    assert_eq!(sent[0].1, json!({"groupId": "shop-team", "text": "hello", "mentions": []}));
    assert!(sent[0].2.is_some() && sent[0].2 == sent[1].2, "it may have landed: the same command");
    answer(&mut s, SEND, Err(("CREW_WRITE_FAILED", "The disk is full")));
    assert_eq!(draft(&s), "  hello ");
    let error = |s: &State| s.crew_ui.rooms.group("shop-team").and_then(|r| r.error.clone());
    assert_eq!(error(&s).as_deref(), Some("Your computer couldn't save it. Its disk may be full."));

    assert!(s.send_group_message("shop-team"));
    assert_ne!(calls(&s, SEND)[1].2, calls(&s, SEND)[2].2, "an answered command is over");
    let message = json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "hello", "mentions": []});
    answer(&mut s, SEND, Ok(json!({"entries": [message]})));
    assert_eq!(draft(&s), "");

    // The host's own sentence is for the log.
    write(&mut s, "again");
    assert!(s.send_group_message("shop-team"));
    answer(&mut s, SEND, Err(("SOMETHING_NEW", "seq 41 < 42 in rooms.log")));
    assert_eq!(error(&s).as_deref(), Some("Your message was not sent. Try again."));
    assert!(!s.crew_ui.rooms.group("shop-team").expect("the room").room.is_empty());
}

#[test]
fn words_typed_while_a_message_goes_out_stay() {
    let mut s = scene(crew::group_empty_scene);
    write(&mut s, "one");
    s.send_group_message("shop-team");
    write(&mut s, " two");
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(draft(&s), "two", "what was sent is in the group");

    // It was written over, so nobody can say which part of it was sent.
    s.send_group_message("shop-team");
    s.crew_ui.rooms.group_mut("shop-team").draft = rune::TextEdit::new("Not two but three").rich();
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(draft(&s), "Not two but three");
}

#[test]
fn a_name_typed_while_a_message_goes_out_stays_a_name() {
    let mut s = scene(crew::group_empty_scene);
    write(&mut s, "Good morning");
    s.send_group_message("shop-team");
    write(&mut s, "\n@bim");
    s.pick_group_mention("shop-team", "bima");
    write(&mut s, "can you count?");
    s.crew_ui.rooms.group_mut("shop-team").draft.set_caret("Good morning\nBima can".len());
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(draft(&s), "Bima can you count?");
    let group = s.shown_group("shop-team").expect("the group");
    assert_eq!(s.group_message(&group).1, ["bima"]);
    let edit = &s.crew_ui.rooms.group("shop-team").expect("the room").draft;
    assert_eq!((edit.anchor, edit.focus), ("Bima can".len(), "Bima can".len()));
}

#[test]
fn the_at_menu_lists_the_group_then_the_others_and_enter_picks() {
    let mut rt = runtime_with(scene(crew::group_empty_scene), DESKTOP);
    tap(&mut rt, "crew-group-field");
    press(&mut rt, Key::Text("@".into()));
    rt.settle_all();
    assert!(present(&rt, "crew-group-mention-menu"));
    for id in ["nina", "raka", "mia", "bima", "leo"] {
        assert!(present(&rt, &format!("crew-group-mention-member-{id}")), "{id}");
    }
    assert!(says(&rt, "not in this group"), "Leo is on the crew, not in the group");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(!present(&rt, "crew-group-mention-menu"));
    assert_eq!(draft(&rt.state), "Raka ");
    press(&mut rt, Key::Text("hi".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(calls(&rt.state, SEND)[0].1, json!({"groupId": "shop-team", "text": "@Raka hi", "mentions": ["raka"]}));
}

#[test]
fn escape_closes_the_at_menu_and_the_at_stays() {
    let mut rt = runtime_with(scene(crew::group_mention_scene), DESKTOP);
    assert!(present(&rt, "crew-group-mention-menu"));
    tap(&mut rt, "crew-group-field");
    press(&mut rt, Key::Escape);
    rt.settle_all();
    assert!(!present(&rt, "crew-group-mention-menu"));
    assert_eq!(draft(&rt.state), "@");
    // Only for this message: the menu opens again in the next one.
    assert!(rt.state.send_group_message("shop-team"));
    update(&mut rt, |s| answer(s, SEND, Ok(json!({"entries": []}))));
    press(&mut rt, Key::Text("@".into()));
    assert!(present(&rt, "crew-group-mention-menu"));
}

#[test]
fn a_group_nobody_leads_needs_a_mention() {
    let mut s = scene(crew::group_empty_scene);
    s.crew.groups[0].lead = None;
    write(&mut s, "hello");
    assert!(!s.send_group_message("shop-team"));
    assert!(calls(&s, SEND).is_empty());
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Nobody gets this yet. Write @ and a name."));
    let send = rt.elements().iter().find(|e| e.key.as_deref() == Some("crew-group-send")).map(|e| e.disabled);
    assert_eq!(send, Some(true));

    write(&mut rt.state, " @");
    rt.state.pick_group_mention("shop-team", "bima");
    assert!(rt.state.send_group_message("shop-team"));
    assert_eq!(calls(&rt.state, SEND)[0].1["mentions"], json!(["bima"]));
}

#[test]
fn a_message_names_five_people_at_most() {
    let mut s = scene(crew::group_empty_scene);
    let group = s.shown_group("shop-team").expect("the group");
    let six: Vec<String> = ["a", "b", "c", "d", "e", "f"].map(str::to_owned).to_vec();
    assert!(s.group_send_blocked(&group, "hi", &six).is_some_and(|why| why.contains("up to 5")));
    assert_eq!(s.group_send_blocked(&group, "hi", &six[..5]), None);
    assert!(s.group_send_blocked(&group, &"x".repeat(16 * 1024 + 1), &[]).is_some());
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    assert!(s.group_send_blocked(&group, "hi", &[]).is_some(), "a device that can only look");
}

#[test]
fn stop_ends_the_whole_request_and_a_turn_stops_alone() {
    let mut rt = runtime_with(scene(crew::group_chat_scene), DESKTOP);
    tap(&mut rt, "crew-group-stop-all");
    tap(&mut rt, "crew-group-stop-all");
    let sent = calls(&rt.state, "crew_turn_stop");
    assert_eq!(sent.len(), 1, "one press at a time");
    assert_eq!(sent[0].1, json!({"requestId": "m1"}));
    answer(&mut rt.state, "crew_turn_stop", Ok(json!({"stopped": 1})));

    tap_settled(&mut rt, "crew-group-row-t-mia");
    tap(&mut rt, "crew-group-stop-t-mia");
    assert_eq!(calls(&rt.state, "crew_turn_stop")[1].1, json!({"turnId": "t-mia"}));
}

#[test]
fn a_failed_turn_says_why_and_is_tried_again_once() {
    let mut rt = runtime_with(scene(crew::group_failed_scene), DESKTOP);
    assert!(says(&rt, "Troupe stopped while Raka was working. Check Raka's work before you try again."));
    tap(&mut rt, "crew-group-retry-t-raka");
    assert_eq!(calls(&rt.state, "crew_turn_retry")[0].1, json!({"turnId": "t-raka"}));
    let again = turn("t-new", 9, &json!({"retryOf": "t-raka"}));
    update(&mut rt, |s| answer(s, "crew_turn_retry", Ok(json!({"turn": again}))));
    assert!(present(&rt, "crew-group-works-t-new") && !present(&rt, "crew-group-retry-t-raka"));
}

#[test]
fn why_a_turn_failed_stays_inside_a_phone() {
    let rt = runtime_with(scene(crew::group_failed_scene), PHONE);
    let drawn = rt.elements();
    let why = drawn
        .iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Troupe stopped while Raka")))
        .expect("the reason is drawn");
    assert!(why.rect[0] + why.rect[2] <= PHONE.0 - 12.0, "the reason runs off the page: {:?}", why.rect);
    assert!(why.rect[3] > 30.0, "the reason takes a second line: {:?}", why.rect);
}

#[test]
fn a_limit_offers_more_hand_offs_and_folds_the_chain() {
    let mut rt = runtime_with(scene(crew::group_limit_scene), DESKTOP);
    assert!(says(&rt, "Raka asked Bima") && says(&rt, "Bima asked Raka"));
    assert!(says(&rt, "Let them try 3 more times"));
    tap(&mut rt, "crew-group-continue-t-cap");
    assert_eq!(calls(&rt.state, "crew_turn_continue")[0].1, json!({"turnId": "t-cap"}));
}

#[test]
fn a_question_goes_out_as_every_chats_answer_does_and_comes_back_when_refused() {
    let mut rt = runtime_with(scene(crew::group_limit_scene), DESKTOP);
    tap(&mut rt, "crew-group-choice-q1-0");
    assert!(!present(&rt, "crew-group-question-q1"));
    assert!(says(&rt, "You answered: Rp 145.000, so Rp 116.000 on promo"));
    let sent = rt.state.session.sync.sent.iter().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::AnswerQuestion, payload, .. } => Some((*call, payload.clone())),
        _ => None,
    });
    let (call, payload) = sent.expect("the answer went out");
    assert_eq!(payload, json!({"agentId": "assistant", "questionId": "q1", "values": ["Rp 145.000, so Rp 116.000 on promo"]}));
    let error = WsError { code: "failed".into(), message: "no".into(), details: None };
    // The host withdrew the question while the answer was out: a refusal does not bring it back.
    let mut withdrawn = runtime_with(scene(crew::group_limit_scene), DESKTOP);
    tap(&mut withdrawn, "crew-group-choice-q1-0");
    update(&mut withdrawn, |s| {
        s.session.chat.acp.note_request_closed("q1");
        s.apply(Output::Reply { call, result: Err(error.clone()) });
    });
    assert!(!present(&withdrawn, "crew-group-question-q1"));

    update(&mut rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
    assert!(present(&rt, "crew-group-question-q1"));
}

#[test]
fn an_approval_is_in_its_turn_and_only_there() {
    let mut rt = runtime_with(scene(crew::group_approval_scene), DESKTOP);
    assert_eq!(count(&rt, "crew-approval-perm-raka"), 1);
    assert!(!present(&rt, "crew-group-stray-perm-raka"));
    let (card, row) = (rect(&rt, "crew-approval-perm-raka"), rect(&rt, "crew-group-turn-t-raka"));
    assert!(card[1] >= row[1] && card[1] + card[3] <= row[1] + row[3] + 1.0, "{card:?} in {row:?}");
    assert!(says(&rt, "Needs you"));

    let mut list = ledger(&rt.state);
    list[0]["turnId"] = json!("crew-t-raka");
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
    update(&mut rt, |s| s.apply(requests_frame(list)));
    assert!(!present(&rt, "crew-approval-perm-raka"));
    assert_eq!(count(&rt, "crew-approval-result-perm-raka"), 1, "one line after the answer");
    assert!(present(&rt, "crew-group-turn-t-raka"), "the turn stays while it works on");
    let done = turn("t-raka", 30, &json!({"cause": "handoff", "fromTurnId": "t-nina", "state": "done", "finishedAt": 9}));
    update(&mut rt, |s| s.apply(room_delta(&json!([done]))));
    assert_eq!(count(&rt, "crew-approval-result-perm-raka"), 1, "and when it ends without a word");
}

#[test]
fn an_approval_whose_turn_is_not_loaded_comes_last() {
    let mut s = scene(crew::group_approval_scene);
    let mut list = ledger(&s);
    list[0]["turnId"] = json!("crew-t-old");
    s.apply(requests_frame(list.clone()));
    s.crew_ui.rooms.group_mut("shop-team").room.has_more = true;
    s.apply(running(3));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-stray-perm-raka"));
    assert_eq!(count(&rt, "crew-approval-perm-raka"), 1);
    // One of the member's own chat is not this group's.
    list[0]["turnId"] = json!("turn-7");
    update(&mut rt, |s| s.apply(requests_frame(list)));
    assert!(!present(&rt, "crew-approval-perm-raka"));
}

/// How many turns of Shop team the host says run.
fn running(count: u32) -> Output {
    let state = json!({"groups": [{"groupId": "shop-team", "running": count, "lastAt": 0}], "handoffsRev": 2});
    Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state }
}

#[test]
fn an_approval_from_another_groups_turn_is_not_drawn_here() {
    // Raka works in Month-end too, a group this window never opened.
    let mut s = scene(crew::group_approval_scene);
    let mut list = ledger(&s);
    list[0]["turnId"] = json!("crew-t-month-end");
    s.apply(requests_frame(list));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-perm-raka"), "every turn of this group is here, and it is none of them");
    // With older entries to load, the page still shows as many turns at work as the host counts.
    update(&mut rt, |s| s.crew_ui.rooms.group_mut("shop-team").room.has_more = true);
    assert!(!present(&rt, "crew-approval-perm-raka"));
    update(&mut rt, |s| s.apply(running(3)));
    assert!(present(&rt, "crew-approval-perm-raka"), "one more works than is shown");
}

#[test]
fn a_hand_off_is_not_done_while_work_below_it_goes_on() {
    let mut rt = runtime_with(scene(crew::group_chat_scene), DESKTOP);
    let label = |rt: &Runtime<State>| {
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-group-row-t-bima") && !e.exiting);
        row.and_then(|e| e.label.clone()).expect("Bima's row")
    };
    assert!(label(&rt).ends_with(", Done, 41 s"), "{}", label(&rt));
    let below = json!({"cause": "handoff", "fromTurnId": "t-bima", "fromMemberId": "bima", "fromMemberName": "Bima", "hop": 2});
    let work = turn("t-below", 20, &below);
    update(&mut rt, |s| s.apply(room_delta(&json!([work]))));
    assert!(label(&rt).ends_with(", Raka is working"), "{}", label(&rt));
    let mut done = turn("t-below", 21, &below);
    done["state"] = json!("done");
    let replies = json!({"cause": "replies", "fromTurnId": "t-bima", "memberId": "bima", "memberName": "Bima"});
    update(&mut rt, |s| s.apply(room_delta(&json!([done, turn("t-replies", 22, &replies)]))));
    assert!(label(&rt).ends_with(", Working"), "Bima reads the answer: {}", label(&rt));
    let mut ended = turn("t-replies", 23, &replies);
    ended["state"] = json!("done");
    update(&mut rt, |s| s.apply(room_delta(&json!([ended]))));
    assert!(label(&rt).ends_with(", Done, 41 s"), "{}", label(&rt));
}

#[test]
fn a_row_of_the_plan_card_says_how_long_its_part_took_once_it_is_done() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::group_chat_scene), size);
        let words = |rt: &Runtime<State>, id: &str| {
            let [x, y, w, h] = rect(rt, &format!("crew-group-row-{id}"));
            let inside = |r: [f32; 4]| r[0] >= x && r[0] + r[2] <= x + w && r[1] >= y && r[1] + r[3] <= y + h;
            rt.elements().iter().filter(|e| inside(e.rect)).filter_map(|e| e.text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(words(&rt, "t-bima"), ["Bima checks Gayo stock", "41 s", "Done"]);
        assert_eq!(words(&rt, "t-mia"), ["Mia messages 46 regulars on WhatsApp", "Working"]);
        let mut done = turn("t-bima", 20, &json!({"cause": "handoff", "fromTurnId": "t-nina", "memberId": "bima", "memberName": "Bima"}));
        done["title"] = json!("Bima checks Gayo stock");
        done["state"] = json!("done");
        update(&mut rt, |s| s.apply(room_delta(&json!([done]))));
        assert_eq!(words(&rt, "t-bima"), ["Bima checks Gayo stock", "Done"], "nobody knows when it ended");
    }
}

/// A page of messages, `from` to `to`, with older ones before it.
fn page(from: i64, to: i64) -> Value {
    let said = |n: i64| json!({"kind": "message", "id": format!("m-{n}"), "seq": n, "rev": n, "at": n, "text": format!("Note {n}\nabout the order."), "mentions": []});
    json!({"groupId": "shop-team", "entries": (from..=to).map(said).collect::<Vec<_>>(), "hasMore": true})
}

/// Scroll up until the page before is asked for. Every frame ends the wheel's own motion.
fn scroll_to_older(rt: &mut Runtime<State>, reads: usize) {
    for _ in 0..200 {
        if calls(&rt.state, "crew_group_messages").len() == reads {
            return;
        }
        rt.wheel(800.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    panic!("the page before was never asked for");
}

/// Answer the read of an older page, in the frame the app's poll would show it.
fn older_page(rt: &mut Runtime<State>, value: Value) {
    rt.update(|s, tx| {
        answer(s, "crew_group_messages", Ok(value));
        s.crew_rooms_keep(tx);
    });
    rest(rt);
}

#[test]
fn an_older_page_goes_in_above_and_what_is_read_stays_put() {
    let mut s = scene(crew::group_empty_scene);
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state: page(201, 250) });
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    let mut first = 201;
    for reads in 1..=2 {
        scroll_to_older(&mut rt, reads);
        rest(&mut rt);
        assert!(!at_end(&rt), "it is read further up");
        let read = format!("crew-group-message-m-{first}");
        let before = rect(&rt, &read)[1];
        older_page(&mut rt, page(first - 50, first - 1));
        let after = rect(&rt, &read)[1];
        assert!((after - before).abs() <= 1.0, "page {reads}: {before} then {after}");
        first -= 50;
    }
}

#[test]
fn a_row_that_grows_above_does_not_move_what_is_read() {
    let mut s = scene(crew::group_empty_scene);
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state: page(201, 250) });
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    for _ in 0..5 {
        rt.wheel(800.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    rest(&mut rt);
    assert!(!at_end(&rt), "it is read further up");
    let top = rect(&rt, "crew-group-transcript")[1];
    let seen = (201..=250).map(|n| format!("crew-group-message-m-{n}")).find(|key| present(&rt, key) && rect(&rt, key)[1] > top).expect("a message in view");
    let before = rect(&rt, &seen)[1];
    let mut long = page(201, 201)["entries"][0].clone();
    long["rev"] = json!(900);
    long["text"] = json!("One more line.\n".repeat(12));
    update_in_place(&mut rt, |s| s.apply(room_delta(&json!([long]))));
    let after = rect(&rt, &seen)[1];
    assert!((after - before).abs() <= 1.0, "{before} then {after}");
}

#[test]
fn older_messages_are_read_one_page_at_a_time() {
    let mut s = scene(crew::group_empty_scene);
    let state = json!({"groupId": "shop-team", "entries": [turn("t-9", 9, &json!({}))], "hasMore": true});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state });
    assert!(s.read_older_messages("shop-team"));
    assert!(!s.read_older_messages("shop-team"));
    let sent = calls(&s, "crew_group_messages");
    assert_eq!(sent.len(), 1);
    assert_eq!((&sent[0].1["groupId"], &sent[0].1["before"]), (&json!("shop-team"), &json!(9)));
    let older = turn("t-3", 3, &json!({"state": "done"}));
    answer(&mut s, "crew_group_messages", Ok(json!({"entries": [older], "hasMore": false})));
    let room = &s.crew_ui.rooms.group("shop-team").expect("the room").room;
    assert!(room.turn("t-3").is_some() && !room.has_more);
    assert!(!s.read_older_messages("shop-team"), "that was all");
}

#[test]
fn an_old_entry_that_changes_during_a_read_does_not_drop_the_page() {
    let mut s = scene(crew::group_empty_scene);
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "group:shop-team".into(), state: page(201, 250) });
    assert!(s.read_older_messages("shop-team"));
    let mut changed = page(160, 160)["entries"][0].clone();
    changed["rev"] = json!(900);
    s.apply(room_delta(&json!([changed])));
    answer(&mut s, "crew_group_messages", Ok(page(151, 200)));
    let room = &s.crew_ui.rooms.group("shop-team").expect("the room").room;
    assert_eq!(room.oldest_seq(), Some(151), "the page is in, and the next one starts before it");
}

/// Answer every read of steps on the wire.
fn answer_steps(s: &mut State) {
    for (call, _, _) in calls(s, STEPS) {
        s.apply(Output::Reply { call, result: Ok(Some(json!({"steps": []}))) });
    }
    s.session.sync.sent.clear();
}

#[test]
fn detailed_reads_the_steps_and_again_when_a_turn_ends() {
    let mut s = scene(crew::group_chat_scene);
    s.crew_rooms_tick();
    assert!(calls(&s, STEPS).is_empty(), "Simple shows no steps");
    s.crew.detailed = true;
    s.crew_rooms_tick();
    s.crew_rooms_tick();
    assert_eq!(calls(&s, STEPS).len(), 4, "each turn once");
    answer_steps(&mut s);
    s.crew_rooms_tick();
    assert!(calls(&s, STEPS).is_empty());
    let done = turn("t-mia", 20, &json!({"memberId": "mia", "memberName": "Mia", "state": "done", "finishedAt": 9}));
    s.apply(room_delta(&json!([done])));
    s.crew_rooms_tick();
    let sent = calls(&s, STEPS);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"turnId": "t-mia"}));
}

#[test]
fn a_host_without_steps_is_asked_no_more_and_shows_no_error() {
    let mut s = scene(crew::group_chat_scene);
    s.crew.detailed = true;
    s.crew_rooms_tick();
    let toasts = s.toasts.visible().len();
    answer(&mut s, STEPS, Err(("unsupported", "unknown command")));
    answer_steps(&mut s);
    s.crew_rooms_tick();
    assert!(calls(&s, STEPS).is_empty());
    assert_eq!(s.toasts.visible().len(), toasts);
}

#[test]
fn a_passing_error_does_not_lose_the_steps() {
    let mut s = scene(crew::group_failed_scene);
    s.crew.detailed = true;
    s.crew_rooms_tick();
    assert_eq!(calls(&s, STEPS).len(), 2);
    answer(&mut s, STEPS, Err(("rate_limited", "Slow down")));
    s.crew_rooms_tick();
    assert_eq!(calls(&s, STEPS).len(), 2, "not at once");
    // The host is back: the turn is read again.
    s.crew_ui.rooms.relink();
    s.session.sync.sent.clear();
    s.crew_rooms_tick();
    assert_eq!(calls(&s, STEPS).len(), 2);
}

#[test]
fn a_member_who_left_keeps_the_name_and_an_archived_group_has_no_composer() {
    let mut s = scene(crew::group_failed_scene);
    let long = turn("t-raka", 20, &json!({"state": "done", "text": "The start of it.", "truncated": true}));
    s.apply(room_delta(&json!([long])));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-open-chat-t-raka"));
    update(&mut rt, |s| {
        s.crew.members.retain(|m| m.id != "raka");
        s.crew.groups[0].archived = true;
    });
    assert!(says(&rt, "Raka") && !present(&rt, "crew-group-open-chat-t-raka"));
    assert!(present(&rt, "crew-group-bring-back") && !present(&rt, "crew-group-composer"));
    assert!(!present(&rt, "crew-group-retry-t-mia"), "nothing starts in an archived group");
}

#[test]
fn the_side_panel_needs_a_wide_window() {
    let rt = runtime_with(scene(crew::group_chat_scene), DESKTOP);
    assert!(present(&rt, "crew-group-side") && present(&rt, "crew-group-side-member-raka"));
    assert_eq!(count(&rt, "crew-group-about"), 1);
    let rt = runtime_with(scene(crew::group_chat_scene), (1000.0, 800.0));
    assert!(!present(&rt, "crew-group-side"));
    assert_eq!(count(&rt, "crew-group-about"), 1, "the header has the way to the settings");
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 9] = [
        (crew::group_chat_scene, "crew-group-plan-t-nina"),
        (crew::group_detailed_scene, "crew-group-works-t-mia"),
        (crew::group_mention_scene, "crew-group-mention-menu"),
        (crew::group_limit_scene, "crew-group-chain-t-cap"),
        (crew::group_approval_scene, "crew-approval-perm-raka"),
        (crew::group_waiting_scene, "crew-group-at-work-toggle"),
        (crew::group_failed_scene, "crew-group-retry-t-raka"),
        (crew::group_empty_scene, "crew-group-empty"),
        (crew::group_unsupported_scene, "crew-group-quiet"),
    ];
    for (draw, key) in scenes {
        for size in [DESKTOP, PHONE] {
            let rt = runtime_with(scene(draw), size);
            assert!(present(&rt, key), "{key} at {size:?}");
        }
    }
}

#[test]
fn each_waiting_row_says_what_it_waits_for() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::group_waiting_scene), size);
        open_at_work(&mut rt);
        for why in ["Waiting, Raka is working in Launch.", "Waiting, Mia is working in another chat.", "Waiting, 6 jobs run already. Starts when one is done."] {
            assert!(at_work(&rt, why), "{why} at {size:?}");
        }
        for why in ["busy in Launch", "busy in another chat", "waits for another job to end"] {
            assert!(says(&rt, why), "{why} at {size:?}");
        }
        update(&mut rt, |s| {
            let raka = s.crew.members.iter_mut().find(|m| m.id == "raka").expect("Raka");
            raka.paused = true;
            let paused = json!({"state": "queued", "waiting": "paused", "startedAt": null});
            s.apply(room_delta(&json!([turn("t-raka", 90, &paused)])));
        });
        assert!(at_work(&rt, "Waiting, Raka is paused.") && says(&rt, "paused"), "{size:?}");
        let rt = runtime_with(scene(crew::group_waiting_apps_scene), size);
        assert!(at_work(&rt, "Raka still runs something here, so the change to Raka's apps waits."), "{size:?}");
    }
}

#[test]
fn a_waiting_row_leads_to_the_group_its_teammate_is_busy_in() {
    const WAY: &str = "crew-group-waits-in-t-raka";
    let at = |rt: &Runtime<State>| rt.state.crew.crew_page.clone();
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::group_waiting_answer_scene), size);
        open_at_work(&mut rt);
        for why in ["Waiting, Raka needs your answer in Launch first.", "Waiting, Mia needs your answer in the chat with you first."] {
            assert!(at_work(&rt, why), "{why} at {size:?}");
        }
        assert!(!present(&rt, "crew-group-waits-in-t-bima"), "no chat to go to");
        if size == PHONE {
            assert!(rect(&rt, WAY)[3] >= 44.0, "a finger's size: {:?}", rect(&rt, WAY));
        }
        // They have the answer, and still work there.
        update(&mut rt, |s| s.rail.live.activity.sessions.clear());
        assert!(at_work(&rt, "Waiting, Raka is working in Launch."), "{size:?}");
        tap_settled(&mut rt, WAY);
        assert_eq!(at(&rt), CrewPage::Group { id: "launch".into() }, "{size:?}");

        // The chat with the person is as near as a group.
        let mut rt = runtime_with(scene(crew::group_waiting_answer_scene), size);
        open_at_work(&mut rt);
        tap_settled(&mut rt, "crew-group-waits-in-t-mia");
        assert_eq!(at(&rt), CrewPage::Member { id: "mia".into() }, "{size:?}");
    }
}

#[test]
fn a_group_turn_in_the_members_own_chat_is_a_marker() {
    let mut s = scene(crew::simple_scene);
    let post = json!({
        "id": "turn:crew-post", "role": "user", "streaming": false, "timestamp": 0.0,
        "blocks": [{"type": "text", "text": "Group · Shop team\n\nCount the beans."}],
    });
    let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat");
    messages.insert(0, serde_json::from_value(post).expect("a message"));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-marker-turn:crew-post"));
    assert!(present(&rt, "crew-message-turn:crew-post") && says(&rt, "Count the beans."), "a person's words stay a message");
    update(&mut rt, |s| s.crew.detailed = true);
    assert!(says(&rt, "Group · Shop team") && present(&rt, "crew-message-turn:crew-post"));
}

#[test]
fn a_hand_offs_posts_in_the_members_own_chat_are_markers() {
    let mut s = scene(crew::simple_scene);
    let post = |id: &str, words: &str| {
        let post = json!({
            "id": id, "role": "user", "streaming": false, "timestamp": 0.0, "blocks": [{"type": "text", "text": words}],
        });
        serde_json::from_value(post).expect("a message")
    };
    let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat");
    messages.insert(0, post("mine", "From Nina\n\nShe says thanks."));
    messages.insert(0, post("turn:crew-replies", "Replies · Shop team\n\n- Bima: Check the stock"));
    messages.insert(0, post("turn:crew-asked", "From Nina · Shop team\n\nStock\n\nCount the beans."));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-hand-off-marker-turn:crew-asked") && says(&rt, "From Nina · Shop team"));
    assert!(present(&rt, "crew-hand-off-marker-turn:crew-replies") && says(&rt, "Mia got 1 reply · Shop team"));
    assert!(!says(&rt, "Count the beans.") && !says(&rt, "Check the stock"));
    assert!(present(&rt, "crew-message-mine") && says(&rt, "She says thanks."), "a person's own words stay theirs");
    update(&mut rt, |s| s.crew.detailed = true);
    assert!(says(&rt, "Count the beans.") && says(&rt, "Bima: Check the stock"));
}

#[test]
fn what_the_host_says_about_a_limit_or_sub_agents_is_a_marker() {
    let mut s = scene(crew::simple_scene);
    let moved = "Troupe moved this chat from Claude account Work to Home because Work reached its weekly limit.";
    let items = json!([
        {"kind": "settled", "runId": "r1", "title": "Count the stock", "agentName": "Codex", "state": "failed", "error": "The sheet is locked."},
        {"kind": "settled", "runId": "r2", "title": "Sort the mail", "agentName": "Codex", "state": "completed", "excerpt": "42 sorted."},
        {"kind": "question", "runId": "r3", "title": "Order beans", "agentName": "Codex", "questionId": "q1", "question": "How many bags?", "options": []},
    ]);
    let sub_agents = json!({"troupe.dev/subagentUpdate": {"version": 1, "items": items}});
    let posts = json!([
        {"id": "turn:claude-limit-1", "role": "user", "streaming": false, "timestamp": 0.0, "blocks": [{"type": "text", "text": moved}]},
        {"id": "turn:subagent-wake-1", "role": "user", "streaming": false, "timestamp": 0.0,
         "blocks": [{"type": "text", "text": "[Troupe] 3 reported back.", "_meta": sub_agents}]},
    ]);
    let posts: Vec<model::acp::types::ChatMessage> = serde_json::from_value(posts).expect("messages");
    s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat").splice(0..0, posts);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-notice-marker-turn:claude-limit-1") && says(&rt, "Troupe moved this chat from Claude account Work to Home"));
    assert!(present(&rt, "crew-sub-agent-marker-turn:subagent-wake-1") && says(&rt, "3 updates from helpers"));
    assert!(!says(&rt, "reached its weekly limit") && !says(&rt, "reported back") && !says(&rt, "Count the stock"));
    update(&mut rt, |s| s.crew.detailed = true);
    assert!(says(&rt, "reached its weekly limit"));
    assert!(says(&rt, "Count the stock · Failed\nThe sheet is locked."), "a failed one says why");
    assert!(says(&rt, "Sort the mail · Done\n42 sorted.") && says(&rt, "Order beans · Asks\nHow many bags?"));
}

#[test]
fn a_long_job_does_not_shrink_the_face_before_it() {
    let mut s = scene(crew::group_chat_scene);
    let title = "Write the Instagram post for Saturday with the roast date, the price and the cap";
    let asked = json!({"cause": "handoff", "fromTurnId": "t-nina", "fromMemberId": "nina", "fromMemberName": "Nina", "title": title});
    s.apply(room_delta(&json!([turn("t-raka", 30, &asked)])));
    let rt = runtime_with(s, PHONE);
    let row = rect(&rt, "crew-group-row-t-raka");
    let inside = |r: [f32; 4]| r[1] >= row[1] && r[1] + r[3] <= row[1] + row[3];
    let face = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("face") && !e.exiting && inside(e.rect));
    let face = face.expect("Raka's face").rect;
    assert!((face[2] - 24.0).abs() < 0.5 && (face[3] - 24.0).abs() < 0.5, "{face:?}");
}
