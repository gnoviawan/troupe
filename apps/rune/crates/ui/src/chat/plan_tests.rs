//! `PlanPanel`'s reopen rule (`previousList` / `isNewPlanList`) and its motion specs.

use model::acp::types::PlanEntry;
use rune::Transition;
use serde_json::json;

use model::acp::{is_new_plan_list, plan_entry_keys as entry_keys};

use super::Reader;
use super::plan::*;

fn plan(items: &[(&str, &str)]) -> Vec<PlanEntry> {
    items.iter().map(|(content, status)| serde_json::from_value(json!({ "content": content, "status": status })).expect("an entry")).collect()
}

#[test]
fn keys_and_new_lists_follow_plan_session() {
    let with_id: PlanEntry = serde_json::from_value(json!({ "content": "  Write tests ", "id": " t1 " })).unwrap();
    assert_eq!(entry_keys(&with_id), ["content:Write tests", "id:t1"]);
    assert_eq!(identity(&with_id), "id:t1");
    let a = vec!["content:a".to_owned()];
    let b = vec!["content:b".to_owned()];
    assert!(is_new_plan_list(&a, &b));
    assert!(!is_new_plan_list(&a, &[b[0].clone(), a[0].clone()]), "one shared entry is an update");
    assert!(!is_new_plan_list(&[], &b), "no previous list: nothing to reopen");
    assert!(!is_new_plan_list(&a, &[]));
}

#[test]
fn a_new_plan_opens_a_plan_the_reader_folded() {
    let mut r = Reader::default();
    let first = plan(&[("Read", "completed"), ("Write", "in_progress")]);
    assert!(!r.note_plan("s", Some(&first)), "the first plan is the baseline");
    r.toggle_plan("s", false, false);
    assert!(r.plan_collapsed("s", false, false), "the reader folded it");
    let update = plan(&[("Read", "completed"), ("Write", "completed"), ("Ship", "pending")]);
    assert!(!r.note_plan("s", Some(&update)), "an in-place update");
    assert!(r.plan_collapsed("s", false, false), "an update keeps the reader's fold");
    let next = plan(&[("Plan B", "pending")]);
    assert!(r.note_plan("s", Some(&next)));
    assert!(!r.plan_collapsed("s", false, false), "a new plan opens");
    assert!(r.plan_collapsed("s", true, false), "and closes once it finishes");
}

#[test]
fn a_new_plan_opens_on_the_phone_and_shuts_its_details() {
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending")])));
    assert!(r.plan_collapsed("s", false, true), "the phone starts folded");
    r.toggle_plan_entry("s", "content:A");
    r.note_plan("s", Some(&plan(&[("B", "pending")])));
    assert!(!r.plan_collapsed("s", false, true), "setCollapsed(settled) on a new plan");
    assert!(!r.is_plan_entry_open("s", "content:A"), "the old entry's detail does not carry over");
}

#[test]
fn a_finished_new_plan_stays_closed_and_a_clear_keeps_the_last_list() {
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending")])));
    assert!(!r.note_plan("s", None), "a cleared plan changes nothing");
    assert!(!r.note_plan("s", Some(&[])), "nor does an empty list");
    assert!(r.note_plan("s", Some(&plan(&[("B", "completed")]))), "compared with the list before the clear");
    assert!(r.plan_collapsed("s", true, false), "a finished plan stays closed");
}

#[test]
fn motion_specs_match_the_react_panel() {
    assert_eq!(card_transition(true), Transition::none(), "reduced motion: the card lands");
    let card = card_transition(false);
    assert_eq!(card.insertion.offset.y, -4.0);
    assert_eq!(card.insertion.opacity, 0.0);
    assert!(!card.pop_layout);
    assert_eq!(card.springs.enter, spring_soft());
    let soft = spring_soft();
    assert!(soft.bounce < 0.05 && soft.duration > 0.2 && soft.duration < 0.4, "CHAT_SPRING_SOFT has no overshoot: {soft:?}");

    let delays: Vec<f32> = (0..6).map(|n| entry_enter(n, false).1).collect();
    assert_eq!(delays, [0.0, 0.08, 0.16, 0.24, 0.24, 0.24], "80 ms steps, capped at three");
    let (enter, _) = entry_enter(1, false);
    assert_eq!(enter.insertion.offset.y, 6.0);
    assert_eq!(enter.removal, Transition::none().removal);
    assert_eq!(entry_enter(5, true), (Transition::none(), 0.0));

    assert_eq!(ICON_POP[0].opacity, 0.0, "iconPop fades the new mark in");
    assert_eq!(ICON_POP[0].scale, 0.96);
    assert_eq!(ICON_POP[1].at, 0.25, "ICON_ENTER: 250 ms");
    assert_eq!(ICON_POP[1].easing, rune::Easing::EASE_OUT, "an entrance eases out");
    assert!(status_pop(false).is_some());
    assert_eq!(status_pop(true), None);
    let t = theme::tokens("termul", true);
    let open = disclosure_curve(t, true);
    assert_eq!(open.curve, rune::Curve::tween(0.25, rune::Easing::cubic(0.22, 1.0, 0.36, 1.0)), "CHAT_COLLAPSE");
    assert_eq!(disclosure_curve(t, false), open, "the same 250 ms both ways");
}

#[test]
fn the_body_glides_on_the_accordion_timing() {
    let t = theme::tokens("termul", true);
    let body = body_transition(t, false);
    assert!(!body.pop_layout, "its slot closes as it leaves");
    assert_eq!(body.insertion.opacity, 1.0, "the chat collapse animates the track only, no fade");
    assert!((body.springs.enter.duration - t.numbers.acc_expand / 1000.0).abs() < 1e-6);
    assert!((body.springs.exit.duration - t.numbers.acc_collapse / 1000.0).abs() < 1e-6);
    assert_eq!(body_transition(t, true), Transition::none());
}

fn entry(v: serde_json::Value) -> PlanEntry {
    serde_json::from_value(v).expect("an entry")
}

#[test]
fn every_step_has_a_name_of_its_own() {
    let names = crate::chat::plan::entry_ids(&plan(&[("A", "pending"), ("A", "pending"), ("A#1", "pending"), ("1:content:A", "pending")]));
    let own: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(own.len(), 4, "{names:?}");
}

#[test]
fn an_open_step_stays_open_when_it_gets_an_id_and_when_its_text_changes_after() {
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending"), ("B", "pending")])));
    r.toggle_plan_entry("s", "content:A");
    let b = || entry(serde_json::json!({ "content": "B", "status": "pending" }));
    let a = |text: &str| entry(serde_json::json!({ "id": "x", "content": text, "status": "pending" }));
    r.note_plan("s", Some(&[a("A"), b()]));
    assert!(r.is_plan_entry_open("s", "id:x") && !r.is_plan_entry_open("s", "content:B"));
    r.note_plan("s", Some(&[a("A, but better"), b()]));
    assert!(r.is_plan_entry_open("s", "id:x"));

    // The agent gives two steps the same id.
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending"), ("B", "pending")])));
    r.toggle_plan_entry("s", "content:A");
    let list = [entry(serde_json::json!({ "id": "x", "content": "B", "status": "pending" })), a("A")];
    r.note_plan("s", Some(&list));
    let open: Vec<bool> = crate::chat::plan::entry_ids(&list).iter().map(|name| r.is_plan_entry_open("s", name)).collect();
    assert_eq!(open, [false, true]);

    // Two steps with one text, of which the open one goes: the other one doesn't take its place.
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending"), ("A", "pending"), ("B", "pending")])));
    r.toggle_plan_entry("s", "content:A");
    r.note_plan("s", Some(&[a("A"), b()]));
    assert!(!r.is_plan_entry_open("s", "id:x"));
    // Nor when it gets another id later.
    r.note_plan("s", Some(&[entry(serde_json::json!({ "id": "y", "content": "A", "status": "pending" })), b()]));
    assert!(!r.is_plan_entry_open("s", "id:y"));

    // Two steps with one text: nobody can say which of them was open.
    let mut r = Reader::default();
    r.note_plan("s", Some(&plan(&[("A", "pending"), ("B", "pending")])));
    r.toggle_plan_entry("s", "content:A");
    let twin = entry(serde_json::json!({ "id": "y", "content": "A", "status": "pending" }));
    r.note_plan("s", Some(&[a("A"), twin, b()]));
    assert!(!r.is_plan_entry_open("s", "id:x") && !r.is_plan_entry_open("s", "id:y"));
}
