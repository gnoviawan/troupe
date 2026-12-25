use serde::Deserialize;
use serde_json::{Value, json};

use super::*;

fn member(extra: &Value) -> MemberInitiative {
    let mut value = json!({
        "memberId": "leo", "revision": 3, "level": "suggest", "everyMs": 1_800_000, "stopAtPercent": 80,
        "maxLooksPerDay": 12, "maxActsPerDay": 10, "looksToday": 0, "lastLooks": [], "mutedTopics": [],
        "hours": hours(&["mon", "tue", "wed", "thu", "fri", "sat"], "08:00", "20:00"),
        "looks": [look("a", "Mail", true)],
    });
    value.as_object_mut().expect("a member").extend(extra.as_object().expect("fields").clone());
    MemberInitiative::deserialize(value).expect("a member")
}

fn look(id: &str, app: &str, on: bool) -> Value {
    json!({"id": id, "memberId": "leo", "revision": 1, "enabled": on, "label": format!("{app} · list_messages"), "source": {}})
}

fn hours(days: &[&str], from: &str, to: &str) -> Value {
    json!({"days": days, "from": from, "to": to, "timezone": "Asia/Jakarta"})
}

fn hours_of(days: &[&str], from: &str, to: &str) -> Hours {
    Hours::deserialize(hours(days, from, to)).expect("hours")
}

#[test]
fn each_setting_is_one_field_of_the_payload() {
    let night = hours_of(&["mon", "sun"], "22:00", "06:30");
    for (setting, payload) in [
        (Setting::Level(Level::Suggest), json!({"level": "suggest"})),
        (Setting::Level(Level::Quiet), json!({"level": "quiet"})),
        (Setting::Every(900_000), json!({"everyMs": 900_000})),
        (Setting::Hours(night), json!({"hours": hours(&["mon", "sun"], "22:00", "06:30")})),
        (Setting::StopAt(70), json!({"stopAtPercent": 70})),
        (Setting::LooksPerDay(13), json!({"maxLooksPerDay": 13})),
        (Setting::Model(Some("opus".into())), json!({"model": "opus"})),
        (Setting::Model(None), json!({"model": null})),
    ] {
        let (name, value) = setting.payload();
        assert_eq!(json!({ name: value }), payload);
    }
}

#[test]
fn a_setting_shows_until_the_host_has_it() {
    let mut shown = member(&json!({}));
    let setting = Setting::LooksPerDay(20);
    assert!(!setting.is_in(&shown));
    setting.apply(&mut shown);
    assert_eq!(shown.max_looks_per_day, 20);
    assert!(setting.is_in(&shown));
    assert!(Setting::Model(None).is_in(&shown));
}

#[test]
fn hours_read_as_the_days_and_the_times() {
    let week = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    for (days, from, to, words) in [
        (&week[..6], "08:00", "20:00", "Mon to Sat, 08 to 20"),
        (&week[..], "00:00", "12:00", "Every day, 00 to 12"),
        (&week[..5], "08:30", "17:00", "Mon to Fri, 08:30 to 17:00"),
        (&["mon", "wed", "fri"][..], "08:00", "20:00", "Mon, Wed, Fri, 08 to 20"),
        (&["sat", "sun"][..], "22:00", "06:00", "Sat, Sun, 22 to 06"),
        (&["tue"][..], "08:00", "20:00", "Tue, 08 to 20"),
    ] {
        assert_eq!(hours_of(days, from, to).words(), words);
    }
}

#[test]
fn a_day_turns_over_in_the_weeks_order_and_one_always_stays() {
    let some = hours_of(&["wed", "mon"], "08:00", "20:00");
    assert_eq!(some.toggled("tue").expect("three days").days, ["mon", "tue", "wed"]);
    assert_eq!(some.toggled("mon").expect("one day").days, ["wed"]);
    assert_eq!(hours_of(&["wed"], "08:00", "20:00").toggled("wed"), None);
}

#[test]
fn the_hint_names_the_apps_and_counts_the_week() {
    let quiet = member(&json!({"level": "quiet"}));
    assert_eq!(quiet.hint(3), "Routines only");
    assert_eq!(member(&json!({})).hint(0), "Looks at Mail");
    assert_eq!(member(&json!({})).hint(1), "Looks at Mail, 1 idea this week");
    let two = json!({"looks": [look("a", "Mail", true), look("b", "Mail", true), look("c", "Sheets", true)]});
    assert_eq!(member(&two).hint(2), "Looks at Mail and Sheets, 2 ideas this week");
    let three = json!({"looks": [look("a", "Mail", true), look("b", "Shop", true), look("c", "Sheets", true)]});
    assert_eq!(member(&three).hint(0), "Looks at 3 apps");
    let off = member(&json!({"looks": [look("a", "Mail", false)]}));
    assert!(!off.looks_somewhere());
    assert_eq!(off.hint(0), "Nothing to look at yet");
}

#[test]
fn a_look_says_how_it_ended() {
    let run = |outcome: &str, reason: Option<&str>, ideas: u32| {
        let value = json!({"runId": "r", "lookId": "a", "at": 1, "outcome": outcome, "reason": reason, "ideas": ideas});
        LookRun::deserialize(value).expect("a look").words("Leo")
    };
    for (outcome, reason, ideas, words) in [
        ("ideas", None, 1, "1 idea"),
        ("ideas", None, 3, "3 ideas"),
        ("no_ideas", None, 0, "Nothing new"),
        ("skipped", Some("paused"), 0, "Stopped, it was paused"),
        ("skipped", Some("cancelled"), 0, "Stopped, something was changed here"),
        ("failed", Some("agent_sign_in_needed"), 0, "Leo's agent needs you to sign in"),
        ("failed", Some("agent_did_not_start"), 0, "Leo's agent didn't start"),
        ("failed", Some("app_unavailable: Mail"), 0, "Mail didn't answer"),
        ("failed", Some("something_new"), 0, "Couldn't look"),
        ("later", None, 0, "Ended"),
    ] {
        assert_eq!(run(outcome, reason, ideas), words);
    }
}
