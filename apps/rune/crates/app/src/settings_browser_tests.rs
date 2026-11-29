use client::http::HttpError;
use serde_json::json;

use crate::settings_browser::{BrowserFetch, Resource};
use crate::tests::{loaded, present, runtime_with, tap};

fn policy(revision: u64) -> serde_json::Value {
    json!({
        "revision": revision,
        "readOnly": false,
        "askBeforeOpeningSites": true,
        "askBeforePasswordSubmit": true,
        "preapprovals": [],
        "globalProfileEnabled": true,
        "effectiveGlobalProfile": true,
        "clearImpact": { "sessions": 0, "projects": 0 },
        "profileMode": "global",
        "effectiveProfileMode": "global",
        "allowList": []
    })
}

fn refused(message: &str) -> HttpError {
    HttpError::Refused { status: 400, code: "invalid_params".into(), message: message.into() }
}

#[test]
fn an_edit_posts_over_the_loaded_revision_and_adopts_the_reply() {
    let mut s = loaded();
    s.browser_edit_app(json!({"op":"set_global_profile","enabled":false}));
    let queued = s.browser_ui.app.queued[0].clone();
    s.browser_fetched(BrowserFetch::AppRead { generation: 0, job: Some(Box::new(queued)) }, Ok(policy(3)));
    let active = s.browser_ui.app.active.clone().expect("the edit posts after the reload");
    assert_eq!(active.revision, Some(3));
    s.browser_fetched(BrowserFetch::AppApply(Box::new(active)), Ok(policy(4)));
    assert_eq!(s.browser_ui.app.resource, Resource::Ready(policy(4)));
    assert!(s.browser_ui.app.active.is_none());
}

#[test]
fn a_conflict_reloads_and_retries_then_a_kept_conflict_is_explained() {
    let mut s = loaded();
    s.browser_edit_app(json!({"op":"clear_global_profile"}));
    let queued = s.browser_ui.app.queued[0].clone();
    s.browser_fetched(BrowserFetch::AppRead { generation: 0, job: Some(Box::new(queued)) }, Ok(policy(2)));
    let active = s.browser_ui.app.active.clone().expect("active");
    s.browser_fetched(BrowserFetch::AppApply(Box::new(active)), Err(refused("revision_conflict: stale")));
    assert!(s.browser_ui.app.active.is_none(), "the retry's read is not blocked by the old post");
    let retried = s.browser_ui.app.queued.clone();
    assert_eq!(retried.len(), 1, "the same job waits for its reload; no duplicate is queued");
    assert_eq!(retried[0].conflicts, 1);
}

#[test]
fn the_app_page_draws_reacts_groups_and_the_clear_confirm_counts() {
    let mut s = loaded();
    s.browser_ui.app.resource = Resource::Ready(policy(2));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-browser");
    assert!(present(&rt, "browser-site-prompt-switch"));
    assert!(present(&rt, "browser-shared-profile-switch"));
    tap(&mut rt, "clear-agent-profile");
    assert!(rt.state.overlays.is_open(crate::settings_browser::CLEAR_CONFIRM));
    let words = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>();
    assert!(words.iter().any(|w| w.contains("No tabs on the shared agent profile are open right now.")));
}

#[test]
fn the_project_page_draws_the_project_controls() {
    let mut s = loaded();
    s.browser_ui.project_id = Some("p-a".into());
    s.browser_ui.project.resource = Resource::Ready(policy(2));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.state.open_project_settings(Some("p-a"), Some("browser"));
    rt.frame(0.016);
    assert!(present(&rt, "browser-project-ephemeral-switch"));
    assert!(present(&rt, "project-browser-allow-card"));
}
