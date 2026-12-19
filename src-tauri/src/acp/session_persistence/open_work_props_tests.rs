//! Property tests for the host-start reconcile of open work, from 887bed08f (#2205, #2249)
//! (#3012, P1.4g).
//!
//! The fold reads a session's tool-call log and returns the `tool_call_update` ends that
//! close what a dead host left open. These properties check it against a plain model of the
//! log, check that its ends close everything, and check the checkpoint that lets a later
//! launch read only the part of the log past a verdict with nothing open.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Value};

use super::{Line, OpenWorkFold};

const SESSION: &str = "session-1";
const NOW: u64 = 1_700_000_000_000;

#[derive(Clone, Debug)]
struct Event {
    other_session: bool,
    created: bool,
    id: &'static str,
    status: Option<&'static str>,
    /// The sub-agent record the line carries: its activity and end reason.
    record: Option<(&'static str, Option<&'static str>)>,
}

fn event() -> impl Strategy<Value = Event> {
    (
        prop::bool::weighted(0.1),
        any::<bool>(),
        select(&["c0", "c1", "c2", "c3", ""][..]),
        proptest::option::of(select(
            &["pending", "in_progress", "completed", "failed"][..],
        )),
        proptest::option::of((
            select(&["running", "requires_action", "unknown", "idle"][..]),
            proptest::option::of(select(&["completed", "failed", "cancelled"][..])),
        )),
    )
        .prop_map(|(other_session, created, id, status, record)| Event {
            other_session,
            created,
            id,
            status,
            record,
        })
}

/// A log line. The host writes the session's agent on every line it records (or on none),
/// so `agent` is one choice per run.
fn line_value(e: &Event, agent: Option<&str>) -> Value {
    let mut tool = json!({ "toolCallId": e.id });
    if let Some(status) = e.status {
        tool["status"] = json!(status);
    }
    if let Some((activity, end)) = e.record {
        let mut record = json!({ "id": format!("sub-{}", e.id), "activity": activity });
        if let Some(reason) = end {
            record["end"] = json!({ "reason": reason });
        }
        tool["_meta"] = json!({ "termul/subagent": record });
    }
    let (kind, key) = if e.created {
        ("tool_call", "toolCall")
    } else {
        ("tool_call_update", "update")
    };
    let mut payload = json!({ key: tool });
    if let Some(agent) = agent {
        payload["agentId"] = json!(agent);
    }
    json!({
        "sessionId": if e.other_session { "session-2" } else { SESSION },
        "type": kind,
        "payload": payload,
    })
}

fn fold(lines: &[Value]) -> OpenWorkFold {
    let mut fold = OpenWorkFold::default();
    for line in lines {
        let parsed: Line = serde_json::from_value(line.clone()).expect("a log line");
        fold.apply(SESSION, parsed);
    }
    fold
}

/// The ends as `(toolCallId, ends a sub-agent, status)`.
fn summary(ends: &[(Value, bool)]) -> Vec<(String, bool, String)> {
    ends.iter()
        .map(|(payload, subagent)| {
            let update = &payload["update"];
            (
                update["toolCallId"].as_str().unwrap_or_default().to_owned(),
                *subagent,
                update["status"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// Which calls the plain model says a dead host left open: the last status is not terminal
/// (a new call without one is open), or the newest record is still active.
fn model_open(events: &[Event]) -> BTreeSet<(String, bool)> {
    let mut open: std::collections::BTreeMap<&str, (bool, Option<&str>)> =
        std::collections::BTreeMap::new();
    for e in events
        .iter()
        .filter(|e| !e.other_session && !e.id.is_empty())
    {
        let call = open.entry(e.id).or_insert((false, None));
        match e.status {
            Some("completed" | "failed") => call.0 = false,
            Some(_) => call.0 = true,
            None if e.created => call.0 = true,
            None => {}
        }
        if let Some((activity, _)) = e.record {
            call.1 = Some(activity);
        }
    }
    open.into_iter()
        .filter_map(|(id, (is_open, activity))| {
            let active = matches!(activity, Some("running" | "requires_action" | "unknown"));
            (is_open || active).then(|| (id.to_owned(), active))
        })
        .collect()
}

proptest! {
    /// From 887bed08f (#2205): exactly the calls a dead host left open end, each once: a call
    /// whose last status is not terminal, or whose newest sub-agent record is still active.
    /// Another session's lines and calls without an id are ignored. Each end names the
    /// session's agent, and an ended record is idle with an `unexplained` end.
    #[test]
    fn exactly_the_open_work_ends(events in proptest::collection::vec(event(), 0..24),
        agent in proptest::option::of(select(&["agent-a", "agent-b"][..]))) {
        let lines: Vec<Value> = events.iter().map(|e| line_value(e, agent)).collect();
        let ends = fold(&lines).ends(SESSION, NOW);
        let got: BTreeSet<(String, bool)> = summary(&ends).into_iter().map(|(id, sub, _)| (id, sub)).collect();
        prop_assert_eq!(got.len(), ends.len(), "a call ended twice: {:?}", summary(&ends));
        prop_assert_eq!(got, model_open(&events));
        for (payload, subagent) in &ends {
            prop_assert_eq!(payload["sessionId"].as_str(), Some(SESSION));
            prop_assert_eq!(payload["agentId"].as_str(), agent);
            if *subagent {
                let record = &payload["update"]["_meta"]["termul/subagent"];
                prop_assert_eq!(record["activity"].as_str(), Some("idle"));
                prop_assert_eq!(record["end"]["reason"].as_str(), Some("unexplained"));
                prop_assert_eq!(record["endedAt"].as_u64(), Some(NOW));
            }
        }
    }

    /// The ends close what they end: with them appended to the log, as the reconcile appends
    /// them, the next launch finds nothing open and appends nothing.
    #[test]
    fn the_ends_leave_nothing_open(events in proptest::collection::vec(event(), 0..24),
        agent in proptest::option::of(select(&["agent-a", "agent-b"][..]))) {
        let mut lines: Vec<Value> = events.iter().map(|e| line_value(e, agent)).collect();
        let ends = fold(&lines).ends(SESSION, NOW);
        lines.extend(ends.into_iter().map(|(payload, _)| {
            json!({ "sessionId": SESSION, "type": "tool_call_update", "payload": payload })
        }));
        prop_assert_eq!(summary(&fold(&lines).ends(SESSION, NOW)), Vec::<(String, bool, String)>::new());
    }

    /// The checkpoint: when the log up to some line leaves nothing open, a later launch that
    /// reads only the lines after it ends the same calls as one that reads the whole log.
    #[test]
    fn reading_past_a_clean_checkpoint_ends_the_same_calls(
        events in proptest::collection::vec(event(), 0..24),
        agent in proptest::option::of(select(&["agent-a", "agent-b"][..])),
        cut in any::<prop::sample::Index>(),
    ) {
        let lines: Vec<Value> = events.iter().map(|e| line_value(e, agent)).collect();
        let cut = cut.index(lines.len() + 1);
        prop_assume!(fold(&lines[..cut]).ends(SESSION, NOW).is_empty());
        let whole: BTreeSet<(String, bool)> = summary(&fold(&lines).ends(SESSION, NOW)).into_iter().map(|(i, s, _)| (i, s)).collect();
        let tail: BTreeSet<(String, bool)> = summary(&fold(&lines[cut..]).ends(SESSION, NOW)).into_iter().map(|(i, s, _)| (i, s)).collect();
        prop_assert_eq!(whole, tail);
    }
}
