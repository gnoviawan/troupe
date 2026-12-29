//! A teammate's own chat has one row for the work others gave them and for their ideas, and nobody
//! loses what that work needs from the person.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use super::*;
use crate::crew::apart_row::when;
use crate::crew::apart_scenes::{ASKED, BEFORE, IDEAS, asked, chats, hand_offs, works};
use crate::crew::local_time::weekday;
use crate::crew::rail_marks::member_waiting;
use crate::crew::today::things_waiting;
use crate::crew;
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (360.0, 780.0);
const TALL: (f32, f32) = (1440.0, 1800.0);
const LINE: &str = "crew-apart-bima-teammates";
const IDEA_LINE: &str = "crew-apart-bima-ideas";
const ROW: &str = "crew-other-work";
const BACK: &str = "crew-apart-back-bima-teammates";
const CARD: &str = "crew-approval-perm-bima";

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)) && !e.exiting)
}

/// x, y, width and height of the element with this key.
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

/// The words in the element with this key, with where each stands.
fn words_in(rt: &Runtime<State>, key: &str) -> Vec<(String, [f32; 4])> {
    let [x, y, w, h] = rect(rt, key);
    let inside = |r: &[f32; 4]| r[0] >= x - 0.5 && r[1] >= y - 0.5 && r[0] <= x + w && r[1] + r[3] <= y + h + 0.5;
    let all = rt.elements().into_iter().filter(|e| !e.exiting && inside(&e.rect));
    all.filter_map(|e| Some((e.text.as_deref()?.to_owned(), e.rect))).collect()
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn waits_at_bima(s: &State) -> usize {
    member_waiting(s, s.crew.members.iter().find(|m| m.id == "bima").expect("Bima"))
}

fn bima() -> CrewPage {
    CrewPage::Member { id: "bima".into() }
}

fn chat(id: &str) -> CrewPage {
    CrewPage::Chat { session_id: id.into() }
}

#[test]
fn the_talk_has_one_row_for_the_rest_which_opens_it_to_read() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_scene), size);
        assert!(says(&rt, "Nina asked for 2 things today") && says(&rt, "1 idea of Bima's"));
        assert!(says(&rt, "How much did we spend on packaging") && !says(&rt, "14 kg are roasted"));
        assert!(present(&rt, "composer-dock-crew-bima"));

        tap_settled(&mut rt, LINE);
        assert_eq!(rt.state.crew.crew_page, chat(ASKED));
        assert!(says(&rt, "Bima's work for teammates") && says(&rt, "14 kg are roasted"));
        assert!(present(&rt, "work-dock-bima-teammates") && !present(&rt, "composer-dock-bima-teammates"));
        assert!(says(&rt, "You can only read this."));

        tap_settled(&mut rt, BACK);
        assert_eq!(rt.state.crew.crew_page, bima());
    }
}

#[test]
fn code_has_the_same_row_and_the_same_way_back() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_code_scene), size);
        assert!(says(&rt, "Nina asked for 2 things today") && says(&rt, "1 idea of Bima's"));
        tap_settled(&mut rt, IDEA_LINE);
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
        assert!(rt.state.viewing().contains(IDEAS));
        assert!(says(&rt, "Two invoices are late") && !present(&rt, "composer-dock-bima-ideas"));
        tap_settled(&mut rt, "crew-apart-back-bima-ideas");
        let asked = rt.state.crew_ui.code_open.as_ref().map(|(id, _)| id.as_str());
        assert_eq!((asked, rt.state.crew.mode), (Some("bima"), WorkspaceMode::Code));
    }
}

/// The two stand beside each other in one line whose height is there before they are counted.
#[test]
fn the_row_keeps_its_height_and_a_teammate_without_such_a_chat_has_none() {
    for (size, height) in [(DESKTOP, 36.0), (PHONE, 44.0), (SMALL, 44.0)] {
        let mut uncounted = scene(crew::apart_scene);
        hand_offs(&mut uncounted, Vec::new());
        uncounted.crew_initiative_watched(&json!({"members": [], "ideas": []}));
        let mut busy = scene(crew::apart_scene);
        works(&mut busy, ASKED);
        for s in [uncounted, busy, scene(crew::apart_waiting_scene), scene(crew::apart_scene)] {
            let rt = runtime_with(s, size);
            assert_eq!(rect(&rt, ROW)[3], height, "{size:?}");
            let (one, other) = (rect(&rt, LINE), rect(&rt, IDEA_LINE));
            assert_eq!((one[1], one[3]), (other[1], other[3]), "beside each other at {size:?}");
            assert!(other[0] >= one[0] + one[2], "{one:?} {other:?}");
        }
    }
    let rt = runtime_with(scene(crew::simple_scene), DESKTOP);
    assert!(!present(&rt, ROW) && !present(&rt, "crew-other-work-strip"));
}

/// A press meant for one never lands on the other.
#[test]
fn the_two_keep_their_places_and_the_row_goes_to_the_one_that_begins_to_wait() {
    let waits = |s: &mut State| {
        let activity = json!({"sessions": {IDEAS: {"busy": true, "needsYou": true}}});
        s.rail.live.activity.replace(activity).expect("activity");
    };
    let mut wide = runtime_with(scene(crew::apart_scene), DESKTOP);
    let before = rect(&wide, LINE);
    update(&mut wide, waits);
    assert_eq!(rect(&wide, LINE), before, "nothing moves where both fit");

    let mut opened = scene(crew::apart_scene);
    waits(&mut opened);
    let mut small = runtime_with(scene(crew::apart_scene), SMALL);
    let ideas = rect(&small, IDEA_LINE);
    assert!(ideas[0] + ideas[2] > SMALL.0, "the row is wider than the page: {ideas:?}");
    update(&mut small, waits);
    for rt in [small, runtime_with(opened, SMALL)] {
        let (asked, ideas) = (rect(&rt, LINE), rect(&rt, IDEA_LINE));
        assert!(asked[0] + asked[2] <= ideas[0], "{asked:?} {ideas:?}");
        let words = words_in(&rt, IDEA_LINE);
        let (_, needs) = words.iter().find(|(words, _)| words == "Needs you").expect("it says so");
        assert!(needs[0] >= 0.0 && needs[0] + needs[2] <= SMALL.0, "{needs:?}");
    }
}

/// A chat that takes no new work has no place in the row, unless something in it is left to do.
#[test]
fn an_old_chat_is_in_the_row_only_while_it_waits_or_works() {
    let old = [(BEFORE, "teammates", true), (ASKED, "teammates", false), (IDEAS, "initiative", false)];
    let (key, mut s) = ("crew-apart-bima-teammates-before", scene(crew::apart_scene));
    chats(&mut s, &old);
    assert!(!present(&runtime_with(s, DESKTOP), key));

    let mut s = scene(crew::apart_scene);
    chats(&mut s, &old);
    works(&mut s, BEFORE);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, key) && present(&rt, LINE));
}

#[test]
fn the_chat_that_goes_on_leads_to_the_one_before_it() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_earlier_scene), size);
        assert!(says(&rt, "Earlier work for teammates"));
        tap_settled(&mut rt, "crew-apart-earlier");
        assert_eq!(rt.state.crew.crew_page, chat(BEFORE));
        assert!(says(&rt, "Rp 61.000") && !present(&rt, "crew-apart-earlier"), "nothing came before that one");
    }
    assert!(!present(&runtime_with(scene(crew::apart_open_scene), DESKTOP), "crew-apart-earlier"));
}

/// The turn is still open while its request waits: both are true, and the person is what it needs.
#[test]
fn the_dock_says_who_waits_and_not_that_they_work() {
    for size in [DESKTOP, PHONE, SMALL] {
        let mut rt = runtime_with(scene(crew::apart_asks_scene), size);
        assert!(present(&rt, CARD), "{size:?}");
        let words: Vec<String> = words_in(&rt, "crew-apart-foot").into_iter().map(|(words, _)| words).collect();
        assert_eq!(words, ["Bima needs you", "Stop"], "{size:?}");
        let (foot, stop) = (rect(&rt, "crew-apart-foot"), rect(&rt, "crew-apart-stop-bima-teammates"));
        assert!(foot[0] >= 0.0 && stop[0] + stop[2] <= size.0 && foot[3] <= 44.5, "one line: {foot:?} {stop:?}");

        update(&mut rt, |s| {
            s.crew_ui.approvals.apply(&json!({"requests": []})).expect("the request is gone");
        });
        let words: Vec<String> = words_in(&rt, "crew-apart-foot").into_iter().map(|(words, _)| words).collect();
        assert_eq!(words, ["You can only read this.", "Stop"], "{size:?}");
    }
}

/// The last row of the talk said it too, a hand above the card and the foot.
#[test]
fn a_chat_apart_in_code_says_once_who_needs_the_person() {
    for size in [DESKTOP, PHONE, SMALL] {
        let mut rt = runtime_with(scene(crew::apart_asks_code_scene), size);
        assert!(present(&rt, CARD), "{size:?}");
        let said = |rt: &Runtime<State>, words: &str| {
            rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(words)).count()
        };
        assert_eq!((said(&rt, "Bima needs you"), said(&rt, "What Bima did")), (1, 1), "{size:?}");
        let foot: Vec<String> = words_in(&rt, "crew-apart-foot").into_iter().map(|(words, _)| words).collect();
        assert_eq!(foot, ["Bima needs you", "Stop"], "{size:?}");

        update(&mut rt, |s| {
            s.crew_ui.approvals.apply(&json!({"requests": []})).expect("the request is gone");
        });
        // The words of who works shine, which draws them twice in one place.
        assert!(said(&rt, "Bima needs you") == 0 && says(&rt, "Bima is working"), "{size:?}");
    }
}

/// The question stands in the talk, and what the person can do here stays under it.
#[test]
fn the_way_back_is_in_the_bar_on_one_line_also_under_a_question() {
    for size in [DESKTOP, PHONE, SMALL] {
        let mut s = scene(crew::apart_open_scene);
        crate::crew::ask_scenes::questioned(&mut s, ASKED);
        let mut rt = runtime_with(s, size);
        let foot: Vec<String> = words_in(&rt, "crew-apart-foot").into_iter().map(|(words, _)| words).collect();
        assert_eq!(foot, ["Bima needs you"], "{size:?}");
        let question = rect(&rt, "crew-chat-question-q-asked");
        assert!(question[1] + question[3] <= rect(&rt, "crew-apart-foot")[1] + 0.5, "{size:?}: {question:?}");
        let (bar, back) = (rect(&rt, "crew-chat-head"), rect(&rt, BACK));
        assert!(back[1] >= bar[1] && back[1] + back[3] <= bar[1] + bar[3], "{size:?}: {back:?} in {bar:?}");
        assert!(back[0] + back[2] <= size.0, "{size:?}: {back:?}");
        let words = words_in(&rt, BACK);
        let [(words, at)] = words.as_slice() else { panic!("{words:?}") };
        assert_eq!(words, if size == DESKTOP { "Open Bima's chat" } else { "Open chat" });
        assert!(at[3] < 30.0, "one line: {at:?}");
        tap_settled(&mut rt, BACK);
        assert_eq!(rt.state.crew.crew_page, bima());
    }
}

/// Somebody who was let go has no chat to write in.
#[test]
fn work_of_somebody_who_left_leads_back_to_where_the_person_came_from() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::apart_left_scene);
        s.crew_ui.place_loaded = true;
        s.crew.enter(CrewPage::Activity);
        s.crew_address_sync();
        s.open_chat_in_place(ASKED);
        s.crew_address_sync();
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "14 kg are roasted") && says(&rt, "You can only read this."));
        assert!(!says(&rt, "Open Bima") && !says(&rt, "Open chat"));
        tap_settled(&mut rt, if size == DESKTOP { BACK } else { "crew-phone-back" });
        assert_eq!(rt.state.crew.crew_page, CrewPage::Activity);
    }
    // Opened by a link, nothing is behind it.
    let mut rt = runtime_with(scene(crew::apart_left_scene), DESKTOP);
    tap_settled(&mut rt, BACK);
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
}

#[test]
fn what_that_work_needs_is_at_the_teammate_on_today_and_in_a_notice() {
    let mut s = scene(crew::apart_waiting_scene);
    assert_eq!((waits_at_bima(&s), things_waiting(&s)), (1, 1));
    s.push.hide_content = false;
    s.open_crew_page(CrewPage::Schedule);
    let mut again = ledger(&s);
    s.apply(requests_frame(again.clone()));
    again[0]["requestId"] = json!("perm-new");
    s.apply(requests_frame(again));
    let told: Vec<_> = s.notify.sent.iter().map(|n| (n.title.as_str(), n.body.as_str())).collect();
    assert_eq!(told, [("Bima for teammates", "Bima wants to send the receipt to Toko Rasa")]);
    s.notification_clicked(&Target::Chat(ASKED.into()).encode());
    assert_eq!(s.crew.crew_page, chat(ASKED));

    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_waiting_scene), size);
        assert!(says(&rt, "Needs you"), "the row of his own chat says so");
        assert!(!present(&rt, CARD));
        tap_settled(&mut rt, LINE);
        assert!(present(&rt, CARD), "and leads to the request");
        update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
        assert!(present(&rt, CARD));
    }
}

/// A question is no request: only the chat's activity says that it waits.
#[test]
fn a_question_in_such_a_chat_counts_once_and_its_button_stays_when_nothing_is_counted() {
    let mut s = scene(crew::apart_scene);
    let activity = json!({"sessions": {ASKED: {"busy": true, "needsYou": true}}});
    s.rail.live.activity.replace(activity).expect("activity");
    assert_eq!((waits_at_bima(&s), things_waiting(&s)), (1, 1));
    // The host may not list what it was about any more.
    hand_offs(&mut s, Vec::new());
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!says(&rt, "Nina asked for"));
    assert!(says(&rt, "Bima's work for teammates") && says(&rt, "Needs you"));
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    assert!(says(&rt, "Bima needs your answer"));
}

#[test]
fn today_says_what_kind_of_work_goes_on() {
    let mut s = scene(crew::apart_scene);
    works(&mut s, IDEAS);
    s.open_crew_page(CrewPage::Today);
    assert!(says(&runtime_with(s, DESKTOP), "Bima is working on an idea"));
}

#[test]
fn work_nobody_asked_for_can_be_stopped_where_it_is_read() {
    let stops = |s: &State| {
        let sent = s.session.sync.sent.iter();
        sent.filter_map(|c| match c {
            Command::Call { kind: WsRequestType::CancelPrompt, payload, .. } => Some(payload["sessionId"].clone()),
            _ => None,
        })
        .collect::<Vec<Value>>()
    };
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_ideas_scene), size);
        // The talk says what goes on, and the foot does not say it again.
        let foot: Vec<String> = words_in(&rt, "crew-apart-foot").into_iter().map(|(words, _)| words).collect();
        assert_eq!(foot, ["You can only read this.", "Stop"], "{size:?}");
        assert!(says(&rt, "Bima is thinking…"));
        tap_settled(&mut rt, "crew-apart-stop-bima-ideas");
        assert_eq!(stops(&rt.state), [json!(IDEAS)]);
    }
    let mut s = scene(crew::apart_ideas_scene);
    s.crew_ui.groups.view_only = true;
    assert!(!present(&runtime_with(s, DESKTOP), "crew-apart-stop-bima-ideas"), "a device that only looks");
    assert!(!present(&runtime_with(scene(crew::apart_open_scene), DESKTOP), "crew-apart-stop-bima-teammates"), "nothing runs");
}

/// What Bima handed on to Raka, who still works on it.
fn on(id: &str, seq: i64, fields: &Value) -> Value {
    let mut row = json!({
        "memberId": "raka", "memberName": "Raka", "chatId": "raka-teammates", "state": "running", "finishedAt": null,
    });
    row.as_object_mut().expect("a row").extend(fields.as_object().expect("fields").clone());
    asked(seq, id, "Bima", &format!("Job {id}"), &row)
}

/// From his idea.
fn from_the_idea() -> Value {
    on("t-idea", 4, &json!({"fromTurnId": "own-idea", "fromChatTurnId": "idea-late-self"}))
}

/// While he worked for Nina, then on his idea, then in the talk.
fn handed_on(s: &mut State) {
    let rows = vec![
        asked(1, "t-stock", "Nina", "Check the Gayo stock", &json!({})),
        on("t-on", 2, &json!({"requestId": "r-t-stock", "fromTurnId": "t-stock", "fromChatTurnId": "crew-t-stock"})),
        // After the answers came back, from a turn the host does not list.
        on("t-after", 3, &json!({"requestId": "r-t-stock", "fromTurnId": "t-replies", "fromChatTurnId": "crew-t-replies"})),
        from_the_idea(),
        on("t-own", 5, &json!({"fromTurnId": "own-turn", "fromChatTurnId": "turn-9"})),
    ];
    hand_offs(s, rows);
}

#[test]
fn what_is_handed_on_from_there_stays_out_of_the_talk_and_leads_back_there() {
    let mut s = scene(crew::apart_scene);
    handed_on(&mut s);
    let from = |s: &State, id: &str| {
        let turn = s.crew_ui.rooms.group(&own_room("bima")).expect("his hand-offs").room.turn(id).expect("the hand-off").clone();
        s.asked_apart(&turn).map(|seat| seat.chat.to_owned())
    };
    let places: Vec<Option<String>> = ["t-stock", "t-on", "t-after", "t-idea", "t-own"].map(|id| from(&s, id)).into();
    let (asked, ideas) = (Some(ASKED.to_owned()), Some(IDEAS.to_owned()));
    assert_eq!(places, [None, asked.clone(), asked, ideas.clone(), None]);
    // An idea of before, by its turn's name: the chat that takes new work is the one meant.
    let before = [("bima-ideas-before", "initiative", true), (ASKED, "teammates", false), (IDEAS, "initiative", false)];
    chats(&mut s, &before);
    assert_eq!(from(&s, "t-idea"), ideas);
    chats(&mut s, &[(ASKED, "teammates", false), (IDEAS, "initiative", false)]);

    let mut rt = runtime_with(s, TALL);
    assert!(says(&rt, "Job t-own"), "asked in the talk itself");
    assert!(!says(&rt, "Job t-on") && !says(&rt, "Job t-after") && !says(&rt, "Job t-idea"));

    // Rows that read the same are one, so Activity has only this.
    update(&mut rt, |s| {
        hand_offs(s, vec![from_the_idea()]);
        s.open_crew_page(CrewPage::Activity);
    });
    tap_settled(&mut rt, "crew-activity-open-t-idea");
    assert_eq!(rt.state.crew.crew_page, chat(IDEAS));
}

#[test]
fn a_limit_that_was_reached_there_can_be_lifted_there() {
    let mut s = scene(crew::apart_scene);
    let cap = json!({
        "cause": "cap", "canContinue": true, "chatId": IDEAS, "chatTurnId": "crew-t-cap", "ask": null, "title": null,
        "fromMemberId": null, "fromMemberName": null, "fromTurnId": null, "fromChatTurnId": null,
    });
    hand_offs(&mut s, vec![asked(1, "t-cap", "Nina", "", &cap)]);
    s.open_chat_in_place(ASKED);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-group-continue-t-cap"), "another chat has nothing of it");

    let mut s = scene(crew::apart_scene);
    hand_offs(&mut s, vec![asked(1, "t-cap", "Nina", "", &cap)]);
    s.open_chat_in_place(IDEAS);
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, "crew-group-continue-t-cap");
    assert_eq!(calls(&rt.state, "crew_turn_continue").len(), 1);
}

#[test]
fn an_idea_opens_the_chat_it_really_runs_in() {
    let mut s = scene(crew::apart_scene);
    s.open_crew_page(CrewPage::Today);
    s.open_idea_chat("late");
    assert_eq!(s.crew.crew_page, chat(IDEAS));
    let mut idea = s.crew_ui.initiative.list.idea("late").expect("the idea").clone();
    idea.chat_id = Some("crew-bima".into());
    s.crew_ui.initiative.list.upsert(idea);
    s.open_idea_chat("late");
    assert_eq!(s.crew.crew_page, bima());
}

fn idea_watches(s: &State) -> usize {
    let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "initiative");
    s.session.sync.sent.iter().filter(asks).count()
}

#[test]
fn what_the_lines_count_is_read_where_they_show() {
    let mut s = scene(crew::apart_code_scene);
    s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("crew-bima".into()));
    assert!(s.counts_apart() && s.counts_own_ideas());
    s.session.status = client::link::Status::Live;
    s.crew_initiative_tick();
    assert_eq!(idea_watches(&s), 1);

    let mut s = scene(crew::chat_hand_offs_scene);
    assert!(!s.counts_apart() && !s.counts_own_ideas(), "an older host names no such chat");
    s.session.status = client::link::Status::Live;
    s.crew_initiative_tick();
    assert_eq!(idea_watches(&s), 0);
    assert!(s.apart_of("nina").next().is_none());
}

#[test]
fn a_line_says_which_day_it_was() {
    let noon = crate::ids::day_start(crate::ids::now_ms()) as i64 + 43_200_000;
    let day = 86_400_000;
    assert_eq!(when(noon, noon), None);
    assert_eq!(when(noon - day, noon).as_deref(), Some("yesterday"));
    assert_eq!(when(noon - 3 * day, noon), Some(format!("on {}", weekday(noon - 3 * day))));
}
