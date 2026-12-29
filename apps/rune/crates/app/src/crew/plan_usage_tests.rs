use serde_json::json;

use super::*;
use crate::crew;
use crate::tests::{runtime_with, tap};

type Told = (String, Vec<String>, i64);

fn shown(s: &State) -> Vec<Told> {
    let told = |a: Account<'_>| (a.name, a.users.into_iter().map(str::to_owned).collect(), a.reading.percent);
    accounts(s).into_iter().map(told).collect()
}

fn told(name: &str, users: &[&str], percent: i64) -> Told {
    (name.to_owned(), users.iter().map(|user| (*user).to_owned()).collect(), percent)
}

fn scene() -> State {
    let mut s = State::default();
    crew::code_home_scene(&mut s);
    s
}

#[test]
fn each_account_has_one_row_with_who_uses_it() {
    let mut s = scene();
    assert_eq!(shown(&s), [told("Work", &["Leo", "Mia"], 96), told("ChatGPT", &["Raka"], 38)], "Default says nothing");

    // Mia's chat runs an account of its own.
    let claude = s.account_group_mut(Provider::Claude);
    let snapshot = claude.snapshot.as_mut().expect("the accounts");
    snapshot["accounts"].as_array_mut().expect("rows").push(json!({"id": "a2", "name": "Home", "signedIn": true}));
    snapshot["chatAccounts"] = json!({"crew-mia": "a2"});
    assert_eq!(shown(&s)[0], told("Work", &["Leo"], 96), "nothing is read of Home yet");
    let weekly = json!({"status": "ok", "windows": [{"kind": "session", "percent": 3}, {"kind": "weekly_all", "group": "weekly", "percent": 91}]});
    s.account_group_mut(Provider::Claude).usage.insert("a2".into(), weekly);
    assert!(shown(&s).contains(&told("Home", &["Mia"], 91)), "the limit that is nearest");
}

#[test]
fn an_account_nobody_is_signed_in_to_has_no_row() {
    let mut s = scene();
    s.account_group_mut(Provider::Codex).snapshot = None;
    s.account_group_mut(Provider::Claude).usage.insert("a1".into(), json!({"status": "signed_out"}));
    assert!(shown(&s).is_empty(), "and with no row there is no card");
}

#[test]
fn many_users_are_a_number() {
    assert_eq!(who(&["Mia"]), "Mia");
    assert_eq!(who(&["Mia", "Leo"]), "Mia and Leo");
    assert_eq!(who(&["Mia", "Leo", "Raka"]), "3 teammates");
}

#[test]
fn the_number_says_which_limit_it_is_of() {
    for size in [(1440.0, 900.0), (390.0, 844.0), (320.0, 640.0)] {
        let rt = runtime_with(scene(), size);
        let all = rt.elements();
        let word = |words: &str| all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).expect(words).rect;
        let (limit, number) = (word("5-hour limit"), word("96%"));
        assert!(limit[0] + limit[2] <= number[0] && number[0] + number[2] <= size.0, "{limit:?} {number:?} at {size:?}");
        assert!((limit[1] - number[1]).abs() < 0.5, "on one line");
    }
    // The longest there is has room too: the words are 86 px wide on a phone and 69 on a desktop.
    for (size, wide) in [((1440.0, 900.0), 68.0), ((390.0, 844.0), 85.0), ((320.0, 640.0), 85.0)] {
        let mut s = scene();
        let full = json!({"status": "ok", "windows": [{"kind": "session", "percent": 3}, {"kind": "weekly_all", "group": "weekly", "percent": 100}]});
        s.account_group_mut(Provider::Claude).usage.insert("a1".into(), full);
        let rt = runtime_with(s, size);
        let weekly = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Weekly limit")).expect("the limit").rect;
        assert!(weekly[2] >= wide, "{size:?}: {weekly:?} is cut");
    }
    let of = |label: &str| limit(&Reading { short: String::new(), label: label.into(), percent: 1, tone: model::settings::accounts::UsageTone::Normal });
    assert_eq!((of("5-hour"), of("Weekly"), of("Weekly · Opus")), ("5-hour limit".into(), "Weekly limit".into(), "Weekly limit".into()));
    assert_eq!(of("Gemini 3 Pro"), "Gemini 3 Pro");
}

/// By the tab strip, which the rail's row and the way back do not go through.
#[test]
fn the_page_reads_the_accounts_as_it_comes_on_screen_and_while_it_stands_there() {
    let asked = |s: &State| s.account_group(Provider::Claude).list_asked;
    let answered = |s: &mut State| Provider::ALL.into_iter().for_each(|p| s.account_group_mut(p).refreshing = false);
    let mut s = scene();
    s.open_code_page(model::workspace::CrewTab::Activity);
    assert_eq!(s.plan_usage_tick(10.0, true), None, "another page is in front");
    let before = asked(&s);

    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, "tab-crew-home");
    let mut s = rt.state;
    assert!(s.code_home_on());
    assert_eq!(s.plan_usage_tick(20.0, true), Some(20.0 + USAGE_POLL));
    assert_eq!(asked(&s), before + 1);
    assert_eq!(s.account_group(Provider::Antigravity).list_asked, 0, "nobody thinks with that one");

    answered(&mut s);
    s.plan_usage_tick(30.0, true);
    assert_eq!(asked(&s), before + 1, "it was read just now");
    assert_eq!(s.plan_usage_tick(400.0, false), None, "nobody looks at the window");
    assert_eq!(asked(&s), before + 1);
    s.plan_usage_tick(401.0, true);
    assert_eq!(asked(&s), before + 2, "five minutes are over");
}
