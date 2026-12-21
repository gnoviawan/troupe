//! Model-based property for paging older messages (#3012, P1.3i), from e985e0f46 (#2279): once
//! a page shows nothing before the window's head, the chat is at its oldest message and a
//! scroll-up at that head reads nothing more, even as new rows stream in. It used to read the
//! host's payload again on every scroll-up.
//!
//! The host holds rows `r0..` with host seqs; the window shows a suffix of them. Random
//! scroll-ups (asking for 1 to 3 rows), answers with the host's whole payload, and streamed
//! rows run through the store. The model knows which row the window starts at and whether a
//! page found nothing before it.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::types::ChatMessage;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(state, event, &mut env)
}

fn row(n: usize) -> Value {
    json!({ "id": format!("r{n}"), "role": "agent", "blocks": [{ "type": "text", "text": format!("row {n}") }], "streaming": false, "timestamp": 1, "hostSeq": n })
}

/// A store whose window shows the host's rows from `start` to `len`.
fn store(start: usize, len: usize) -> State {
    let window: Vec<Value> = (start..len).map(row).collect();
    serde_json::from_value(json!({
        "sessions": {}, "messages": { "s1": window }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state")
}

/// The host's whole payload for rows `0..len`.
fn payload(len: usize) -> Value {
    let messages: Vec<Value> = (0..len)
        .map(|n| {
            let mut message = row(n);
            message["seq"] = json!(n);
            message
        })
        .collect();
    json!({ "messages": messages, "toolCalls": [], "metadata": { "lastSeq": len.saturating_sub(1) } })
}

fn ids(state: &State) -> Vec<String> {
    state
        .messages
        .get("s1")
        .map(|list| list.iter().map(|m| m.id.clone()).collect())
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// The reader scrolls up, asking for this many rows.
    ScrollUp(usize),
    /// The read in flight answers with the host's whole payload.
    Answer,
    /// A new row streams in at the end of the window (and the host stores it).
    Stream,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![3 => (1..=3usize).prop_map(Step::ScrollUp), 3 => Just(Step::Answer), 1 => Just(Step::Stream)]
}

proptest! {
    /// After every step: a scroll-up reads only when no read is in flight and the window's
    /// head is not known to be the oldest; an answer prepends the asked-for rows before the
    /// head, or, with none left, marks the head as the oldest; and once the head is the host's
    /// first row and a page has said so, no scroll-up reads again, streamed rows or not.
    #[test]
    fn scrolling_up_reads_until_the_oldest_row_and_then_stops(
        start in 0..8usize,
        steps in proptest::collection::vec(step_strategy(), 1..30),
    ) {
        let mut len = start + 2;
        let mut state = store(start, len);
        let mut first = start;
        let mut at_oldest = false;
        let mut in_flight: Option<(Effect, usize)> = None;
        for (n, step) in steps.iter().enumerate() {
            match *step {
                Step::ScrollUp(count) => {
                    let read = apply(&mut state, Event::LoadOlderMessages("s1".into(), count))
                        .into_iter()
                        .find(|e| matches!(e, Effect::ReadSessionPayload { .. }));
                    let expected = in_flight.is_none() && !at_oldest;
                    prop_assert_eq!(read.is_some(), expected, "scroll-up reads, step {} of {:?}", n, steps);
                    if let Some(read) = read {
                        in_flight = Some((read, count));
                    }
                }
                Step::Answer => {
                    let Some((read, count)) = in_flight.take() else { continue };
                    let fx = apply(&mut state, Event::SessionPayloadRead(read, Ok(Some(payload(len)))));
                    prop_assert!(!fx.iter().any(|e| matches!(e, Effect::ReadSessionPayload { .. } | Effect::ReloadSessionPayload { .. })), "no further read, step {} of {:?}", n, steps);
                    if first == 0 {
                        at_oldest = true;
                    } else {
                        first = first.saturating_sub(count);
                    }
                }
                Step::Stream => {
                    let streamed: ChatMessage = serde_json::from_value(row(len)).expect("a row");
                    state.messages.get_mut("s1").expect("the chat").push(streamed);
                    len += 1;
                }
            }
            let expected: Vec<String> = (first..len).map(|n| format!("r{n}")).collect();
            prop_assert_eq!(ids(&state), expected, "the window, step {} of {:?}", n, steps);
            prop_assert_eq!(state.book.at_oldest.get("s1").map(String::as_str), at_oldest.then_some("r0"), "step {} of {:?}", n, steps);
        }
        // Scrolling up and answering reaches the host's first row and then stops.
        for _ in 0..(first + 2) {
            if let Some(read) = apply(&mut state, Event::LoadOlderMessages("s1".into(), 3)).into_iter().find(|e| matches!(e, Effect::ReadSessionPayload { .. })).or_else(|| in_flight.take().map(|(r, _)| r)) {
                apply(&mut state, Event::SessionPayloadRead(read, Ok(Some(payload(len)))));
            }
        }
        let head = ids(&state).first().cloned();
        prop_assert_eq!(head.as_deref(), Some("r0"));
        prop_assert_eq!(state.book.at_oldest.get("s1").map(String::as_str), Some("r0"));
        let again = apply(&mut state, Event::LoadOlderMessages("s1".into(), 3));
        prop_assert!(!again.iter().any(|e| matches!(e, Effect::ReadSessionPayload { .. })), "no read at the oldest row");
    }
}
