use serde_json::{Value, json};

use super::*;

fn snapshot() -> Value {
    json!({
        "defaultAccountId": "a1",
        "accounts": [
            { "id": "a1", "name": "Work", "signedIn": true },
            { "id": "a2", "name": "Personal", "signedIn": true },
            { "id": "a3", "name": "Old", "signedIn": false }
        ],
        "projectAccounts": { "p1": "a2" }
    })
}

fn usage_at(percent: f64) -> Value {
    json!({ "status": "ok", "windows": [{ "kind": "session", "percent": percent, "resetsAt": null }] })
}

fn none(_: &str) -> Option<Value> {
    None
}

#[test]
fn a_pick_equal_to_the_saved_choice_leaves_the_form_clean() {
    let mut pick = Pick::default();
    assert_eq!(pick.value(Some("a2")), Some("a2".into()));
    pick.set(Some("a1".into()), Some("a2"));
    assert!(pick.dirty(Some("a2")));
    assert_eq!(pick.value(Some("a2")), Some("a1".into()));
    pick.set(None, Some("a2"));
    assert!(pick.dirty(Some("a2")), "follow default differs from a saved account");
    assert_eq!(pick.value(Some("a2")), None);
    pick.set(Some("a2".into()), Some("a2"));
    assert!(!pick.dirty(Some("a2")));
    pick.set(Some("a1".into()), Some("a2"));
    pick.reset();
    assert!(!pick.dirty(Some("a2")));
}

#[test]
fn the_saved_choice_is_the_projects_entry() {
    let snap = snapshot();
    assert_eq!(saved(Some(&snap), "p1"), Some("a2".into()));
    assert_eq!(saved(Some(&snap), "p2"), None);
    assert_eq!(saved(None, "p1"), None);
}

#[test]
fn a_signed_out_account_cannot_be_chosen() {
    let snap = snapshot();
    assert_eq!(readiness(Provider::Codex, &snap, &none, Some("a3")), Readiness::SignedOut);
    assert_eq!(readiness(Provider::Codex, &snap, &none, Some("a2")), Readiness::Ready);
    assert_eq!(readiness(Provider::Codex, &snap, &none, Some("gone")), Readiness::Unconfirmed);
    assert_eq!(readiness(Provider::Claude, &snap, &none, Some("gone")), Readiness::Ready);
    let signed_out = |id: &str| (id == "a2").then(|| json!({ "status": "signed_out" }));
    assert_eq!(readiness(Provider::Claude, &snap, &signed_out, Some("a2")), Readiness::Ready, "a confirmed Claude login wins");
    let mut unknown = snap.clone();
    unknown["accounts"][1]["signedIn"] = Value::Null;
    assert_eq!(readiness(Provider::Claude, &unknown, &signed_out, Some("a2")), Readiness::SignedOut);
    assert_eq!(readiness(Provider::Codex, &snap, &signed_out, Some("a2")), Readiness::Ready, "Codex reads the account alone");
}

#[test]
fn follow_default_names_the_default_as_react_does() {
    let snap = snapshot();
    assert_eq!(follow_default_sub(Provider::Codex, &snap, &none), "Uses Work");
    assert_eq!(follow_default_sub(Provider::Claude, &snap, &none), "Uses Work now. Changes when you change the default.");
    let out = json!({ "defaultAccountId": "a3", "accounts": snap["accounts"] });
    assert_eq!(follow_default_sub(Provider::Claude, &out, &none), "Uses Old: signed out. Sign in from Manage accounts.");
    let empty = json!({ "accounts": [] });
    assert_eq!(follow_default_sub(Provider::Antigravity, &empty, &none), "Uses the default account");
    assert_eq!(follow_default_sub(Provider::Claude, &empty, &none), "Changes when you change the default.");
}

#[test]
fn option_lines_keep_reacts_words() {
    let snap = snapshot();
    let accounts = snap["accounts"].as_array().unwrap();
    assert_eq!(claude_option(&accounts[0], None), (AccountTone::Ok, "Signed in".into()));
    let max = json!({ "status": "ok", "subscriptionType": "max", "windows": [] });
    assert_eq!(claude_option(&accounts[0], Some(&max)).1, "Max · signed in");
    assert_eq!(claude_option(&accounts[2], None).1, "signed out · sign in from Manage accounts");
    assert_eq!(claude_option(&accounts[0], Some(&usage_at(100.0))), (AccountTone::Critical, "limit reached".into()));
    assert_eq!(other_option(Provider::Codex, &accounts[2]), "Signed out");
    assert_eq!(other_option(Provider::Codex, &json!({ "signedIn": true, "builtin": true })), "Host Codex home");
    assert_eq!(other_option(Provider::Antigravity, &json!({ "signedIn": true, "builtin": true })), "Host Antigravity login");
    assert_eq!(other_option(Provider::Antigravity, &json!({ "name": "x" })), "Could not check sign-in");
}

#[test]
fn a_spent_account_offers_the_one_with_the_most_room() {
    let snap = json!({
        "defaultAccountId": "a1",
        "accounts": [
            { "id": "a1", "name": "Work", "signedIn": true },
            { "id": "a2", "name": "Personal", "signedIn": true },
            { "id": "a4", "name": "Spare", "signedIn": true }
        ]
    });
    let usage = |id: &str| match id {
        "a1" => Some(usage_at(100.0)),
        "a2" => Some(usage_at(40.4)),
        "a4" => Some(usage_at(12.6)),
        _ => None,
    };
    let notice = limit_notice(&snap, &usage, None, 0.0, |_| None).expect("the default is spent");
    assert_eq!(notice.title, "Work reached its 5-hour limit");
    assert_eq!(notice.body, "Resets soon. Spare has the most room left (13% used).");
    assert_eq!(notice.alternative, Some(("a4".into(), "Spare".into())));
    assert_eq!(limit_notice(&snap, &usage, Some("a2"), 0.0, |_| None), None);
    let spent = |_: &str| Some(usage_at(100.0));
    let notice = limit_notice(&snap, &spent, None, 0.0, |_| None).expect("all spent");
    assert_eq!(notice.body, "Resets soon. No other account has room left right now.");
    assert_eq!(notice.alternative, None);
}

#[test]
fn the_sign_in_notice_names_the_chosen_account() {
    let snap = snapshot();
    assert_eq!(signed_out(&snap, &none, Some("a3")), Some(("a3".into(), "Old".into())));
    assert_eq!(signed_out(&snap, &none, None), None);
}

#[test]
fn compact_usage_matches_the_states_react_draws() {
    assert_eq!(compact_usage(None, false), None);
    assert_eq!(compact_usage(None, true), Some(("Sign in to see usage".into(), None)));
    assert_eq!(compact_usage(Some(&json!({ "status": "error" })), false), Some(("Usage not available".into(), None)));
    assert_eq!(compact_usage(Some(&json!({ "status": "ok", "windows": [] })), false), Some(("No usage yet".into(), None)));
    let (_, window) = compact_usage(Some(&usage_at(85.0)), false).unwrap();
    assert_eq!(window, Some(("5-hour".into(), 85.0, UsageTone::Warning)));
}

#[test]
fn a_signed_out_refusal_keeps_the_hosts_sentence() {
    assert_eq!(signed_out_refusal("claude_account_signed_out", "Work is signed out."), Some("Work is signed out.".into()));
    assert_eq!(signed_out_refusal("INTERNAL", "codex_account_signed_out: Sign in to Home first."), Some("Sign in to Home first.".into()));
    assert_eq!(signed_out_refusal("INTERNAL", "disk full"), None);
}
