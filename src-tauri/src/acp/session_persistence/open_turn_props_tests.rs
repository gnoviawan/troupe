//! Exhaustive check of the open-turn rule, from 7f4b1ea2a (#933) (#3012, P1.4e).
//!
//! The rule depends only on the order of a few record kinds, so every log of up to five
//! records over the alphabet below is checked against an oracle written from the rule as
//! stated, not from the fold that implements it.

use serde_json::{json, Value};

use super::{last_unmatched_user_prompt, PersistedEventRecord, SESSION_SCHEMA_VERSION};

/// One record kind and its `turnId` (`None`: the key is absent).
#[derive(Clone, Copy, Debug)]
enum Event {
    Prompt(Option<TurnId>),
    Complete(Option<TurnId>),
    AgentSwitch,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TurnId {
    A,
    B,
    Null,
    Empty,
}

impl TurnId {
    fn value(self) -> Value {
        match self {
            TurnId::A => json!("a"),
            TurnId::B => json!("b"),
            TurnId::Null => Value::Null,
            TurnId::Empty => json!(""),
        }
    }

    /// The id a prompt is known by: a non-empty string, else none (an unnameable turn).
    fn name(self) -> Option<Value> {
        matches!(self, TurnId::A | TurnId::B).then(|| self.value())
    }
}

const ALPHABET: [Event; 11] = [
    Event::Prompt(Some(TurnId::A)),
    Event::Prompt(Some(TurnId::B)),
    Event::Prompt(Some(TurnId::Null)),
    Event::Prompt(Some(TurnId::Empty)),
    Event::Prompt(None),
    Event::Complete(Some(TurnId::A)),
    Event::Complete(Some(TurnId::B)),
    Event::Complete(Some(TurnId::Null)),
    Event::Complete(None),
    Event::AgentSwitch,
    Event::Other,
];

fn record(seq: u64, event: Event) -> PersistedEventRecord {
    let (type_, turn_id) = match event {
        Event::Prompt(id) => ("user_prompt", id),
        Event::Complete(id) => ("prompt_complete", id),
        Event::AgentSwitch => ("agent_switch", None),
        Event::Other => ("message_chunk", None),
    };
    let payload = match turn_id {
        Some(id) => json!({ "turnId": id.value() }),
        None => json!({}),
    };
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "sess-turn".to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: seq,
        payload,
    }
}

/// The rule as stated: only the last prompt can be open (a later prompt supersedes it).
/// It is closed by a later agent switch, or by a later completion that names it, or by any
/// later completion when it has no name. Its reported id is its name, or none.
fn expected(events: &[Event]) -> Option<Option<Value>> {
    let last = events.iter().rposition(|e| matches!(e, Event::Prompt(_)))?;
    let Event::Prompt(id) = events[last] else {
        unreachable!()
    };
    let name = id.and_then(TurnId::name);
    let closed = events[last + 1..].iter().any(|later| match later {
        Event::AgentSwitch => true,
        Event::Complete(done) => match &name {
            None => true,
            Some(name) => done.map(TurnId::value).as_ref() == Some(name),
        },
        _ => false,
    });
    (!closed).then_some(name)
}

#[test]
fn only_the_last_prompt_can_be_open_in_every_log_of_up_to_five_records() {
    let mut logs: Vec<Vec<Event>> = vec![Vec::new()];
    let mut frontier: Vec<Vec<Event>> = vec![Vec::new()];
    for _ in 0..5 {
        frontier = frontier
            .iter()
            .flat_map(|log| {
                ALPHABET.iter().map(move |e| {
                    let mut next = log.clone();
                    next.push(*e);
                    next
                })
            })
            .collect();
        logs.extend(frontier.iter().cloned());
    }
    assert_eq!(logs.len(), 1 + 11 + 121 + 1_331 + 14_641 + 161_051);
    let mut failures = Vec::new();
    for events in &logs {
        let records: Vec<PersistedEventRecord> = events
            .iter()
            .enumerate()
            .map(|(i, e)| record(i as u64 + 1, *e))
            .collect();
        let got = last_unmatched_user_prompt(&records).map(|id| id.cloned());
        let want = expected(events);
        if got != want && failures.len() < 5 {
            failures.push(format!("{events:?}: got {got:?}, want {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "first mismatches:\n{}",
        failures.join("\n")
    );
}
