use serde_json::{Value, json};

use super::*;

const NOON: i64 = 1_000_000_000;

fn member(extra: &Value) -> MemberInitiative {
    let mut value = json!({
        "memberId": "leo", "revision": 3, "level": "suggest", "everyMs": 1_800_000, "stopAtPercent": 80,
        "maxLooksPerDay": 12, "maxActsPerDay": 10, "looksToday": 2, "mutedTopics": [], "lastLooks": [],
        "hours": {"days": ["mon"], "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"},
        "looks": [{"id": "l1", "memberId": "leo", "revision": 1, "enabled": true, "label": "Mail · list_messages",
            "source": {"kind": "app_items"}, "failing": false, "lastCheckedAt": NOON}],
    });
    let fields = value.as_object_mut().expect("a member");
    fields.extend(extra.as_object().expect("fields").clone());
    serde_json::from_value(value).expect("a readable member")
}

fn line(extra: Value) -> Option<Looked> {
    member(&extra).looked("Leo", 5, NOON + 60_000, |ms| format!("at {ms}"))
}

fn words(extra: Value) -> String {
    line(extra).expect("a line").words
}

fn idea(id: &str, state: &str) -> Value {
    json!({
        "id": id, "memberId": "leo", "title": "Answer Pak Budi", "text": "Write Pak Budi a reply about the late order.",
        "why": "He wrote twice", "topic": "late orders", "source": "Mail · list_messages",
        "createdAt": 1, "expiresAt": 2, "state": state,
    })
}

#[test]
fn unknown_words_and_broken_rows_hide_nothing_else() {
    let mut list = Initiative::default();
    list.replace(&json!({
        "members": [
            {"memberId": "leo", "level": "turbo", "holding": {"reason": "moon_phase"},
             "lastLooks": [{"runId": "r", "lookId": "l", "at": 1, "outcome": "dreamt"}], "newField": 1},
            {"no": "id"},
        ],
        "ideas": [idea("a", "new"), idea("b", "parked"), {"id": "c"}],
        "offers": [],
    }));
    assert_eq!(list.status, Status::Ready);
    let leo = list.member("leo").expect("the member");
    assert_eq!((leo.level, leo.last_looks[0].outcome), (Level::Unknown, LookOutcome::Unknown));
    let said = leo.looked("Leo", 0, 0, |_| String::new()).expect("a line");
    assert_eq!(said.words, "Leo · Not looking around now");
    assert_eq!(list.members().len(), 1);
    assert_eq!(list.ideas().len(), 2);
    assert!(list.idea("a").expect("a").waits());
    assert!(!list.idea("b").expect("b").waits(), "a state nobody here knows is not offered");
    assert_eq!(list.waiting("leo"), 1);
}

#[test]
fn a_view_without_ideas_is_an_older_host() {
    let mut list = Initiative::default();
    list.replace(&json!({"members": []}));
    assert_eq!(list.status, Status::Unsupported);
    list.replace(&json!({"members": [], "ideas": []}));
    assert_eq!(list.status, Status::Ready);
}

#[test]
fn the_app_is_the_label_without_its_tool() {
    let with = |source: &str| {
        let mut value = idea("a", "new");
        value["source"] = json!(source);
        serde_json::from_value::<CrewIdea>(value).expect("an idea").app().map(str::to_owned)
    };
    assert_eq!(with("Mail · list_messages").as_deref(), Some("Mail"));
    assert_eq!(with("Toko · Surabaya · list_orders").as_deref(), Some("Toko · Surabaya"));
    assert_eq!(with("Mail").as_deref(), Some("Mail"));
    assert_eq!(with(""), None);
}

#[test]
fn a_text_the_title_already_says_shows_once() {
    let mut value = idea("a", "new");
    value["text"] = json!("Answer Pak Budi ");
    let same: CrewIdea = serde_json::from_value(value).expect("an idea");
    assert_eq!(same.more_than_title(), None);
    let more: CrewIdea = serde_json::from_value(idea("a", "new")).expect("an idea");
    assert_eq!(more.more_than_title(), Some("Write Pak Budi a reply about the late order."));
    assert_eq!(more.first_line(), "Idea · Answer Pak Budi");
}

#[test]
fn each_reason_reads_in_plain_words() {
    let held = |reason: &str| words(json!({"holding": {"reason": reason}, "looksToday": 12}));
    assert_eq!(held("paused"), "Leo · Paused");
    assert_eq!(held("plan_limit"), "Leo · Plan is above 80%");
    assert_eq!(held("daily_limit"), "Leo · Looked 12 times today");
    assert_eq!(held("ideas_waiting"), "Leo · Waiting for you to answer 5 ideas");
    assert_eq!(held("failing"), "Leo · Couldn't look. Trying again tomorrow");
    assert_eq!(held("no_looks"), "Leo · Nothing to look at yet");
    assert_eq!(held("agent_not_supported"), "Leo · Can't look around with this AI");
    let back = json!({"holding": {"reason": "outside_hours", "until": NOON + 120_000}});
    assert_eq!(words(back), format!("Leo · Back at {}", NOON + 120_000));
    assert_eq!(line(json!({"level": "quiet", "holding": {"reason": "paused"}})), None);
}

#[test]
fn a_reason_that_ended_by_the_clock_is_over() {
    let over = json!({"holding": {"reason": "outside_hours", "until": NOON}});
    let said = line(over.clone()).expect("a line");
    assert_eq!((said.words.as_str(), said.held), ("Leo checked Mail", false));
    let mut list = Initiative::default();
    list.replace(&json!({"members": [{"memberId": "leo", "holding": over["holding"].clone()}], "ideas": []}));
    assert_eq!(list.next_change(NOON - 5), Some(NOON));
    assert_eq!(list.next_change(NOON), None);
}

#[test]
fn a_check_says_what_came_of_it() {
    let look = |outcome: &str, at: i64| json!({"lastLooks": [{"runId": "r", "lookId": "l1", "at": at, "outcome": outcome, "ideas": 1}]});
    assert_eq!(line(json!({})).expect("a line").at, Some(NOON));
    assert_eq!(words(look("ideas", NOON - 20)), "Leo checked Mail");
    assert_eq!(words(look("no_ideas", NOON + 1)), "Leo checked Mail · Nothing new");
    assert_eq!(words(json!({})), "Leo checked Mail", "a look that has not ended may still find something");
    assert_eq!(words(look("no_ideas", NOON - 900_000)), "Leo checked Mail", "that look was an earlier check's");
    let mut failing = json!({"looks": [{"id": "l1", "memberId": "leo", "enabled": true, "label": "Mail · x", "failing": true, "lastCheckedAt": NOON}]});
    let said = line(failing.clone()).expect("a line");
    assert_eq!((said.words.as_str(), said.at), ("Leo couldn't check Mail", None), "that time is of a check that worked");
    failing["looks"][0]["failing"] = json!(false);
    failing["looks"][0]["lastCheckedAt"] = Value::Null;
    assert_eq!(words(failing), "Leo hasn't looked yet");
}

#[test]
fn offers_come_with_the_view_and_an_older_host_has_none() {
    let mut list = Initiative::default();
    list.replace(&json!({"members": [], "ideas": [], "offers": [
        {"id": "a", "memberId": "leo", "label": "Read", "toolName": "Read", "allFilesInFolder": true, "yeses": 5, "lastAt": 2},
        {"id": "broken"},
        {"id": "b", "memberId": "leo", "label": "Label mail", "yeses": 6, "lastAt": 1},
    ]}));
    let ids = |list: &Initiative| list.offers().iter().map(|offer| offer.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&list), ["a", "b"]);
    list.remove_offer("a");
    assert_eq!(ids(&list), ["b"]);
    list.replace(&json!({"members": [], "ideas": []}));
    assert_eq!(list.status, Status::Ready);
    assert!(list.offers().is_empty());
}
