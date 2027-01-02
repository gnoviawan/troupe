use serde_json::json;

use super::*;
use crate::settings::{account_chip, accounts, limits, project_accounts};

fn out() -> Value {
    json!({ "accountId": "a", "status": "signed_out", "subscriptionType": null, "windows": [], "message": null })
}

#[test]
fn a_confirmed_claude_login_wins_over_a_signed_out_read() {
    let usage = out();
    let of = |signed_in: Value| Readiness::of_provider(Provider::Claude, &json!({ "signedIn": signed_in }), Some(&usage));
    assert_eq!(of(json!(true)), Readiness::Ready);
    assert_eq!(of(json!(false)), Readiness::SignedOut);
    assert_eq!(of(Value::Null), Readiness::SignedOut, "without a confirmed login the read decides");
    assert_eq!(Readiness::of_provider(Provider::Claude, &json!({ "signedIn": null }), None), Readiness::Unconfirmed);
}

#[test]
fn codex_and_antigravity_keep_the_old_rule() {
    let account = json!({ "signedIn": true });
    for provider in [Provider::Codex, Provider::Antigravity] {
        assert_eq!(Readiness::of_provider(provider, &account, Some(&out())), Readiness::SignedOut);
        assert_eq!(account_chip::row_detail(provider, &account, Some(&out()), 0.0), "Signed out");
        assert!(account_chip::chip_readings(provider, &account, Some(&out()), None, 0.0).1);
    }
    assert_eq!(accounts::other_status(&account, Some(&out()), &[]).0, accounts::AccountTone::SignedOut);
    let snapshot = json!({ "accounts": [{ "id": "a", "name": "A", "signedIn": true }] });
    assert!(limits::alternatives(Provider::Codex, &snapshot, &|_| Some(out()), "b", 0.0).is_empty());
}

#[test]
fn every_claude_surface_agrees() {
    let account = json!({ "id": "a", "name": "A", "signedIn": true });
    let snapshot = json!({ "defaultAccountId": "a", "accounts": [account] });
    let usage = |_: &str| Some(out());
    assert_eq!(accounts::claude_status(&account, Some(&out()), false, 0), (accounts::AccountTone::Ok, "Signed in".into()));
    assert_eq!(project_accounts::readiness(Provider::Claude, &snapshot, &usage, None), Readiness::Ready);
    assert_eq!(project_accounts::signed_out(&snapshot, &usage, None), None);
    assert_eq!(project_accounts::claude_option(&account, Some(&out())).1, "Signed in");
    assert_eq!(project_accounts::compact_usage(Some(&out()), false), Some(("Usage not available".into(), None)));
    assert!(!account_chip::chip_readings(Provider::Claude, &account, Some(&out()), None, 0.0).1);
    assert_eq!(account_chip::row_detail(Provider::Claude, &account, Some(&out()), 0.0), "Signed in · usage unavailable");
    assert_eq!(limits::alternatives(Provider::Claude, &snapshot, &usage, "b", 0.0).len(), 1);
}

#[test]
fn the_note_says_why_there_is_no_usage() {
    assert_eq!(claude_usage_note(&out()).as_deref(), Some(USAGE_UNAVAILABLE));
    assert_eq!(claude_usage_note(&json!({ "status": "unavailable", "message": null })).as_deref(), Some("This login has no plan limits to show."));
    assert_eq!(claude_usage_note(&json!({ "status": "unavailable", "message": "Usage needs npm" })).as_deref(), Some("Usage needs npm."));
    assert_eq!(claude_usage_note(&json!({ "status": "ok" })), None);
}
