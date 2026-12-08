use client::ws::{Command, Output};
use model::settings::accounts::Provider;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::tests::{present, runtime_at, tap};

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(1.0);
}

fn calls(rt: &Runtime<State>, want: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind,
                payload,
                ..
            } if *kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn last(rt: &Runtime<State>, want: WsRequestType) -> (u64, Value) {
    calls(rt, want)
        .pop()
        .unwrap_or_else(|| panic!("no {want:?} call"))
}

fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    edit(rt, move |s| {
        s.apply(Output::Reply {
            call,
            result: result.map(Some),
        })
    });
}

fn claude() -> Value {
    json!({ "accounts": [
        { "id": "default", "name": "Default", "builtin": true, "signedIn": true },
        { "id": "work", "name": "Work", "builtin": false, "signedIn": true },
        { "id": "old", "name": "Old", "builtin": false, "signedIn": false }
    ], "defaultAccountId": "default", "projectAccounts": { "p-a": "work" }, "chatAccounts": {}, "autoSwitch": false })
}

fn codex() -> Value {
    json!({ "accounts": [
        { "id": "home", "name": "Home", "builtin": true, "signedIn": true },
        { "id": "team", "name": "Team", "builtin": false, "signedIn": true },
        { "id": "gone", "name": "Gone", "builtin": false, "signedIn": false }
    ], "defaultAccountId": "home", "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false })
}

/// The project window on Accounts for p-a, with every list answered.
fn opened() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 1400.0));
    edit(&mut rt, |s| {
        s.open_project_settings(Some("p-a"), Some("provider"))
    });
    assert!(present(&rt, "claude-project-accounts"));
    for (kind, list) in [
        (WsRequestType::ListClaudeAccounts, claude()),
        (WsRequestType::ListCodexAccounts, codex()),
        (
            WsRequestType::ListAntigravityAccounts,
            json!({ "accounts": [], "projectAccounts": {} }),
        ),
    ] {
        let (call, _) = last(&rt, kind);
        reply(&mut rt, call, Ok(list));
    }
    let (usage, _) = last(&rt, WsRequestType::ListClaudeUsage);
    reply(&mut rt, usage, Ok(json!({ "usage": [] })));
    rt
}

fn picked(rt: &Runtime<State>, p: Provider) -> Option<String> {
    rt.state.project_account_value(p)
}

#[test]
fn the_page_shows_each_providers_options_with_the_saved_choice() {
    let rt = opened();
    assert!(present(&rt, "claude-option-follow-default"));
    assert!(present(&rt, "claude-option-work"));
    assert!(present(&rt, "codex-option-team"));
    assert!(present(&rt, "antigravity-option-follow-default"));
    assert_eq!(picked(&rt, Provider::Claude), Some("work".into()));
    assert_eq!(picked(&rt, Provider::Codex), None);
    assert!(!rt.state.project_dirty());
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Uses Home"));
    assert!(words.iter().any(|w| w == "Host Codex home"));
    assert!(
        words
            .iter()
            .any(|w| w == "Other providers get their own group here when they support accounts.")
    );
}

#[test]
fn a_choice_is_a_draft_that_save_writes_for_this_project() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    assert_eq!(picked(&rt, Provider::Codex), Some("team".into()));
    assert!(rt.state.project_dirty());
    assert!(present(&rt, "settings-footer"));
    assert!(
        calls(&rt, WsRequestType::SetProjectCodexAccount).is_empty(),
        "nothing is written before Save"
    );
    tap(&mut rt, "save");
    let (call, payload) = last(&rt, WsRequestType::SetProjectCodexAccount);
    assert_eq!(payload, json!({ "projectId": "p-a", "accountId": "team" }));
    assert!(
        calls(&rt, WsRequestType::SetProjectClaudeAccount).is_empty(),
        "an unchanged provider is not written"
    );
    reply(&mut rt, call, Ok(json!({ "applied": true })));
    let mut saved = codex();
    saved["projectAccounts"] = json!({ "p-a": "team" });
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(saved));
    assert!(!rt.state.project_dirty());
    assert_eq!(picked(&rt, Provider::Codex), Some("team".into()));
}

#[test]
fn follow_default_writes_null() {
    let mut rt = opened();
    tap(&mut rt, "claude-option-follow-default");
    tap(&mut rt, "save");
    assert_eq!(
        last(&rt, WsRequestType::SetProjectClaudeAccount).1,
        json!({ "projectId": "p-a", "accountId": null })
    );
}

#[test]
fn a_signed_out_account_cannot_be_chosen_and_offers_sign_in() {
    let mut rt = opened();
    tap(&mut rt, "claude-option-old");
    tap(&mut rt, "codex-option-gone");
    assert_eq!(picked(&rt, Provider::Claude), Some("work".into()));
    assert_eq!(picked(&rt, Provider::Codex), None);
    assert!(!rt.state.project_dirty());
    assert!(
        present(&rt, "sign-in"),
        "the signed-out Codex account offers Sign in"
    );
}

#[test]
fn discard_drops_the_choices() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "discard");
    assert_eq!(picked(&rt, Provider::Codex), None);
    assert!(!rt.state.project_dirty());
}

#[test]
fn manage_accounts_waits_for_unsaved_changes() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "manage-accounts");
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Save or discard your changes first.")
    );
    assert!(rt.state.overlays.is_open(crate::project_settings::PROJECT));
    tap(&mut rt, "discard");
    tap(&mut rt, "manage-accounts");
    assert!(!rt.state.overlays.is_open(crate::project_settings::PROJECT));
    assert_eq!(rt.state.settings_page().id, "provider");
}

#[test]
fn a_refused_save_keeps_the_draft_and_says_why() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    reply(
        &mut rt,
        call,
        Err(WsError {
            code: "INTERNAL".into(),
            message: "disk full".into(),
            details: None,
        }),
    );
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not save the Codex account: disk full")
    );
    assert!(rt.state.project_dirty(), "the choice stays to save again");
}

#[test]
fn a_signed_out_refusal_offers_open_accounts() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    reply(
        &mut rt,
        call,
        Err(WsError {
            code: "codex_account_signed_out".into(),
            message: "Team is signed out. Sign in to use it.".into(),
            details: None,
        }),
    );
    let toast = rt
        .state
        .toasts
        .visible()
        .iter()
        .find(|t| t.title == "Team is signed out. Sign in to use it.")
        .expect("the host's sentence")
        .clone();
    assert_eq!(toast.action.as_deref(), Some("Open Accounts"));
    edit(&mut rt, move |s| s.run_refusal_toast(toast.id));
    assert_eq!(rt.state.settings_page().id, "provider");
}

#[test]
fn a_saved_choice_holds_until_the_reloaded_list_arrives() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    let asked = calls(&rt, WsRequestType::ListCodexAccounts).len();
    reply(&mut rt, call, Ok(json!({ "applied": true })));
    assert_eq!(
        calls(&rt, WsRequestType::ListCodexAccounts).len(),
        asked + 1,
        "the list is read again"
    );
    assert_eq!(
        picked(&rt, Provider::Codex),
        Some("team".into()),
        "no flick back to the old choice before the list"
    );
    assert!(!rt.state.project_dirty(), "and nothing is left to save");
    let mut saved = codex();
    saved["projectAccounts"] = json!({ "p-a": "team" });
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(saved));
    assert_eq!(picked(&rt, Provider::Codex), Some("team".into()));
    assert!(!rt.state.project_dirty());
    // The pick cleared: a later change elsewhere shows.
    let mut moved = codex();
    moved["projectAccounts"] = json!({ "p-a": "home" });
    edit(&mut rt, |s| s.accounts_reload(Provider::Codex));
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(moved));
    assert_eq!(picked(&rt, Provider::Codex), Some("home".into()));
}

#[test]
fn a_pick_made_after_save_survives_the_save_reply() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    tap(&mut rt, "codex-option-home");
    reply(&mut rt, call, Ok(json!({ "applied": true })));
    assert_eq!(
        picked(&rt, Provider::Codex),
        Some("home".into()),
        "the reply for Team does not settle the Home pick"
    );
    assert!(rt.state.project_dirty(), "Home is still to save");
    let mut saved = codex();
    saved["projectAccounts"] = json!({ "p-a": "team" });
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(saved));
    assert_eq!(
        picked(&rt, Provider::Codex),
        Some("home".into()),
        "the reloaded list does not reset it either"
    );
    assert!(rt.state.project_dirty());
    tap(&mut rt, "save");
    assert_eq!(
        last(&rt, WsRequestType::SetProjectCodexAccount).1,
        json!({ "projectId": "p-a", "accountId": "home" })
    );
}

#[test]
fn every_signed_out_refusal_keeps_its_open_accounts() {
    let mut rt = opened();
    tap(&mut rt, "claude-option-follow-default");
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (claude_call, _) = last(&rt, WsRequestType::SetProjectClaudeAccount);
    let (codex_call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    reply(
        &mut rt,
        claude_call,
        Err(WsError {
            code: "claude_account_signed_out".into(),
            message: "Default is signed out.".into(),
            details: None,
        }),
    );
    reply(
        &mut rt,
        codex_call,
        Err(WsError {
            code: "codex_account_signed_out".into(),
            message: "Team is signed out.".into(),
            details: None,
        }),
    );
    let first = rt
        .state
        .toasts
        .visible()
        .iter()
        .find(|t| t.title == "Default is signed out.")
        .expect("the first refusal")
        .id;
    let second = rt
        .state
        .toasts
        .visible()
        .iter()
        .find(|t| t.title == "Team is signed out.")
        .expect("the second refusal")
        .id;
    edit(&mut rt, move |s| s.run_refusal_toast(first));
    assert_eq!(
        rt.state.settings_page().id,
        "provider",
        "the first toast's action still opens Accounts"
    );
    assert!(!rt.state.toasts.visible().iter().any(|t| t.id == first));
    assert_eq!(
        rt.state.project_ui.accounts.refusal_toasts,
        vec![second],
        "the second toast's action is still live"
    );
}

#[test]
fn a_failed_reload_after_save_keeps_the_saved_pick() {
    let mut rt = opened();
    tap(&mut rt, "codex-option-team");
    tap(&mut rt, "save");
    let (call, _) = last(&rt, WsRequestType::SetProjectCodexAccount);
    reply(&mut rt, call, Ok(json!({ "applied": true })));
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(
        &mut rt,
        list,
        Err(WsError {
            code: "INTERNAL".into(),
            message: "busy".into(),
            details: None,
        }),
    );
    assert_eq!(
        picked(&rt, Provider::Codex),
        Some("team".into()),
        "an error does not drop the saved pick"
    );
    edit(&mut rt, |s| s.accounts_reload(Provider::Codex));
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    edit(&mut rt, move |s| {
        s.apply(Output::Reply {
            call: list,
            result: Ok(None),
        })
    });
    assert_eq!(
        picked(&rt, Provider::Codex),
        Some("team".into()),
        "nor does an empty reply"
    );
    assert!(!rt.state.project_dirty());
    let mut saved = codex();
    saved["projectAccounts"] = json!({ "p-a": "team" });
    edit(&mut rt, |s| s.accounts_reload(Provider::Codex));
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(saved));
    assert_eq!(picked(&rt, Provider::Codex), Some("team".into()));
    // The list settled the pick: a later change elsewhere shows.
    let mut moved = codex();
    moved["projectAccounts"] = json!({ "p-a": "home" });
    edit(&mut rt, |s| s.accounts_reload(Provider::Codex));
    let (list, _) = last(&rt, WsRequestType::ListCodexAccounts);
    reply(&mut rt, list, Ok(moved));
    assert_eq!(picked(&rt, Provider::Codex), Some("home".into()));
}
