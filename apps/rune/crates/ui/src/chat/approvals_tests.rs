use super::approvals::{APPROVAL_GUARD_MS, Picks};

#[test]
fn the_guard_holds_for_400_ms_from_when_the_request_showed() {
    let mut picks = Picks::default();
    assert!(!picks.too_early("perm-1", 1_000.0), "a request never stamped is not held");
    picks.stamp_shown(&["perm-1".to_owned()], 1_000.0);
    assert!(picks.too_early("perm-1", 1_000.0 + APPROVAL_GUARD_MS - 1.0));
    assert!(!picks.too_early("perm-1", 1_000.0 + APPROVAL_GUARD_MS));
    assert!(!picks.too_early("perm-1", 900.0), "a clock that stepped back opens the guard");
    picks.stamp_shown(&["perm-1".to_owned()], 5_000.0);
    assert!(!picks.too_early("perm-1", 5_000.0), "staying on screen keeps the first stamp");
    picks.stamp_shown(&[], 6_000.0);
    picks.stamp_shown(&["perm-1".to_owned()], 7_000.0);
    assert!(picks.too_early("perm-1", 7_100.0), "showing again restarts it");
}

#[test]
fn forgetting_a_question_clears_its_picks_text_and_fold() {
    let mut picks = Picks::default();
    picks.toggle("q-1", "main", false);
    picks.other("q-1").text = "something else".into();
    picks.set_minimized("q-1", true);
    assert!(picks.is_minimized("q-1"));
    picks.forget("q-1");
    assert!(!picks.is_minimized("q-1"));
    assert!(picks.of("q-1").is_empty(), "the pick goes");
    assert!(picks.other_of("q-1").is_none(), "the typed answer goes");
}

#[test]
fn a_request_shows_the_text_that_explains_it() {
    use super::approvals::explanation;
    use serde_json::json;
    let call = |words: &str| json!({ "content": [{ "type": "diff", "path": "a" }, { "type": "content", "content": { "type": "text", "text": words } }] }).as_object().cloned().unwrap();
    assert_eq!(explanation(Some(&call("Which branch?")), &["Setup"]).as_deref(), Some("Which branch?"));
    assert_eq!(explanation(Some(&call("```json\n{\"a\": 1}\n```")), &[]).as_deref(), Some("{\"a\": 1}"));
    assert_eq!(explanation(Some(&call("`ls`")), &["ls"]), None);
    assert_eq!(explanation(Some(&call(&"x".repeat(3000))), &[]).unwrap().chars().count(), 2001);
    assert_eq!(explanation(None, &[]), None);
}
