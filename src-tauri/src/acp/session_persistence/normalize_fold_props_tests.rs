//! Metamorphic properties for the message fold, from 5b3b0ac50 (#1494) (#3012, P1.4n).
//!
//! `fold_step` counts the chat's message bubbles as records are appended, mirroring
//! `fold_session_records`. Some records are transparent: they neither open nor close a bubble.
//! Inserting them anywhere must leave every other record's step unchanged.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Value};

use super::{fold_step, FoldState};

/// A content value a chunk may carry.
fn content() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        Just(json!({ "type": "text", "text": "" })),
        Just(json!({ "type": "text", "text": "hi" })),
        Just(json!({ "text": "no type" })),
        Just(json!({ "type": "image", "data": "x" })),
    ]
}

fn chunk(parent: Option<&'static str>) -> impl Strategy<Value = (String, Value)> {
    (
        proptest::option::of(select(&["agent", "thought", "assistant"][..])),
        content(),
    )
        .prop_map(move |(role, content)| {
            let mut payload = json!({ "content": content });
            if let Some(role) = role {
                payload["role"] = json!(role);
            }
            if let Some(parent) = parent {
                payload["parentToolCallId"] = json!(parent);
            }
            ("message_chunk".to_owned(), payload)
        })
}

/// Any record of the main chat. A chunk may carry an empty `parentToolCallId`, which is not
/// a sub-agent's.
fn event() -> impl Strategy<Value = (String, Value)> {
    prop_oneof![
        1 => select(&["user_prompt", "user_steer", "tool_call", "agent_switch", "tool_call_update", "plan"][..])
            .prop_map(|t| (t.to_owned(), json!({}))),
        1 => select(&["end_turn", "interrupted", "cancelled"][..])
            .prop_map(|r| ("prompt_complete".to_owned(), json!({ "stopReason": r }))),
        3 => chunk(None),
        1 => chunk(Some("")),
    ]
}

/// A sub-agent's chunk: any role and content, under its dispatch.
fn subagent_chunk() -> impl Strategy<Value = (String, Value)> {
    chunk(Some("call-7"))
}

/// A record the fold must treat as transparent whatever the state.
fn transparent() -> impl Strategy<Value = (String, Value)> {
    prop_oneof![
        subagent_chunk(),
        select(&["agent", "thought"][..]).prop_map(|role| (
            "message_chunk".to_owned(),
            json!({ "role": role, "content": null })
        )),
        Just((
            "tool_call_update".to_owned(),
            json!({ "status": "completed" })
        )),
        Just(("plan".to_owned(), json!({ "entries": [] }))),
        Just((
            "prompt_complete".to_owned(),
            json!({ "stopReason": "interrupted" })
        )),
    ]
}

/// Folds `events`, returning each step's state after it and whether it opened a bubble.
fn steps(events: &[(String, Value)]) -> Vec<(FoldState, bool)> {
    let mut state = FoldState::default();
    events
        .iter()
        .map(|(type_, payload)| {
            let (next, opens) = fold_step(state, type_, payload);
            state = next;
            (next, opens)
        })
        .collect()
}

/// `base` with `extra` inserted at the given positions, each marked as inserted.
fn interleave(
    base: &[(String, Value)],
    extra: &[(usize, (String, Value))],
) -> Vec<(bool, (String, Value))> {
    let mut out: Vec<(bool, (String, Value))> = base.iter().cloned().map(|e| (false, e)).collect();
    for (at, e) in extra {
        let at = at % (out.len() + 1);
        out.insert(at, (true, e.clone()));
    }
    out
}

fn check(
    base: &[(String, Value)],
    extra: &[(usize, (String, Value))],
) -> Result<(), TestCaseError> {
    let want = steps(base);
    let mixed = interleave(base, extra);
    let events: Vec<(String, Value)> = mixed.iter().map(|(_, e)| e.clone()).collect();
    let got = steps(&events);
    let mut before = FoldState::default();
    let mut kept = Vec::new();
    for ((inserted, e), step) in mixed.iter().zip(&got) {
        if *inserted {
            prop_assert!(!step.1, "inserted {:?} opened a bubble", e);
            prop_assert_eq!(step.0, before, "inserted {:?} changed the fold", e);
        } else {
            kept.push(*step);
        }
        before = step.0;
    }
    prop_assert_eq!(kept, want);
    Ok(())
}

proptest! {
    /// From 5b3b0ac50 (#1494): a sub-agent's chunk belongs to the sub-agent, not the main
    /// reply. Inserted anywhere, with any role and content, it opens no bubble, leaves the
    /// fold as it was, and every other record folds exactly as before. Before the fix, a
    /// background sub-agent's text split or opened the main reply's bubbles.
    #[test]
    fn a_subagent_chunk_never_changes_the_fold(
        base in proptest::collection::vec(event(), 0..16),
        extra in proptest::collection::vec((any::<usize>(), subagent_chunk()), 0..6),
    ) {
        check(&base, &extra)?;
    }

    /// The same for every transparent record: a null-content chunk, a `tool_call_update`, a
    /// plan update and an `interrupted` completion, which a resumed stream continues past.
    #[test]
    fn a_transparent_record_never_changes_the_fold(
        base in proptest::collection::vec(event(), 0..16),
        extra in proptest::collection::vec((any::<usize>(), transparent()), 0..6),
    ) {
        check(&base, &extra)?;
    }
}

/// A chunk with an empty `parentToolCallId` is the main reply's, not a sub-agent's: it opens
/// a bubble like any other text chunk.
#[test]
fn an_empty_parent_id_is_not_a_subagents() {
    for role in [None, Some("agent"), Some("thought")] {
        let mut payload =
            json!({ "content": { "type": "text", "text": "hi" }, "parentToolCallId": "" });
        if let Some(role) = role {
            payload["role"] = json!(role);
        }
        let (state, opens) = fold_step(FoldState::default(), "message_chunk", &payload);
        assert!(opens, "{payload}");
        assert!(state.open_role.is_some(), "{payload}");
    }
}
