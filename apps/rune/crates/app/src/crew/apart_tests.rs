//! A teammate's own chat has one quiet line for the work others gave them and one for their ideas,
//! and nobody loses what that work needs from the person.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use super::*;
use crate::crew::apart_scenes::{ASKED, IDEAS, asked, hand_offs, works};
use crate::crew::rail_marks::member_waiting;
use crate::crew::today::things_waiting;
use crate::crew;
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const TALL: (f32, f32) = (1440.0, 1800.0);
const LINE: &str = "crew-apart-bima-teammates";
const IDEA_LINE: &str = "crew-apart-bima-ideas";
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
fn the_talk_has_one_line_for_the_rest_which_opens_it_to_read() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_scene), size);
        assert!(says(&rt, "Nina asked for 2 things today") && says(&rt, "Bima started 1 idea today"));
        assert!(says(&rt, "How much did we spend on packaging") && !says(&rt, "14 kg are roasted"));
        assert!(present(&rt, "composer-dock-crew-bima"));

        tap_settled(&mut rt, LINE);
        assert_eq!(rt.state.crew.crew_page, chat(ASKED));
        assert!(says(&rt, "Bima's work for teammates") && says(&rt, "14 kg are roasted"));
        assert!(present(&rt, "work-dock-bima-teammates") && !present(&rt, "composer-dock-bima-teammates"));
        assert!(says(&rt, "You can only read this."));

        tap_settled(&mut rt, "crew-apart-back-bima-teammates");
        assert_eq!(rt.state.crew.crew_page, bima());
    }
}

#[test]
fn code_has_the_same_lines_and_the_same_way_back() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_code_scene), size);
        assert!(says(&rt, "Nina asked for 2 things today") && says(&rt, "Bima started 1 idea today"));
        tap_settled(&mut rt, IDEA_LINE);
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
        assert!(rt.state.viewing().contains(IDEAS));
        assert!(says(&rt, "Two invoices are late") && !present(&rt, "composer-dock-bima-ideas"));
        assert!(present(&rt, "crew-apart-back-bima-ideas"));
    }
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
    let bodies: Vec<&str> = s.notify.sent.iter().map(|n| n.body.as_str()).collect();
    assert_eq!(bodies, ["Bima for teammates — needs approval"]);
    s.notification_clicked(&Target::Chat(ASKED.into()).encode());
    assert_eq!(s.crew.crew_page, chat(ASKED));

    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apart_waiting_scene), size);
        assert!(says(&rt, "Needs you"), "the line of his own chat says so");
        assert!(!present(&rt, CARD));
        tap_settled(&mut rt, LINE);
        assert!(present(&rt, CARD), "and leads to the request");
        update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
        assert!(present(&rt, CARD));
    }
}

/// A question is no request: only the chat's activity says that it waits.
#[test]
fn a_question_in_such_a_chat_counts_once_and_its_line_stays_when_nothing_is_counted() {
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
        assert!(says(&rt, "Bima is working"));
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
    assert_eq!(places, [None, asked.clone(), asked, ideas, None]);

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
    assert_eq!(when(noon, noon), "today");
    assert_eq!(when(noon - day, noon), "yesterday");
    assert_eq!(when(noon - 3 * day, noon), format!("on {}", weekday(noon - 3 * day)));
}
