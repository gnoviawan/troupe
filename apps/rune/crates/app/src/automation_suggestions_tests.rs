//! The Automations panel's "Suggested" section: its read, its states and its three answers.

use client::http::HttpError;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::automation_suggestions::SuggestFetch;
use crate::automations::AutoFetch;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::chat_strips::SnoozeRead;
use crate::tests::{present, tap};

fn suggestion(fingerprint: &str, ask: &str) -> Value {
    json!({
        "fingerprint": fingerprint,
        "representative": ask,
        "occurrences": 3,
        "days": 3,
        "last_at": 1,
        "cadence": { "schedule": {}, "label": "weekdays at 09:00" }
    })
}

fn with_suggestions(method: &str, path: &str) -> Value {
    if method == "GET" && path.starts_with("/api/automation-suggestions?") {
        return json!([suggestion("fp1", "summarize PRs"), suggestion("fp2", "check the build")]);
    }
    host(method, path)
}

/// The panel on project alpha with its suggestions read and the saved snoozes settled.
fn panel() -> Runtime<State> {
    let mut s = on_alpha();
    s.session.strips.snoozes_read = SnoozeRead::Settled;
    answer_all(&mut s, &with_suggestions);
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn redraw(rt: &mut Runtime<State>) {
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
}

fn calls(s: &mut State) -> Vec<(String, String)> {
    std::mem::take(&mut s.session.automations.unsent).into_iter().map(|(_, r)| (r.method.as_str().to_owned(), r.path)).collect()
}

#[test]
fn the_tab_reads_the_projects_suggestions_by_the_users_zone_and_draws_a_card_each() {
    let mut s = on_alpha();
    let seen = answer_all(&mut s, &with_suggestions);
    let read = seen.iter().find(|c| c.contains("/api/automation-suggestions")).expect("a suggestions read");
    assert!(read.starts_with("GET /api/automation-suggestions?project_id=p-a&timezone="), "{read}");
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    for key in ["automation-suggested", "automation-suggestion-card-fp1", "automation-suggestion-card-fp2", "automation-row-a1"] {
        assert!(present(&rt, key), "{key} draws");
    }
}

#[test]
fn nothing_shows_while_the_list_loads_fails_or_is_empty() {
    // Loading: the read is out and unanswered.
    let s = on_alpha();
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(!present(&rt, "automation-suggested"));
    // Failed: the read is refused.
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_changed(None);
    for (tag, _) in std::mem::take(&mut s.session.automations.unsent) {
        if let AutoFetch::Suggest(_) = tag {
            s.automation_replied(tag, Err(HttpError::Refused { status: 500, code: "IO".into(), message: "disk".into() }));
        }
    }
    assert!(s.session.automations.suggested.list.error.is_some());
    assert!(s.panel_suggestions_open().is_empty());
    // Empty.
    let mut s = on_alpha();
    answer_all(&mut s, &|m, p| if p.contains("automation-suggestions") { json!([]) } else { host(m, p) });
    assert!(s.session.automations.suggested.list.data.as_ref().is_some_and(Vec::is_empty));
    assert!(s.panel_suggestions_open().is_empty());
    // A reply of another shape is a failure, not an empty list.
    let mut s = on_alpha();
    answer_all(&mut s, &|m, p| if p.contains("automation-suggestions") { json!({ "nope": 1 }) } else { host(m, p) });
    assert!(s.session.automations.suggested.list.data.is_none());
    assert!(s.session.automations.suggested.list.error.is_some());
}

#[test]
fn a_failed_refresh_keeps_the_last_good_suggestions() {
    let mut s = on_alpha();
    answer_all(&mut s, &with_suggestions);
    s.panel_suggestions_reload();
    for (tag, _) in std::mem::take(&mut s.session.automations.unsent) {
        s.automation_replied(tag, Err(HttpError::Network("down".into())));
    }
    assert_eq!(s.panel_suggestions_open().len(), 2);
}

#[test]
fn the_setting_off_reads_nothing_and_shows_nothing() {
    let mut s = on_alpha();
    answer_all(&mut s, &with_suggestions);
    s.settings.settings.insert("suggestAutomations".into(), json!(false));
    s.automations_tick(2.0);
    assert!(s.panel_suggestions_open().is_empty());
    s.automation_changed(None);
    assert!(calls(&mut s).iter().all(|(_, p)| !p.contains("automation-suggestions")));
    // Turning it back on reads again.
    s.settings.settings.insert("suggestAutomations".into(), json!(true));
    s.automations_tick(3.0);
    assert!(calls(&mut s).iter().any(|(_, p)| p.contains("automation-suggestions?")));
}

#[test]
fn a_change_of_the_project_reads_the_suggestions_again() {
    let mut s = on_alpha();
    answer_all(&mut s, &with_suggestions);
    s.automation_changed(Some(serde_json::from_value(json!({ "project_id": "p-a" })).unwrap()));
    assert!(calls(&mut s).iter().any(|(_, p)| p.contains("automation-suggestions?project_id=p-a")));
    s.automation_changed(Some(serde_json::from_value(json!({ "project_id": "p-other" })).unwrap()));
    assert!(calls(&mut s).iter().all(|(_, p)| !p.contains("automation-suggestions")));
}

#[test]
fn not_now_hides_the_card_on_this_device_for_a_day() {
    let mut rt = panel();
    tap(&mut rt, "automation-suggestion-later-fp1");
    assert!(!present(&rt, "automation-suggestion-card-fp1"));
    assert!(present(&rt, "automation-suggestion-card-fp2"));
    let now = crate::ids::now_ms();
    assert!(rt.state.session.strips.snoozes.is_snoozed("p-a", "fp1", now + 23.0 * 3_600_000.0));
    assert!(!rt.state.session.strips.snoozes.is_snoozed("p-a", "fp1", now + 25.0 * 3_600_000.0));
    // No host call: snoozing is local, so a later read re-lists it and the snooze still hides it.
    answer_all(&mut rt.state, &with_suggestions);
    redraw(&mut rt);
    assert!(!present(&rt, "automation-suggestion-card-fp1"));
}

#[test]
fn dont_suggest_waits_for_the_host_toasts_a_refusal_and_rereads_on_success() {
    let mut rt = panel();
    tap(&mut rt, "automation-suggestion-dismiss-fp1");
    let sent = calls(&mut rt.state);
    assert_eq!(sent, [("POST".to_owned(), "/api/automation-suggestions/dismiss".to_owned())]);
    assert!(rt.state.panel_suggestions_busy());
    assert!(present(&rt, "automation-suggestion-card-fp1"), "the card waits for the host");
    // A second answer while one is in flight is refused.
    rt.state.panel_suggestion_dismiss("fp2");
    assert!(rt.state.session.automations.unsent.is_empty());
    let fetch = SuggestFetch::Dismiss { project: "p-a".into(), fingerprint: "fp1".into() };
    let refused = HttpError::Refused { status: 500, code: "IO".into(), message: "disk full".into() };
    rt.state.suggest_replied(fetch.clone(), Err(refused));
    assert!(!rt.state.panel_suggestions_busy());
    assert_eq!(rt.state.toasts.visible().len(), 1);
    assert_eq!(rt.state.panel_suggestions_open().len(), 2);
    rt.state.panel_suggestion_dismiss("fp1");
    calls(&mut rt.state);
    rt.state.suggest_replied(fetch, Ok(Value::Null));
    let after: Vec<String> = rt.state.session.automations.unsent.iter().map(|(_, r)| r.path.clone()).collect();
    assert!(after.iter().any(|p| p.contains("automation-suggestions?project_id=p-a")), "{after:?}");
    answer_all(&mut rt.state, &|m, p| if p.contains("automation-suggestions?") { json!([suggestion("fp2", "check the build")]) } else { host(m, p) });
    redraw(&mut rt);
    assert!(!present(&rt, "automation-suggestion-card-fp1"));
    assert!(present(&rt, "automation-suggestion-card-fp2"));
}

#[test]
fn create_automation_seeds_the_launcher_and_the_accept_rereads_the_list() {
    let mut rt = panel();
    tap(&mut rt, "automation-suggestion-create-fp1");
    let host = crate::composer::Host::Launcher("p-a".into());
    let draft = rt.state.draft(&host).map(|d| ui::composer::field::doc_of(&d.edit).display_text()).unwrap_or_default();
    assert!(draft.starts_with("Turn this repeated request into a scheduled background automation"), "{draft}");
    assert_eq!(rt.state.session.strips.sent.last().map(|(p, b)| (p.as_str(), b.clone())), Some(("/api/automation-suggestions/accept", Some(json!({ "project_id": "p-a", "fingerprint": "fp1" })))));
    // The accept's reply brings the list up to date, as `onAnswered` does.
    rt.state.strip_fetched(crate::chat_strips::StripFetch::Accept { fingerprint: "fp1".into() }, Ok(Value::Null));
    assert!(calls(&mut rt.state).iter().any(|(_, p)| p.contains("automation-suggestions?project_id=p-a")));
}

#[test]
fn a_read_only_server_gates_create_and_dismiss_but_not_now_stays() {
    let mut rt = panel();
    rt.state.first_run.gate = crate::first_run::Gate::Ok;
    rt.state.first_run.writes = model::setup::Writes::Refused;
    redraw(&mut rt);
    rt.state.panel_suggestion_create("fp1");
    rt.state.panel_suggestion_dismiss("fp1");
    assert!(rt.state.session.automations.unsent.is_empty());
    assert!(rt.state.session.strips.sent.is_empty());
    tap(&mut rt, "automation-suggestion-later-fp1");
    assert!(!present(&rt, "automation-suggestion-card-fp1"), "snoozing is local, so it works");
}

#[test]
fn the_empty_automations_pane_keeps_the_section_above_the_empty_state() {
    let mut s = on_alpha();
    s.session.strips.snoozes_read = SnoozeRead::Settled;
    answer_all(&mut s, &|m, p| match (m, p) {
        ("GET", p) if p.starts_with("/api/automations?project_id=") => json!([]),
        _ => with_suggestions(m, p),
    });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(present(&rt, "automations-empty"));
    assert!(present(&rt, "automation-suggestion-card-fp1"));
}
