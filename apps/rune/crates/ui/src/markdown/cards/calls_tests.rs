//! What a card's `Query` and `Mutation` ask of the app, what each answer shows, and that nothing
//! that changes something runs before the reader allowed it.

use serde_json::json;

use super::super::tests::{S, drawn, press, says, settle};
use super::super::{CardAsk, CardCall, CardReply};
use rune::Runtime;

const READS: &str = r#"$team = "red"
issues = Query("mcp__github__list_issues", {team: $team}, {rows: []}, 30)
root = Card([TextContent("Open: " + @Count(issues.rows)), Button("Blue", Action([@Set($team, "blue")])), Button("Again", Action([@Run(issues)]))])"#;

const WRITES: &str = r#"close = Mutation("github.close_issue", {number: 7})
root = Card([Button("Close it", Action([@Run(close), @ToAssistant("Closed.")])), TextContent("Status " + close.status)])"#;

/// The reads the card asked for since the last look, once each.
fn reads(rt: &Runtime<S>) -> Vec<CardCall> {
    let mut calls = std::mem::take(&mut *rt.state.reads.borrow_mut());
    calls.dedup();
    calls
}

fn answer(rt: &mut Runtime<S>, call: &CardCall, reply: CardReply) {
    let call = call.clone();
    rt.update(|s, _| {
        let asks = s.views.entry(call.card.clone()).or_default().answer(call, reply);
        s.asks.extend(asks);
    });
    settle(rt);
}

fn calls(rt: &Runtime<S>) -> Vec<(CardCall, bool)> {
    rt.state.asks.iter().filter_map(|ask| if let CardAsk::Call { call, allowed } = ask { Some((call.clone(), *allowed)) } else { None }).collect()
}

fn tick(rt: &mut Runtime<S>, now: f64) {
    rt.update(|s, _| s.views.values_mut().for_each(|view| drop(view.tick(now))));
    settle(rt);
}

#[test]
fn a_query_asks_once_its_reply_is_written_and_shows_the_answer() {
    let mut rt = drawn(READS);
    let asked = reads(&rt);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].tool.as_str(), &asked[0].args), ("mcp__github__list_issues", &json!({"team": "red"})));
    assert!(says(&rt, "Open: 0") && says(&rt, "Reading list_issues on github"));

    answer(&mut rt, &asked[0], CardReply::Done(json!({"rows": [1, 2, 3]})));
    assert!(says(&rt, "Open: 3") && !says(&rt, "Reading"));
    assert_eq!(reads(&rt), [], "an answer is not asked for again");
}

#[test]
fn a_streaming_card_asks_nothing() {
    let rt = super::super::tests::open(S { reply: format!("```openui\n{READS}"), streaming: true, ..S::default() }, 760.0);
    assert_eq!(reads(&rt), []);
}

#[test]
fn other_arguments_and_a_run_read_again() {
    let mut rt = drawn(READS);
    let first = reads(&rt).remove(0);
    answer(&mut rt, &first, CardReply::Done(json!({"rows": [1]})));
    press(&mut rt, "Blue");
    let blue = reads(&rt).remove(0);
    assert_eq!(blue.args, json!({"team": "blue"}));
    assert!(says(&rt, "Open: 1"), "the old answer stays until the new one is there");
    answer(&mut rt, &blue, CardReply::Done(json!({"rows": [1, 2]})));
    press(&mut rt, "Again");
    assert_eq!(reads(&rt), [blue]);
    assert!(says(&rt, "Open: 2"));
}

#[test]
fn a_query_with_a_refresh_reads_again_after_that_long() {
    let mut rt = drawn(READS);
    let call = reads(&rt).remove(0);
    answer(&mut rt, &call, CardReply::Done(json!({"rows": [1]})));
    tick(&mut rt, 100.0);
    tick(&mut rt, 129.0);
    assert_eq!(reads(&rt), []);
    tick(&mut rt, 130.0);
    assert_eq!(reads(&rt), [call]);
}

#[test]
fn a_failed_read_says_why_and_is_asked_again_only_on_a_press() {
    let mut rt = drawn(READS);
    let call = reads(&rt).remove(0);
    answer(&mut rt, &call, CardReply::Done(json!({"rows": [1]})));
    press(&mut rt, "Again");
    let _ = reads(&rt);
    answer(&mut rt, &call, CardReply::Failed("No network.".into()));
    assert!(says(&rt, "list_issues on github did not finish: No network."));
    assert_eq!(reads(&rt), []);
    press(&mut rt, "Try again");
    assert_eq!(reads(&rt), [call]);
}

#[test]
fn a_read_that_may_change_things_waits_for_the_reader_and_never_repeats_by_itself() {
    let mut rt = drawn(READS);
    let call = reads(&rt).remove(0);
    answer(&mut rt, &call, CardReply::Asks);
    assert!(says(&rt, "Allow list_issues on github?") && says(&rt, "team: red"));
    assert_eq!((reads(&rt), calls(&rt)), (vec![], vec![]));
    press(&mut rt, "Allow once");
    assert_eq!(calls(&rt), [(call.clone(), true)]);
    answer(&mut rt, &call, CardReply::Done(json!({"rows": [1]})));
    let _ = reads(&rt);
    tick(&mut rt, 100.0);
    tick(&mut rt, 1_000.0);
    assert_eq!(reads(&rt), []);
}

#[test]
fn a_mutation_runs_on_a_press_and_the_steps_after_it_wait_for_its_answer() {
    let mut rt = drawn(WRITES);
    assert!(says(&rt, "Status idle"));
    press(&mut rt, "Close it");
    let [(call, allowed)] = calls(&rt).try_into().expect("one call");
    assert!(!allowed && call.mutation);
    assert_eq!((call.tool.as_str(), &call.args), ("github.close_issue", &json!({"number": 7})));
    assert!(says(&rt, "Status loading"));

    answer(&mut rt, &call, CardReply::Asks);
    press(&mut rt, "Close it");
    assert_eq!(rt.state.asks.len(), 1, "neither a second call nor the message, while it waits");
    press(&mut rt, "Allow once");
    assert_eq!(calls(&rt)[1], (call.clone(), true));
    answer(&mut rt, &call, CardReply::Done(json!({"ok": true})));
    assert!(says(&rt, "Status success"));
    assert_eq!(rt.state.asks[2..], [CardAsk::Send("Closed.".into())]);
}

#[test]
fn a_mutation_that_is_not_allowed_stops_there() {
    let mut rt = drawn(WRITES);
    press(&mut rt, "Close it");
    let call = calls(&rt).remove(0).0;
    answer(&mut rt, &call, CardReply::Asks);
    press(&mut rt, "Don't allow");
    assert_eq!(rt.state.asks.len(), 1);
    assert!(says(&rt, "Status error") && says(&rt, "You did not allow it."));
    press(&mut rt, "Close it");
    assert_eq!(calls(&rt).len(), 2, "a new press asks anew");
}

#[test]
fn a_late_answer_to_an_old_question_changes_nothing() {
    let mut rt = drawn(READS);
    let red = reads(&rt).remove(0);
    press(&mut rt, "Blue");
    let blue = reads(&rt).remove(0);
    answer(&mut rt, &blue, CardReply::Done(json!({"rows": [1, 2]})));
    for late in [CardReply::Failed("No network.".into()), CardReply::Asks, CardReply::Done(json!({"rows": []}))] {
        answer(&mut rt, &red, late);
        assert!(says(&rt, "Open: 2") && !says(&rt, "No network.") && !says(&rt, "Allow"));
    }
    tick(&mut rt, 100.0);
    tick(&mut rt, 130.0);
    assert_eq!(reads(&rt), [blue], "it still repeats");
}

#[test]
fn two_mutations_at_once_each_keep_the_steps_after_them() {
    let mut rt = drawn(
        r#"a = Mutation("shop.a", {})
b = Mutation("shop.b", {})
root = Card([Button("Do A", Action([@Run(a), @ToAssistant("A is done.")])), Button("Do B", Action([@Run(b), @ToAssistant("B is done.")]))])"#,
    );
    press(&mut rt, "Do A");
    press(&mut rt, "Do B");
    let [(a, _), (b, _)] = calls(&rt).try_into().expect("two calls");
    answer(&mut rt, &a, CardReply::Done(json!("ok")));
    answer(&mut rt, &b, CardReply::Done(json!("ok")));
    assert_eq!(rt.state.asks[2..], [CardAsk::Send("A is done.".into()), CardAsk::Send("B is done.".into())]);
}

#[test]
fn a_yes_counts_only_for_the_call_that_was_shown() {
    let mut rt = drawn(WRITES);
    press(&mut rt, "Close it");
    let call = calls(&rt).remove(0).0;
    answer(&mut rt, &call, CardReply::Asks);
    let view = rt.state.views.get_mut(&call.card).expect("the card's view");
    let other = CardCall { args: json!({"number": 8}), ..call.clone() };
    assert_eq!(view.decide(&other, true), None);
    assert_eq!(view.decide(&call, true), Some(call));
}

#[test]
fn arguments_too_long_to_read_cannot_be_allowed() {
    let program = format!("send = Mutation(\"shop.send\", {{text: \"{}\"}})\nroot = Card([Button(\"Send\", Action([@Run(send)]))])", "word ".repeat(1_000));
    let mut rt = drawn(&program);
    press(&mut rt, "Send");
    let call = calls(&rt).remove(0).0;
    answer(&mut rt, &call, CardReply::Asks);
    assert!(says(&rt, "too much to check here") && says(&rt, "Don't allow") && !says(&rt, "Allow once"));
}
