use serde_json::{Value, json};

use super::*;

fn policy(revision: u64) -> Value {
    json!({ "revision": revision, "enabled": true })
}

fn words(f: &Failure) -> String {
    format!("{}|{}", f.code, f.error)
}

fn conflict() -> Failure {
    Failure::new("invalid_params", "revision_conflict: stale")
}

fn ready(revision: u64) -> Scope {
    let mut s = Scope::default();
    let Request::Read { generation, .. } = s.open() else { panic!("open reads") };
    s.read_replied(generation, false, Ok(policy(revision)), words);
    s
}

#[test]
fn open_shows_loading_until_the_read_answers() {
    let mut s = Scope::default();
    assert_eq!(s.open(), Request::Read { generation: 1, for_edit: false });
    assert_eq!(s.resource, Resource::Loading);
    s.read_replied(1, false, Ok(policy(3)), words);
    assert_eq!(s.policy(), Some(&policy(3)));
}

#[test]
fn an_older_read_never_replaces_a_newer_one() {
    let mut s = ready(1);
    let old = s.reload();
    let new = s.reload();
    let (Request::Read { generation: g_old, .. }, Request::Read { generation: g_new, .. }) = (old, new) else { panic!() };
    s.read_replied(g_new, false, Ok(policy(5)), words);
    s.read_replied(g_old, false, Ok(policy(4)), words);
    assert_eq!(s.policy(), Some(&policy(5)));
}

#[test]
fn a_failed_first_read_is_the_error_state() {
    let mut s = Scope::default();
    s.open();
    s.read_replied(1, false, Err(Failure::new("NETWORK_ERROR", "offline")), words);
    assert_eq!(s.resource, Resource::Error(Failure::new("NETWORK_ERROR", "offline")));
}

#[test]
fn an_edit_applies_over_the_known_revision_and_adopts_the_reply() {
    let mut s = ready(3);
    let op = json!({ "op": "set_enabled", "enabled": false });
    assert_eq!(s.edit("switch", op.clone()), Some(Request::Apply { revision: 3, op: op.clone() }));
    assert!(s.busy("switch"));
    assert!(!s.busy("allow"));
    let (next, settled) = s.apply_replied(Ok(policy(4)), words);
    assert_eq!(next, None);
    assert_eq!(settled, Some(Settled { slot: "switch", op, failure: None }));
    assert_eq!(s.policy(), Some(&policy(4)));
    assert!(!s.busy("switch"));
}

#[test]
fn a_read_out_when_an_edit_lands_cannot_undo_it() {
    let mut s = ready(3);
    let Request::Read { generation, .. } = s.reload() else { panic!() };
    s.edit("switch", json!({ "op": "x" }));
    s.apply_replied(Ok(policy(4)), words);
    s.read_replied(generation, false, Ok(policy(3)), words);
    assert_eq!(s.policy(), Some(&policy(4)));
}

#[test]
fn an_edit_before_the_first_read_reads_its_revision_first() {
    let mut s = Scope::default();
    s.open();
    let op = json!({ "op": "add_app", "app": "Calculator" });
    assert_eq!(s.edit("allow", op.clone()), Some(Request::Read { generation: 1, for_edit: true }));
    let (next, settled) = s.read_replied(1, true, Ok(policy(7)), words);
    assert_eq!(next, Some(Request::Apply { revision: 7, op }));
    assert_eq!(settled, None);
}

#[test]
fn edits_run_one_at_a_time_in_order_over_the_newest_revision() {
    let mut s = ready(1);
    let a = json!({ "op": "a" });
    let b = json!({ "op": "b" });
    assert_eq!(s.edit("switch", a.clone()), Some(Request::Apply { revision: 1, op: a }));
    assert_eq!(s.edit("allow", b.clone()), None, "the second waits for the first");
    assert!(s.busy("allow"));
    let (next, _) = s.apply_replied(Ok(policy(2)), words);
    assert_eq!(next, Some(Request::Apply { revision: 2, op: b }));
}

#[test]
fn a_conflict_rereads_and_retries_four_times_then_explains() {
    let mut s = ready(1);
    let op = json!({ "op": "remove_app", "app": "Notes" });
    s.edit("allow", op.clone());
    for round in 0..MAX_CONFLICT_RETRIES {
        let (next, settled) = s.apply_replied(Err(conflict()), words);
        assert_eq!(settled, None, "round {round} retries");
        let Some(Request::Read { generation, for_edit: true }) = next else { panic!("round {round} reads") };
        let (next, _) = s.read_replied(generation, true, Ok(policy(10 + u64::from(round))), words);
        assert_eq!(next, Some(Request::Apply { revision: 10 + u64::from(round), op: op.clone() }));
    }
    let (next, settled) = s.apply_replied(Err(conflict()), words);
    assert_eq!(next, None);
    let failure = settled.and_then(|s| s.failure).expect("the fifth conflict fails");
    assert_eq!(failure.error, "revision_conflict: the policy kept changing; reload and retry");
    assert_eq!(s.error("allow"), Some("invalid_params|revision_conflict: the policy kept changing; reload and retry"));
}

#[test]
fn a_failure_stays_beside_its_control_until_that_control_succeeds() {
    let mut s = ready(1);
    s.edit("allow", json!({ "op": "add_origin" }));
    s.apply_replied(Err(Failure::new("invalid_params", "invalid_origin: nope")), words);
    assert_eq!(s.error("allow"), Some("invalid_params|invalid_origin: nope"));
    assert_eq!(s.error("switch"), None);
    s.edit("switch", json!({ "op": "set" }));
    s.apply_replied(Ok(policy(2)), words);
    assert!(s.error("allow").is_some(), "another control's success leaves it");
    s.edit("allow", json!({ "op": "add_origin" }));
    s.apply_replied(Ok(policy(3)), words);
    assert_eq!(s.error("allow"), None);
}

#[test]
fn a_failed_read_for_an_edit_fails_that_edit_and_runs_the_next() {
    let mut s = Scope::default();
    s.open();
    s.edit("a", json!({ "op": "a" }));
    s.edit("b", json!({ "op": "b" }));
    let (next, settled) = s.read_replied(1, true, Err(Failure::new("NETWORK_ERROR", "down")), words);
    assert_eq!(settled.map(|s| s.slot), Some("a"));
    assert_eq!(next, Some(Request::Read { generation: 1, for_edit: true }));
}

#[test]
fn failures_split_only_known_reasons() {
    let known = ["invalid_app_id"];
    let f = Failure::new("invalid_params", "invalid_app_id: Troupe can't be added");
    assert_eq!(f.reason(&known), Some("invalid_app_id"));
    assert_eq!(f.message(&known), "Troupe can't be added");
    let g = Failure::new("INTERNAL", "boom: bad");
    assert_eq!(g.reason(&known), None);
    assert_eq!(g.message(&known), "boom: bad");
}

#[test]
fn a_slow_apply_reply_never_replaces_a_newer_policy() {
    let mut s = ready(3);
    s.edit("switch", json!({ "op": "x" }));
    let Request::Read { generation, .. } = s.reload() else { panic!() };
    s.read_replied(generation, false, Ok(policy(6)), words);
    let (_, settled) = s.apply_replied(Ok(policy(4)), words);
    assert!(settled.is_some_and(|s| s.failure.is_none()), "the edit itself succeeded");
    assert_eq!(s.policy(), Some(&policy(6)));
}

#[test]
fn a_newer_read_out_when_an_edit_lands_still_shows() {
    let mut s = ready(3);
    let Request::Read { generation, .. } = s.reload() else { panic!() };
    s.edit("switch", json!({ "op": "x" }));
    s.apply_replied(Ok(policy(4)), words);
    s.read_replied(generation, false, Ok(policy(5)), words);
    assert_eq!(s.policy(), Some(&policy(5)));
}
