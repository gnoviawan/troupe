use client::http::HttpError;
use serde_json::{Value, json};

use crate::settings_browser::{APP_PRE, CLEAR_CONFIRM, PROJECT_ALLOW};
use crate::settings_policy::{Kind, PolicyFetch, Which};
use crate::tests::{loaded, present, runtime_with, tap};

/// Draw again after the test changed the state directly, as a host reply would, and let the
/// layout animations finish so taps land where the controls end up.
fn redraw(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

pub(crate) fn app_policy(revision: u64) -> Value {
    json!({
        "revision": revision,
        "readOnly": false,
        "askBeforeOpeningSites": true,
        "askBeforePasswordSubmit": false,
        "globalProfileEnabled": true,
        "effectiveGlobalProfile": true,
        "preapprovals": [{ "action": "upload", "origin": "https://files.example" }],
        "clearImpact": { "sessions": 2, "projects": 1 }
    })
}

fn project_policy(revision: u64) -> Value {
    json!({
        "revision": revision,
        "readOnly": false,
        "profileMode": "global",
        "effectiveProfileMode": "ephemeral",
        "allowList": ["https://a.example", "https://b.example"],
        "preapprovals": []
    })
}

fn refused(error: &str) -> HttpError {
    HttpError::Refused { status: 400, code: "invalid_params".into(), message: error.into() }
}

/// The epoch of the one project scope each test opens.
fn epoch(which: Which) -> u64 {
    u64::from(which == Which::Project)
}

fn read(which: Which, project: Option<&str>, generation: u64, for_edit: bool) -> PolicyFetch {
    PolicyFetch { kind: Kind::Browser, which, project: project.map(str::to_owned), read: Some((generation, for_edit)), epoch: epoch(which) }
}

fn apply(which: Which, project: Option<&str>) -> PolicyFetch {
    PolicyFetch { kind: Kind::Browser, which, project: project.map(str::to_owned), read: None, epoch: epoch(which) }
}

fn words(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

/// The Settings window on Browser, with the app rules loaded.
fn app_page() -> rune::Runtime<crate::State> {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-browser");
    assert_eq!(rt.state.policies.sent.last().map(|(p, _)| p.as_str()), Some("/host/browser-policy/app"));
    rt.state.policy_fetched(read(Which::App, None, 1, false), Ok(app_policy(2)));
    redraw(&mut rt);
    rt
}

#[test]
fn the_app_page_reads_then_draws_reacts_groups() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-browser");
    assert!(words(&rt).iter().any(|w| w == "Loading browser rules…"));
    rt.state.policy_fetched(read(Which::App, None, 1, false), Ok(app_policy(2)));
    redraw(&mut rt);
    assert!(present(&rt, "browser-site-prompt-switch"));
    assert!(present(&rt, "browser-password-prompt-switch"));
    assert!(present(&rt, "browser-agent-effect-switch"));
    assert!(present(&rt, "browser-shared-profile-switch"));
    assert!(present(&rt, "clear-agent-profile"));
    let w = words(&rt);
    assert!(w.iter().any(|w| w == "Pre-approved actions in every project"));
    assert!(w.iter().any(|w| w == "https://files.example"));
}

#[test]
fn a_switch_applies_its_op_over_the_loaded_revision() {
    let mut rt = app_page();
    rt.state.policies.sent.clear();
    tap(&mut rt, "browser-password-prompt-switch");
    let (path, body) = rt.state.policies.sent.last().cloned().expect("an apply");
    assert_eq!(path, "/host/browser-policy/app");
    assert_eq!(body, Some(json!({ "expectedRevision": 2, "op": { "op": "set_ask_before_password_submit", "enabled": true } })));
}

#[test]
fn the_agent_effect_switch_turns_the_effect_off_and_older_hosts_read_as_on() {
    let mut rt = app_page();
    rt.state.policies.sent.clear();
    tap(&mut rt, "browser-agent-effect-switch");
    let (path, body) = rt.state.policies.sent.last().cloned().expect("an apply");
    assert_eq!(path, "/host/browser-policy/app");
    assert_eq!(body, Some(json!({ "expectedRevision": 2, "op": { "op": "set_show_agent_overlay", "enabled": false } })));
    let older: model::browser::AppBrowserPolicy = serde_json::from_value(app_policy(2)).expect("parses");
    assert!(older.show_agent_overlay, "a host without the field shows the effect");
}

#[test]
fn a_refused_switch_shows_reacts_sentence_above_the_groups() {
    let mut rt = app_page();
    tap(&mut rt, "browser-site-prompt-switch");
    rt.state.policy_fetched(apply(Which::App, None), Err(refused("storage_failed: disk")));
    redraw(&mut rt);
    assert!(words(&rt).iter().any(|w| w == "The change could not be saved. Try again."));
}

#[test]
fn clear_asks_first_with_the_counts_and_clears_only_on_confirm() {
    let mut rt = app_page();
    rt.state.policies.sent.clear();
    tap(&mut rt, "clear-agent-profile");
    assert!(rt.state.overlays.is_open(CLEAR_CONFIRM));
    assert!(rt.state.policies.sent.is_empty(), "the press only asks");
    assert!(words(&rt).iter().any(|w| w == "The agent signs out of every site and 2 chats in 1 project lose their agent browser tabs."));
    rt.state.browser_confirm_clear();
    let (_, body) = rt.state.policies.sent.last().cloned().expect("the clear");
    assert_eq!(body.and_then(|b| b.get("op").cloned()), Some(json!({ "op": "clear_global_profile" })));
    rt.state.policy_fetched(apply(Which::App, None), Err(refused("profile_clear_failed: busy")));
    redraw(&mut rt);
    assert!(!rt.state.overlays.is_open(CLEAR_CONFIRM), "the confirm closes either way");
    assert!(words(&rt).iter().any(|w| w == "The agent browser profile could not be cleared. Try again."));
}

#[test]
fn a_preapproval_adds_the_picked_action_and_clears_the_draft_only_on_success() {
    let mut rt = app_page();
    *rt.state.policies.draft_mut("browser-app-pre-origin") = rune::TextEdit::new("  https://x.example ");
    rt.state.policies.set_pick("browser-app-pre-action", 2);
    redraw(&mut rt);
    rt.state.policies.sent.clear();
    tap(&mut rt, "add");
    let (_, body) = rt.state.policies.sent.last().cloned().expect("the add");
    assert_eq!(
        body.and_then(|b| b.get("op").cloned()),
        Some(json!({ "op": "add_preapproval", "action": "download", "origin": "https://x.example" }))
    );
    assert!(rt.state.policies.scope(Kind::Browser, Which::App).busy(APP_PRE));
    rt.state.policy_fetched(apply(Which::App, None), Err(refused("invalid_origin: no")));
    assert_eq!(rt.state.policies.draft("browser-app-pre-origin"), "  https://x.example ", "a refused add keeps the draft");
    redraw(&mut rt);
    assert!(words(&rt).iter().any(|w| w == "Enter an http or https address such as https://example.com."));
    tap(&mut rt, "add");
    rt.state.policy_fetched(apply(Which::App, None), Ok(app_policy(3)));
    assert_eq!(rt.state.policies.draft("browser-app-pre-origin"), "");
}

#[test]
fn a_change_hint_rereads_only_its_scope() {
    let mut rt = app_page();
    rt.state.policies.sent.clear();
    rt.state.policy_changed(Kind::Browser, Some(&json!({ "scope": "project", "projectId": "other", "revision": 9 })));
    assert!(rt.state.policies.sent.is_empty());
    rt.state.policy_changed(Kind::Browser, Some(&json!({ "scope": "app", "revision": 9 })));
    assert_eq!(rt.state.policies.sent.len(), 1);
    rt.state.policy_changed(Kind::Browser, Some(&json!({ "scope": "app" })));
    assert_eq!(rt.state.policies.sent.len(), 1, "a hint without a revision is dropped");
}

fn project_page() -> rune::Runtime<crate::State> {
    // Tall enough that every editor is on screen without scrolling.
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    rt.state.open_project_settings(None, Some("browser"));
    redraw(&mut rt);
    let id = rt.state.policies.project_id.clone().expect("the window's project");
    let (path, _) = rt.state.policies.sent.last().cloned().expect("the read");
    assert!(path.starts_with("/host/browser-policy/project?projectId="));
    rt.state.policy_fetched(read(Which::Project, Some(&id), 1, false), Ok(project_policy(5)));
    redraw(&mut rt);
    rt
}

#[test]
fn the_project_page_draws_its_rules_and_the_effective_mode_notice() {
    let rt = project_page();
    assert!(present(&rt, "browser-project-ephemeral-switch"));
    assert!(present(&rt, &format!("{PROJECT_ALLOW}-card")));
    let w = words(&rt);
    assert!(w.iter().any(|w| w == "https://b.example"));
    assert!(w.iter().any(|w| w == "Agents browse logged out in this project for now: the shared agent profile is off or this system cannot keep one."));
    assert!(w.iter().any(|w| w == "None yet."), "no pre-approvals yet");
}

#[test]
fn remove_acts_on_exactly_the_picked_origin_with_the_project_id() {
    let mut rt = project_page();
    let id = rt.state.policies.project_id.clone().expect("project");
    rt.state.policies.sent.clear();
    let target = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Remove https://b.example")).expect("the row's Remove");
    let (x, y) = (target.rect[0] + target.rect[2] / 2.0, target.rect[1] + target.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    redraw(&mut rt);
    let (path, body) = rt.state.policies.sent.last().cloned().expect("the remove");
    assert_eq!(path, "/host/browser-policy/project");
    assert_eq!(body, Some(json!({ "expectedRevision": 5, "op": { "op": "remove_origin", "origin": "https://b.example" }, "projectId": id })));
}

#[test]
fn a_reply_for_another_project_is_dropped() {
    let mut rt = project_page();
    rt.state.policy_fetched(read(Which::Project, Some("not-this-one"), 2, false), Ok(project_policy(99)));
    assert_eq!(rt.state.policies.scope(Kind::Browser, Which::Project).policy(), Some(&project_policy(5)));
}

#[test]
fn a_read_only_policy_says_so_and_locks_its_controls() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-browser");
    let mut locked = app_policy(2);
    locked["readOnly"] = json!(true);
    rt.state.policy_fetched(read(Which::App, None, 1, false), Ok(locked));
    redraw(&mut rt);
    rt.state.policies.sent.clear();
    tap(&mut rt, "browser-site-prompt-switch");
    tap(&mut rt, "clear-agent-profile");
    assert!(rt.state.policies.sent.is_empty());
    assert!(!rt.state.overlays.is_open(CLEAR_CONFIRM));
    assert!(words(&rt).iter().any(|w| w.starts_with("These rules were saved by a newer version of Troupe, or their file is damaged.")));
}

#[test]
fn the_phone_page_has_touch_sized_add_buttons() {
    let mut rt = runtime_with(loaded(), (390.0, 844.0));
    rt.state.open_project_settings(None, Some("browser"));
    redraw(&mut rt);
    let id = rt.state.policies.project_id.clone().expect("project");
    rt.state.policy_fetched(read(Which::Project, Some(&id), 1, false), Ok(project_policy(5)));
    redraw(&mut rt);
    let adds: Vec<f32> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("add") && !e.exiting).map(|e| e.rect[3]).collect();
    assert!(!adds.is_empty(), "the editors draw their Add");
    assert!(adds.iter().all(|h| *h >= 44.0), "touch-sized Add: {adds:?}");
}


#[test]
fn a_draft_typed_while_the_add_was_out_stays() {
    let mut rt = app_page();
    *rt.state.policies.draft_mut("browser-app-pre-origin") = rune::TextEdit::new("https://x.example");
    redraw(&mut rt);
    tap(&mut rt, "add");
    *rt.state.policies.draft_mut("browser-app-pre-origin") = rune::TextEdit::new("https://y.example");
    rt.state.policy_fetched(apply(Which::App, None), Ok(app_policy(3)));
    assert_eq!(rt.state.policies.draft("browser-app-pre-origin"), "https://y.example");
}

#[test]
fn a_reply_from_an_earlier_visit_to_the_project_is_dropped() {
    let mut rt = project_page();
    let a = rt.state.policies.project_id.clone().expect("project");
    let first = PolicyFetch { kind: Kind::Browser, which: Which::Project, project: Some(a.clone()), read: Some((1, false)), epoch: rt.state.policies.epoch };
    let other = if a == "p-b" { "p-c" } else { "p-b" };
    rt.state.open_project_settings(Some(other), Some("browser"));
    rt.state.open_project_settings(Some(&a), Some("browser"));
    assert_eq!(rt.state.policies.project_id.as_deref(), Some(a.as_str()));
    rt.state.policy_fetched(first, Ok(project_policy(99)));
    assert_eq!(rt.state.policies.scope(Kind::Browser, Which::Project).policy(), None, "the new scope still waits for its own read");
}

#[test]
fn the_project_page_follows_a_switch_of_the_active_project() {
    let mut rt = project_page();
    let a = rt.state.policies.project_id.clone().expect("project");
    let b = if a == "p-b" { "p-c" } else { "p-b" };
    *rt.state.policies.draft_mut("browser-project-allow-origin") = rune::TextEdit::new("https://typed.example");
    *rt.state.policies.draft_mut("browser-app-pre-origin") = rune::TextEdit::new("https://kept.example");
    rt.state.policies.set_pick("browser-project-pre-action", 1);
    rt.state.policies.sent.clear();
    rt.state.select_project(b);
    redraw(&mut rt);
    assert_eq!(rt.state.policies.project_id.as_deref(), Some(b), "the scope follows the active project");
    let (path, _) = rt.state.policies.sent.last().cloned().expect("the new project's read");
    assert!(path.starts_with("/host/browser-policy/project?projectId="));
    assert!(path.ends_with(b), "reads the new project's rules: {path}");
    assert!(words(&rt).iter().any(|w| w == "Loading browser rules…"), "not the old project's rules");
    assert!(!words(&rt).iter().any(|w| w == "https://b.example"));
    assert_eq!(rt.state.policies.draft("browser-project-allow-origin"), "", "the old project's draft goes");
    assert_eq!(rt.state.policies.pick("browser-project-pre-action"), 0, "and its pick");
    assert_eq!(rt.state.policies.draft("browser-app-pre-origin"), "https://kept.example", "app drafts stay");
    let fetch = PolicyFetch { kind: Kind::Browser, which: Which::Project, project: Some(b.to_owned()), read: Some((1, false)), epoch: rt.state.policies.epoch };
    rt.state.policy_fetched(fetch, Ok(project_policy(7)));
    redraw(&mut rt);
    rt.state.policies.sent.clear();
    let target = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Remove https://b.example")).expect("the row's Remove");
    let (x, y) = (target.rect[0] + target.rect[2] / 2.0, target.rect[1] + target.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    redraw(&mut rt);
    let (_, body) = rt.state.policies.sent.last().cloned().expect("the remove");
    assert_eq!(body.and_then(|b| b.get("projectId").cloned()), Some(json!(b)), "an edit goes to the new project");
}

#[test]
fn a_scope_for_another_project_draws_as_loading() {
    let mut rt = project_page();
    rt.state.policies.project_id = Some("someone-else".into());
    redraw(&mut rt);
    assert!(words(&rt).iter().any(|w| w == "Loading browser rules…"));
    assert!(!present(&rt, &format!("{PROJECT_ALLOW}-card")));
}

/// Audit S9: a host without a rules store says where the rules live and offers Try again,
/// which reads them again, instead of a bare red line.
#[test]
fn unavailable_rules_explain_and_try_again_reads_again() {
    let mut rt = runtime_with(loaded(), (1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-browser");
    rt.state.policy_fetched(read(Which::App, None, 1, false), Err(refused("policy_store_unavailable: no store")));
    redraw(&mut rt);
    let all = words(&rt).join(" ");
    assert!(all.contains("Browser rules aren't available on this host."), "{all}");
    assert!(all.contains("restart Troupe on that computer"), "the next step: {all}");
    let before = rt.state.policies.sent.len();
    tap(&mut rt, "browser-retry");
    assert_eq!(rt.state.policies.sent.len(), before + 1, "Try again reads the rules again");
    assert_eq!(rt.state.policies.sent.last().map(|(p, _)| p.as_str()), Some("/host/browser-policy/app"));
}
