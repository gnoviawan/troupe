use serde_json::json;

use super::*;
use crate::crew;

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

/// Opening the page reads what the menu of accounts reads as it opens, and once.
#[test]
fn opening_the_page_reads_the_accounts_again() {
    let mut s = scene();
    let asked = |s: &State| s.account_group(Provider::Claude).list_asked;
    let before = asked(&s);
    s.open_crew_home();
    assert_eq!(asked(&s), before, "it was open");
    s.open_code_page(model::workspace::CrewTab::Activity);
    s.open_crew_home();
    assert_eq!(asked(&s), before + 1);
    assert!(s.account_group(Provider::Claude).refreshing);
}
