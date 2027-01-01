//! Activity as a person reads it: the days, the search, equal rows in one line, and the place in a
//! chat that a row opens.

use client::link::Status;
use client::ws::{Command, Output};
use model::crew::CrewPage;
use model::crew_activity::Filter;
use model::crew_requests::Heard;
use rune::Runtime;
use serde_json::{Value, json};

use crate::crew::routines::RunsOf;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn open(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The box of the element keyed `key`: left, top, right, bottom.
fn sides(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("no element keyed {key}")).rect;
    [x, y, x + w, y + h]
}

#[test]
fn the_rows_stand_under_their_days_newest_first() {
    let rt = open(crew::activity_scene, DESKTOP);
    let top = |words: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.role == "heading" && e.text.as_deref() == Some(words));
        found.unwrap_or_else(|| panic!("no heading {words}")).rect[1]
    };
    assert!(top("Today") < top("Yesterday"));
    assert!(top("Yesterday") < sides(&rt, "crew-activity-r3")[1], "what failed yesterday");
    assert!(sides(&rt, "crew-activity-r1")[3] < top("Yesterday"), "what ran this morning");
    assert!(says(&rt, "“When a customer emails” didn't finish") && says(&rt, "Leo finished “Morning inbox sweep”"));
}

#[test]
fn an_answer_says_where_it_came_from_when_that_was_another_device() {
    let said = |device: &str| {
        let mut s = State::default();
        crew::activity_scene(&mut s);
        s.session.device_id = "me".into();
        let asked = s.crew_ui.approvals.requests.iter_mut().find(|r| r.request_id == "yes-bima").expect("Bima's");
        let answer = asked.answer.as_mut().expect("an answer");
        (answer.device_id, answer.device_name) = (Some(device.into()), Some("Rune on Linux".into()));
        let row = "crew-activity-detail-yes-bima";
        let all = runtime_with(s, DESKTOP).elements();
        all.into_iter().find(|e| e.key.as_deref() == Some(row)).and_then(|e| e.text).unwrap_or_default().to_string()
    };
    assert!(said("other").ends_with("from Troupe on Linux"), "{}", said("other"));
    assert!(!said("me").contains("from"), "{}", said("me"));
}

#[test]
fn a_search_looks_through_names_titles_and_details_and_ends_in_one_press() {
    let words = |words: &str| {
        let mut s = State::default();
        crew::activity_scene(&mut s);
        s.crew_ui.feeds.activity.search = rune::TextEdit::new(words);
        runtime_with(s, DESKTOP)
    };
    let rt = words("CUSTOMER emails");
    assert!(present(&rt, "crew-activity-r3") && !present(&rt, "crew-activity-r4"));
    let rt = words("bima");
    assert!(present(&rt, "crew-activity-yes-bima") && !present(&rt, "crew-activity-r3"));
    let rt = words("42 emails");
    assert!(present(&rt, "crew-activity-r1") && !present(&rt, "crew-activity-yes-bima"));

    let mut rt = open(crew::activity_no_match_scene, DESKTOP);
    assert!(says(&rt, "Nothing matches “invoice from Pak Budi” in the last 7 days."));
    tap(&mut rt, "crew-activity-show-all");
    assert!(present(&rt, "crew-activity-r1") && rt.state.crew_ui.feeds.activity.search.text.is_empty());
}

#[test]
fn an_empty_filter_leads_back_to_everything() {
    let mut s = State::default();
    crew::activity_failed_scene(&mut s);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": []}));
    let mut rt = runtime_with(s, PHONE);
    assert!(says(&rt, "Nothing failed in the last 7 days."));
    tap(&mut rt, "crew-activity-show-all");
    assert_eq!(rt.state.crew_ui.feeds.filter, Filter::All);
    assert!(present(&rt, "crew-activity-auto-leo") && !present(&rt, "crew-activity-show-all"));
}

#[test]
fn a_list_that_could_not_be_read_never_says_that_nothing_failed() {
    for size in [DESKTOP, PHONE] {
        let mut rt = open(crew::activity_unread_scene, size);
        assert!(says(&rt, "Could not read what the routines did.") && present(&rt, "crew-activity-runs-failed-retry"));
        assert!(!present(&rt, "crew-activity-empty"), "nobody knows whether anything failed: {size:?}");
        // What was read is still there.
        rt.state.crew_ui.feeds.filter = Filter::All;
        let rt = runtime_with(rt.state, size);
        assert!(present(&rt, "crew-activity-auto-leo") && present(&rt, "crew-activity-runs-failed"));
    }
}

#[test]
fn a_search_is_there_on_the_way_back_from_a_row_and_ends_with_the_page() {
    let mut rt = open(crew::activity_search_scene, DESKTOP);
    let poll = |rt: &mut Runtime<State>| {
        rt.update_if(|s, tx| s.crew_activity_poll(tx));
        rt.frame(0.016);
    };
    tap(&mut rt, "crew-activity-open-r3");
    assert_ne!(rt.state.crew.crew_page, CrewPage::Activity, "the row led to its chat");
    poll(&mut rt);
    rt.state.open_crew_page(CrewPage::Activity);
    poll(&mut rt);
    assert_eq!(rt.state.crew_ui.feeds.activity.search.text, "customer");
    rt.state.open_crew_page(CrewPage::Today);
    poll(&mut rt);
    assert_eq!(rt.state.crew_ui.feeds.activity.search.text, "");
}

#[test]
fn equal_rows_of_one_hour_are_one_line_that_opens() {
    let mut rt = open(crew::activity_scene, DESKTOP);
    assert!(says(&rt, "6 times") && !present(&rt, "crew-activity-e3"));
    let titles = |rt: &Runtime<State>| {
        rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Leo finished “When a customer emails”")).count()
    };
    assert_eq!(titles(&rt), 1);
    tap(&mut rt, "crew-activity-times-e1");
    for n in 1..=6 {
        assert!(present(&rt, &format!("crew-activity-e{n}")), "run {n}");
    }
    assert_eq!(titles(&rt), 1, "what they have in common is said once");
    tap(&mut rt, "crew-activity-times-e1");
    assert!(!present(&rt, "crew-activity-e3"));
}

#[test]
fn a_row_keeps_its_button_in_reach_and_off_its_words() {
    for (size, height) in [(DESKTOP, 28.0), (PHONE, 44.0)] {
        let rt = open(crew::activity_scene, size);
        let (row, fix) = (sides(&rt, "crew-activity-open-r3"), sides(&rt, "crew-activity-do-r3"));
        let why = sides(&rt, "crew-activity-detail-r3");
        assert!(fix[3] - fix[1] >= height, "{size:?}: {fix:?}");
        // Beside the words, or on a phone under them, as on the Schedule.
        let apart = if size == PHONE { why[3] <= fix[1] && fix[0] <= why[0] + 1.0 } else { why[2] <= fix[0] };
        assert!(apart && fix[2] <= row[2] && fix[3] <= row[3], "{size:?}: {why:?} {fix:?} {row:?}");
        let field = sides(&rt, "crew-activity-search");
        let whose = sides(&rt, "crew-activity-member");
        assert!(field[2] <= whose[0], "the search is left of whose it is: {size:?}");
        assert!((field[1] - whose[1]).abs() < 0.5 && (field[3] - whose[3]).abs() < 0.5, "and as tall: {field:?} {whose:?} {size:?}");
    }
}

#[test]
fn a_run_opens_its_chat_where_it_ran() {
    let mut s = State::default();
    crew::marker_simple_scene(&mut s);
    // The run was long ago: everything said since is under it.
    let said = s.session.chat.acp.messages.get_mut("crew-mia").expect("her chat");
    said.extend((0..60).map(|n| {
        let words = format!("Answer {n}, in a line of its own.");
        let message = json!({
            "id": format!("later-{n}"), "role": "agent", "blocks": [{"type": "text", "text": words}],
            "streaming": false, "timestamp": 10.0 + f64::from(n),
        });
        serde_json::from_value(message).expect("a message")
    }));
    s.crew_routines_watched(&json!({"routines": []}));
    let now = crate::ids::now_ms() as i64;
    let run = json!({
        "runId": "r1", "routineId": "sweep", "memberId": "mia", "routineName": "Morning inbox sweep", "status": "succeeded",
        "scheduledFor": now, "startedAt": now, "finishedAt": now, "chatId": "crew-mia",
    });
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": [run]}));
    s.open_crew_page(CrewPage::Activity);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-activity-open-r1");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "mia".into() });
    let marker = "crew-routine-marker-turn:routine-r1";
    assert!(!present(&rt, marker), "a chat opens at its end, and the run is far above it");
    // The test runtime has no poll of its own.
    for _ in 0..3 {
        rt.update_if(|s, tx| s.crew_activity_poll(tx));
        rt.frame(0.016);
    }
    let [_, top, _, bottom] = sides(&rt, marker);
    assert!(top >= 0.0 && bottom <= DESKTOP.1, "the run is on screen: {top} to {bottom}");
}

#[test]
fn needs_you_is_said_to_be_empty_only_when_nobody_waits() {
    const NOTHING: &str = "Nothing needs you right now.";
    let chats = |s: &mut State, of: Value| {
        s.rail.live.activity.replace(json!({ "sessions": of })).expect("the chats");
    };
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::activity_needs_you_scene(&mut s);
        s.crew_ui.approvals.apply(&json!({"requests": []})).expect("no requests");
        chats(&mut s, json!({}));
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, NOTHING), "{size:?}");
        let mut then = |change: &dyn Fn(&mut State), words: &str| {
            rt.update_if(|s, _| {
                change(s);
                true
            });
            rt.frame(0.016);
            assert!(says(&rt, words), "{words} at {size:?}");
            assert!(words == NOTHING || !says(&rt, NOTHING), "{words} at {size:?}");
        };
        // A question is no request, so it is in no list of this page.
        let asks = |s: &mut State| chats(s, json!({"crew-raka": {"needsYou": true}}));
        then(&asks, "No request waits here. A teammate needs you in their chat.");
        then(&|s| s.crew_ui.feeds.member = Some("raka".into()), "No request waits here. Raka needs you in their chat.");
        then(&|s| s.crew_ui.feeds.member = Some("bima".into()), "Nothing from Bima needs you right now.");
        then(&|s| s.crew_ui.feeds.member = None, "No request waits here. A teammate needs you in their chat.");
        then(&|s| chats(s, json!({})), NOTHING);
        then(&|s| s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 })), "Checking what needs you…");
    }
}

#[test]
fn a_routine_that_slept_or_was_stopped_is_a_quiet_row_and_no_failure() {
    let mut rt = open(crew::activity_scene, DESKTOP);
    assert!(says(&rt, "“Morning inbox sweep” didn't run") && says(&rt, "Skipped, your computer was asleep"));
    assert!(says(&rt, "“Stock update to regulars” didn't finish") && says(&rt, "Stopped by you"));
    tap(&mut rt, "crew-activity-filter/3");
    assert!(present(&rt, "crew-activity-r3") && !present(&rt, "crew-activity-r5") && !present(&rt, "crew-activity-r2"));
}

#[test]
fn requests_the_computer_refuses_to_list_are_said_once_with_a_way_to_ask_again() {
    const REFUSED: &str = "Could not check what needs you. Troupe keeps trying.";
    const LOADING: &str = "Loading what your crew did…";
    let times = |rt: &Runtime<State>, words: &str| {
        rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(words)).count()
    };
    for size in [DESKTOP, PHONE] {
        for filter in [Filter::All, Filter::NeedsYou, Filter::Sent] {
            let mut s = State::default();
            crew::activity_requests_refused_scene(&mut s);
            s.crew_ui.feeds.filter = filter;
            s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": []}));
            let mut rt = runtime_with(s, size);
            assert_eq!(times(&rt, REFUSED), 1, "{filter:?} at {size:?}");
            assert!(!says(&rt, LOADING), "{filter:?} at {size:?}: it can stay away for good");
            tap(&mut rt, "crew-activity-requests-failed-retry");
            assert_eq!(rt.state.crew_ui.approvals.heard, Heard::Nothing);
            let asked = rt.state.session.sync.sent.iter().any(|c| matches!(c, Command::Watch { scope, .. } if scope == "requests"));
            assert!(asked, "{filter:?} at {size:?}");
        }
        // What failed is not in that list, so the page says what it knows of it.
        let mut s = State::default();
        crew::activity_requests_refused_scene(&mut s);
        s.crew_ui.feeds.filter = Filter::Failed;
        s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": []}));
        let rt = runtime_with(s, size);
        assert!(says(&rt, "Nothing failed in the last 7 days.") && times(&rt, REFUSED) == 0, "{size:?}");
    }
}
