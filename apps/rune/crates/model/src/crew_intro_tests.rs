use serde_json::{Value, json};

use super::*;

const HOUR: u64 = 60 * 60 * 1000;
const NOW: u64 = 1_800_000_000_000;

fn crew(members: Value) -> State {
    let mut crew = State::default();
    crew.apply_watch(json!({ "members": members })).expect("a crew view");
    crew
}

fn sari(hired: u64) -> CrewMemberView {
    let crew = crew(json!([{"id": "sari", "name": "Sari", "title": "Writer", "chatId": "crew-sari", "createdAt": hired}]));
    crew.members[0].clone()
}

#[test]
fn the_hidden_text_names_the_role_and_carries_no_control_marker() {
    let text = first_prompt("Menu  writer");
    assert!(text.contains("Your role is Menu writer."), "{text}");
    assert!(text.contains("exactly one question"));
    assert!(text.contains("the user's language"));
    assert!(!text.contains('['), "a bracket could read as a marker to an agent: {text}");
    assert!(hired_marker(&text).is_none(), "the hidden text never draws as the marker");
}

#[test]
fn a_marker_reads_back_its_title() {
    assert_eq!(marker("Writer"), "Hired · Writer");
    assert_eq!(hired_marker(&marker("Chief of staff")), Some("Chief of staff"));
    assert_eq!(hired_marker(&marker("  ")), Some("Teammate"));
    for other in ["Hired · ", "Hired", "Hired · Writer\nand more", "We Hired · Writer", "Routine · Writer"] {
        assert_eq!(hired_marker(other), None, "{other:?}");
    }
}

#[test]
fn a_member_is_new_for_a_day() {
    let quiet = ChatActivity::default();
    assert!(is_new(&sari(NOW - 23 * HOUR), &quiet, NOW));
    assert!(!is_new(&sari(NOW - 25 * HOUR), &quiet, NOW));
    let mut undated = sari(NOW);
    undated.rest.remove("createdAt");
    assert!(!is_new(&undated, &quiet, NOW));
}

#[test]
fn a_member_who_finished_a_turn_is_not_new() {
    let mut activity = ChatActivity::default();
    activity.replace(json!({"sessions": {"crew-sari": {"busy": true}}})).expect("activity");
    assert!(is_new(&sari(NOW - HOUR), &activity, NOW), "the first turn is still running");
    activity
        .replace(json!({"sessions": {"crew-sari": {"turnEnd": {"seq": 4, "logEpoch": "a"}}}}))
        .expect("activity");
    assert!(!is_new(&sari(NOW - HOUR), &activity, NOW));
}

#[test]
fn a_new_hire_stays_unspoken_until_something_starts() {
    let mut activity = ChatActivity::default();
    let mut fresh = sari(NOW - HOUR);
    assert!(unspoken(&fresh, &activity, NOW), "the chat opened and nothing was said");
    assert!(!unspoken(&sari(NOW - 25 * HOUR), &activity, NOW));
    activity.replace(json!({"sessions": {"crew-sari": {"busy": true}}})).expect("activity");
    assert!(!unspoken(&fresh, &activity, NOW));
    fresh.chat_id = None;
    assert!(unspoken(&fresh, &activity, NOW));
}

#[test]
fn it_is_the_first_day_only_while_everyone_is_new() {
    let quiet = ChatActivity::default();
    let both = |leo: u64| {
        crew(json!([
            {"id": "sari", "name": "Sari", "createdAt": NOW - HOUR},
            {"id": "leo", "name": "Leo", "createdAt": leo}
        ]))
    };
    assert!(first_day(&both(NOW - 2 * HOUR), &quiet, NOW));
    assert!(!first_day(&both(NOW - 48 * HOUR), &quiet, NOW));
    assert!(!first_day(&State::default(), &quiet, NOW));
}

#[test]
fn today_asks_the_chief_of_staff_before_the_member_last_used() {
    let mut team = crew(json!([
        {"id": "leo", "name": "Leo", "title": "Inbox"},
        {"id": "nina", "name": "Nina", "title": "Chief of Staff"},
        {"id": "bima", "name": "Bima", "title": "Bookkeeping"}
    ]));
    team.last_member = Some("bima".into());
    assert_eq!(today_target(&team).map(|m| m.id.as_str()), Some("nina"));
    team.members.retain(|m| m.id != "nina");
    assert_eq!(today_target(&team).map(|m| m.id.as_str()), Some("bima"));
    assert!(today_target(&State::default()).is_none());
}

#[test]
fn ideas_come_from_the_jobs_once_each_with_the_targets_first() {
    let mut team = crew(json!([
        {"id": "a", "name": "A", "title": "Inbox"},
        {"id": "b", "name": "B", "title": "Email helper"},
        {"id": "c", "name": "C", "title": "Bookkeeping"},
        {"id": "d", "name": "D", "title": "Juggler"},
        {"id": "e", "name": "E", "title": "Instagram"},
        {"id": "f", "name": "F", "title": "Researcher"}
    ]));
    let offered = |team: &State| {
        ideas(team).iter().map(|(idea, m)| (idea.words, m.name.clone())).collect::<Vec<_>>()
    };
    assert_eq!(
        offered(&team),
        [
            ("Sort this week's email", "A".to_owned()),
            ("Who hasn't paid yet?", "C".to_owned()),
            ("A post for this week", "E".to_owned())
        ],
        "each names whose job it came from"
    );
    team.last_member = Some("f".into());
    assert_eq!(offered(&team)[0], ("Compare three suppliers", "F".to_owned()));
    team.members.retain(|m| m.id == "d");
    assert!(ideas(&team).is_empty());
}

#[test]
fn todays_headline_names_what_waits_then_the_first_day_then_the_time_of_day() {
    assert_eq!(headline(3, true, 9), "3 things need you");
    assert_eq!(headline(0, true, 9), "Your crew is settling in");
    let greetings = [(4, "Good evening"), (5, "Good morning"), (11, "Good morning"), (12, "Good afternoon"), (18, "Good evening")];
    for (hour, words) in greetings {
        assert_eq!(headline(0, false, hour), words, "{hour}");
    }
}

#[test]
fn the_line_under_the_headline_counts_only_what_there_is() {
    let counts = Counts { working: 2, done: 12, ideas: 1 };
    assert_eq!(counts.words(Some(0), false), ["2 working", "12 done today", "1 idea"]);
    assert_eq!(Counts::default().words(Some(0), false), ["nobody needs you"]);
    assert_eq!(Counts::default().words(Some(0), true), ["first day"]);
    assert!(Counts::default().words(Some(1), false).is_empty(), "the headline says who does");
    assert!(Counts::default().words(None, false).is_empty(), "nobody has said yet");
    assert_eq!(counts.words(None, false).len(), 3, "what is known is said");
}
