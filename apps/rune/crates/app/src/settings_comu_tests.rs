use client::http::HttpError;
use serde_json::{Value, json};

use crate::settings_comu::{APP_ALLOW, PermissionsFetch};
use crate::settings_policy::{Kind, PolicyFetch, Which};
use crate::tests::{loaded, present, runtime_with, tap};

/// Draw again after the test changed the state directly, as a host reply would, and let the
/// layout animations finish so taps land where the controls end up.
fn redraw(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn app_policy(revision: u64, enabled: bool) -> Value {
    json!({
        "revision": revision,
        "readOnly": false,
        "enabled": enabled,
        "cursorEnabled": true,
        "screenIndicatorEnabled": false,
        "askBeforeDrivingApps": true,
        "askBeforeForegroundDesktop": true,
        "askBeforeClipboardRead": false,
        "allowedApps": ["com.apple.Calculator", "Notes"]
    })
}

fn read(which: Which, project: Option<&str>, generation: u64) -> PolicyFetch {
    PolicyFetch {
        kind: Kind::Comu,
        which,
        project: project.map(str::to_owned),
        read: Some((generation, false)),
        epoch: u64::from(which == Which::Project),
    }
}

fn apply(which: Which) -> PolicyFetch {
    PolicyFetch {
        kind: Kind::Comu,
        which,
        project: None,
        read: None,
        epoch: 0,
    }
}

fn words(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn paths(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.state
        .policies
        .sent
        .iter()
        .map(|(p, _)| p.clone())
        .collect()
}

fn app_page(enabled: bool) -> rune::Runtime<crate::State> {
    // Tall enough that the allowed apps editor is on screen without scrolling.
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-comu");
    assert!(
        words(&rt)
            .iter()
            .any(|w| w == "Loading Computer Use rules…")
    );
    assert_eq!(
        paths(&rt).last().map(String::as_str),
        Some("/host/comu/policy/app")
    );
    rt.state
        .policy_fetched(read(Which::App, None, 1), Ok(app_policy(3, enabled)));
    redraw(&mut rt);
    rt
}

#[test]
fn the_app_page_checks_permissions_once_the_rules_are_ready() {
    let mut rt = app_page(true);
    assert_eq!(
        paths(&rt).last().map(String::as_str),
        Some("/host/comu/permissions")
    );
    assert!(present(&rt, "settings-comu-enabled-switch"));
    assert!(present(&rt, "settings-comu-ask-clipboard-switch"));
    assert!(
        words(&rt)
            .iter()
            .any(|w| w == "Checking system permissions…")
    );
    rt.state.comu_permissions_fetched(
        PermissionsFetch::Check,
        Ok(json!({ "platform": "macos", "ready": false, "accessibilityGranted": false, "screenRecordingGranted": true, "summary": "Accessibility is off." })),
    );
    redraw(&mut rt);
    assert!(words(&rt).iter().any(|w| w == "System access needed"));
    assert!(present(&rt, "grant-accessibility"));
    assert!(!present(&rt, "grant-screen-recording"));
    rt.state.policies.sent.clear();
    tap(&mut rt, "grant-accessibility");
    assert_eq!(
        rt.state.policies.sent.last().cloned(),
        Some((
            "/host/comu/permissions/request".into(),
            Some(json!({ "kind": "accessibility" }))
        ))
    );
}

#[test]
fn a_reread_does_not_check_permissions_again() {
    let mut rt = app_page(true);
    rt.state.comu_permissions_fetched(
        PermissionsFetch::Check,
        Ok(json!({ "platform": "linux", "ready": true, "summary": "ok" })),
    );
    rt.state.policies.sent.clear();
    rt.state
        .policy_changed(Kind::Comu, Some(&json!({ "scope": "app", "revision": 4 })));
    rt.state
        .policy_fetched(read(Which::App, None, 2), Ok(app_policy(4, true)));
    assert_eq!(paths(&rt), ["/host/comu/policy/app"]);
}

#[test]
fn the_cursor_switches_lock_while_computer_use_is_off() {
    let mut rt = app_page(false);
    rt.state.policies.sent.clear();
    tap(&mut rt, "settings-comu-cursor-switch");
    tap(&mut rt, "settings-comu-screen-indicator-switch");
    assert!(rt.state.policies.sent.is_empty());
    tap(&mut rt, "settings-comu-enabled-switch");
    assert_eq!(
        rt.state.policies.sent.last().and_then(|(_, b)| b.clone()),
        Some(json!({ "expectedRevision": 3, "op": { "op": "set_enabled", "enabled": true } }))
    );
}

#[test]
fn an_add_sends_the_trimmed_app_and_a_refusal_keeps_the_hosts_reason() {
    let mut rt = app_page(true);
    *rt.state.policies.draft_mut("comu-app-allowed-app") = rune::TextEdit::new(" Troupe ");
    redraw(&mut rt);
    rt.state.policies.sent.clear();
    tap(&mut rt, "add");
    assert_eq!(
        rt.state.policies.sent.last().and_then(|(_, b)| b.clone()),
        Some(json!({ "expectedRevision": 3, "op": { "op": "add_app", "app": "Troupe" } }))
    );
    assert!(
        rt.state
            .policies
            .scope(Kind::Comu, Which::App)
            .busy(APP_ALLOW)
    );
    rt.state.policy_fetched(
        apply(Which::App),
        Err(HttpError::Refused {
            status: 400,
            code: "invalid_params".into(),
            message: "invalid_app_id: Troupe itself can't be added".into(),
        }),
    );
    redraw(&mut rt);
    assert!(
        words(&rt)
            .iter()
            .any(|w| w == "Troupe itself can't be added")
    );
    assert_eq!(rt.state.policies.draft("comu-app-allowed-app"), " Troupe ");
}

#[test]
fn remove_acts_on_exactly_the_picked_app() {
    let mut rt = app_page(true);
    rt.state.policies.sent.clear();
    let target = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Remove Notes"))
        .expect("Notes' Remove");
    let (x, y) = (
        target.rect[0] + target.rect[2] / 2.0,
        target.rect[1] + target.rect[3] / 2.0,
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    redraw(&mut rt);
    assert_eq!(
        rt.state.policies.sent.last().and_then(|(_, b)| b.clone()),
        Some(json!({ "expectedRevision": 3, "op": { "op": "remove_app", "app": "Notes" } }))
    );
}

#[test]
fn the_project_page_reads_its_projects_rules() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    rt.state.open_project_settings(None, Some("comu"));
    redraw(&mut rt);
    let id = rt.state.policies.project_id.clone().expect("project");
    assert!(
        paths(&rt)
            .last()
            .is_some_and(|p| p.starts_with("/host/comu/policy/project?projectId="))
    );
    rt.state.policy_fetched(
        read(Which::Project, Some(&id), 1),
        Ok(json!({ "revision": 1, "readOnly": false, "allowedApps": [] })),
    );
    redraw(&mut rt);
    let w = words(&rt);
    assert!(w.iter().any(|w| w == "Allowed apps in this project"));
    assert!(w.iter().any(|w| w == "None yet."));
}

#[test]
fn a_comu_hint_never_rereads_the_browser_rules() {
    let mut rt = app_page(true);
    rt.state.policies.sent.clear();
    rt.state.policy_changed(
        Kind::Browser,
        Some(&json!({ "scope": "app", "revision": 9 })),
    );
    assert!(
        rt.state.policies.sent.is_empty(),
        "the browser page never opened"
    );
}

#[test]
fn a_successful_add_clears_only_the_draft_it_sent() {
    let mut rt = app_page(true);
    *rt.state.policies.draft_mut("comu-app-allowed-app") = rune::TextEdit::new("Notes2");
    redraw(&mut rt);
    tap(&mut rt, "add");
    *rt.state.policies.draft_mut("comu-app-allowed-app") = rune::TextEdit::new("Mail");
    rt.state
        .policy_fetched(apply(Which::App), Ok(app_policy(4, true)));
    assert_eq!(rt.state.policies.draft("comu-app-allowed-app"), "Mail");
}

#[test]
fn the_project_page_follows_a_switch_of_the_active_project() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    rt.state.open_project_settings(None, Some("comu"));
    redraw(&mut rt);
    let a = rt.state.policies.project_id.clone().expect("project");
    rt.state.policy_fetched(
        read(Which::Project, Some(&a), 1),
        Ok(json!({ "revision": 1, "readOnly": false, "allowedApps": ["Notes"] })),
    );
    redraw(&mut rt);
    assert!(words(&rt).iter().any(|w| w == "Notes"));
    *rt.state.policies.draft_mut("comu-project-allowed-app") = rune::TextEdit::new("Calculator");
    let b = if a == "p-b" { "p-c" } else { "p-b" };
    rt.state.policies.sent.clear();
    rt.state.select_project(b);
    redraw(&mut rt);
    assert_eq!(
        rt.state.policies.project_id.as_deref(),
        Some(b),
        "the scope follows the active project"
    );
    assert!(
        paths(&rt).last().is_some_and(
            |p| p.starts_with("/host/comu/policy/project?projectId=") && p.ends_with(b)
        )
    );
    assert!(
        words(&rt)
            .iter()
            .any(|w| w == "Loading Computer Use rules…"),
        "not the old project's rules"
    );
    assert!(!words(&rt).iter().any(|w| w == "Notes"));
    assert_eq!(
        rt.state.policies.draft("comu-project-allowed-app"),
        "",
        "the old project's draft goes"
    );
    let fetch = PolicyFetch {
        kind: Kind::Comu,
        which: Which::Project,
        project: Some(b.to_owned()),
        read: Some((1, false)),
        epoch: rt.state.policies.epoch,
    };
    rt.state.policy_fetched(
        fetch,
        Ok(json!({ "revision": 4, "readOnly": false, "allowedApps": [] })),
    );
    redraw(&mut rt);
    *rt.state.policies.draft_mut("comu-project-allowed-app") = rune::TextEdit::new("Calculator");
    redraw(&mut rt);
    rt.state.policies.sent.clear();
    tap(&mut rt, "add");
    let body = rt
        .state
        .policies
        .sent
        .last()
        .and_then(|(_, b)| b.clone())
        .expect("the add");
    assert_eq!(
        body.get("projectId"),
        Some(&json!(b)),
        "an add goes to the new project"
    );
}
