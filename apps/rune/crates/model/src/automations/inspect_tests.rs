use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::*;
use crate::automations::run::overlay;
use crate::automations::{Run, Step};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../src/shared/types/__fixtures__/automation.json"
    ))
    .expect("automation.json")
}

fn runs() -> Vec<Run> {
    serde_json::from_value(fixture()["runs"].clone()).expect("runs")
}

fn steps() -> Vec<Step> {
    serde_json::from_value(fixture()["steps"].clone()).expect("steps")
}

#[test]
fn approval_output_reads_the_message_and_a_whole_decision_only() {
    assert_eq!(
        approval_output(&json!({ "message": "Ship b?" })),
        Some(ApprovalOutput {
            message: "Ship b?".into(),
            decided: None
        })
    );
    assert_eq!(
        approval_output(&json!({ "message": "m", "decision": "timed_out", "decided_at": 5 }))
            .and_then(|o| o.decided),
        Some((Decision::TimedOut, 5.0))
    );
    // Another shape hides the approval detail.
    assert_eq!(
        approval_output(&json!({ "message": "m", "decision": "maybe", "decided_at": 5 })),
        None
    );
    assert_eq!(
        approval_output(&json!({ "message": "m", "decision": "approved" })),
        None
    );
    assert_eq!(approval_output(&json!({ "items": [] })), None);
    assert_eq!(approval_output(&json!("text")), None);
}

#[test]
fn the_parked_message_is_none_while_loading_and_empty_without_a_row() {
    let runs = runs();
    let gate = &runs[2];
    assert_eq!(approval_message(gate, None), None);
    // Iteration 1 waits on "Ship b?"; iteration 0's rejected "Ship a?" is not it.
    assert_eq!(
        approval_message(gate, Some(&steps())),
        Some("Ship b?".into())
    );
    assert_eq!(approval_message(gate, Some(&[])), Some(String::new()));
    // A run parked on a wait has no approval key.
    assert_eq!(park_key(&runs[1]), None);
    assert_eq!(park_key(gate), Some(("gate".into(), Some(1))));
    assert_eq!(park_key(&runs[0]), None);
}

#[test]
fn the_decide_card_shows_only_in_the_iteration_that_waits() {
    let runs = runs();
    let steps = steps();
    let mut picks = BTreeMap::new();
    // Outside a loop: always, on the parked step only.
    let gate = &runs[2];
    let shown = overlay(gate, &steps, &picks);
    assert!(parked_here(gate, "gate", &shown));
    assert!(!parked_here(gate, "pause", &shown));
    // Inside one: in the iteration the run waits on (1), not in iteration 0.
    let mut looped = gate.clone();
    looped.graph.edges.push(
        serde_json::from_value(json!({ "from": "each", "port": "item", "to": "gate" }))
            .expect("edge"),
    );
    // Before the steps load no iteration is known, so the card (and its retry) shows.
    assert!(parked_here(&looped, "gate", &overlay(&looped, &[], &picks)));
    picks.insert("each".to_owned(), 1);
    let waiting = overlay(&looped, &steps, &picks);
    assert_eq!(
        waiting.loop_of.get("gate").map(String::as_str),
        Some("each")
    );
    assert!(parked_here(&looped, "gate", &waiting));
    picks.insert("each".to_owned(), 0);
    let earlier = overlay(&looped, &steps, &picks);
    assert!(!parked_here(&looped, "gate", &earlier));
}

#[test]
fn step_facts_follow_react_s_rows() {
    let step: Step = serde_json::from_value(json!({
        "run_id": "r", "node_id": "gate", "iteration": null, "status": "waiting",
        "output": { "message": "Ship?" }, "error": null,
        "started_at": 1_773_046_800_000_i64, "finished_at": null, "wait_until": 1_773_133_200_000_i64
    }))
    .expect("step");
    let facts = step_facts(&step, NodeKind::Approval, 1_773_046_800_000.0, 0);
    let terms: Vec<&str> = facts.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(terms, ["Started", "Waiting for approval until"]);
    assert_eq!(facts[0].1, "9:00:00 AM");
    assert_eq!(
        step_facts(&step, NodeKind::Wait, 0.0, 0)[1].0,
        "Waiting until"
    );
    let mut done = step.clone();
    done.status = StepStatus::Succeeded;
    done.finished_at = Some(1_773_046_802_500.0);
    let facts = step_facts(&done, NodeKind::Http, 0.0, 0);
    assert_eq!(facts[1], ("Duration".into(), "3 s".into()));
    assert_eq!(clock(0.0, -60), "11:00:00 PM");
    assert_eq!(clock(12.0 * 3_600_000.0 + 61_000.0, 0), "12:01:01 PM");
}

#[test]
fn output_text_pretty_prints_in_insertion_order() {
    assert_eq!(output_text(&Value::Null), None);
    assert_eq!(output_text(&json!("plain")), Some("plain".into()));
    assert_eq!(
        output_text(&json!({ "z": 1, "a": [true] })),
        Some("{\n  \"z\": 1,\n  \"a\": [\n    true\n  ]\n}".into())
    );
}

#[test]
fn secret_rows_union_the_referenced_and_stored_names() {
    let stored: BTreeSet<String> = ["OLD".to_owned(), "API_KEY".to_owned()].into();
    assert_eq!(
        secret_names(&["HOOK".into(), "API_KEY".into()], Some(&stored)),
        ["API_KEY", "HOOK", "OLD"]
    );
    assert_eq!(secret_names(&["B".into(), "A".into()], None), ["A", "B"]);
}

#[test]
fn the_output_preview_stops_at_its_cap_and_says_so() {
    let big = json!({ "items": (0..5000).map(|i| json!({ "title": format!("é item {i}") })).collect::<Vec<_>>() });
    let (text, cut) = output_preview(&big, 1000).expect("preview");
    assert!(cut && text.len() <= 1000, "{}", text.len());
    assert!(output_text(&big).expect("text").starts_with(&text));
    assert_eq!(
        output_preview(&json!({ "a": 1 }), 1000),
        Some(("{\n  \"a\": 1\n}".into(), false))
    );
    let (s, cut) = output_preview(&json!("ééé"), 3).expect("string");
    assert_eq!((s.as_str(), cut), ("é", true));
    assert_eq!(output_preview(&Value::Null, 10), None);
}
