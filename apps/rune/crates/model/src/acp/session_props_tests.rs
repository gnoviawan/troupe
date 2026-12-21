//! Property tests for which background sub-agents a chat counts as running, from 887bed08f
//! (#2205, #2249) (#3012, P1.2n).

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, Value, json};

use super::{Boundary, running_background};
use crate::acp::types::Object;

#[derive(Clone, Debug)]
struct Call {
    record: Option<Record>,
    status: &'static str,
    restored: bool,
    seq: Option<u8>,
}

#[derive(Clone, Debug)]
struct Record {
    background: Option<bool>,
    activity: Option<&'static str>,
    live_progress: Option<bool>,
}

fn call() -> impl Strategy<Value = Call> {
    let record = (
        proptest::option::of(any::<bool>()),
        proptest::option::of(select(
            &["idle", "unknown", "running", "requires_action", "done"][..],
        )),
        proptest::option::of(any::<bool>()),
    )
        .prop_map(|(background, activity, live_progress)| Record {
            background,
            activity,
            live_progress,
        });
    (
        proptest::option::of(record),
        select(&["completed", "in_progress", "failed"][..]),
        any::<bool>(),
        proptest::option::of(0u8..6),
    )
        .prop_map(|(record, status, restored, seq)| Call {
            record,
            status,
            restored,
            seq,
        })
}

fn object(i: usize, c: &Call) -> Object {
    let mut o = Map::new();
    o.insert("toolCallId".into(), json!(format!("c{i}")));
    o.insert("status".into(), json!(c.status));
    if c.restored {
        o.insert("restoredSummary".into(), json!("summary"));
    }
    if let Some(seq) = c.seq {
        o.insert("seq".into(), json!(seq));
    }
    if let Some(r) = &c.record {
        let mut s = Map::new();
        if let Some(b) = r.background {
            s.insert("background".into(), json!(b));
        }
        if let Some(a) = r.activity {
            s.insert("activity".into(), json!(a));
        }
        if let Some(lp) = r.live_progress {
            s.insert("caps".into(), json!({ "liveProgress": lp }));
        }
        o.insert("subagent".into(), Value::Object(s));
    }
    o
}

/// A call is in the latest turn when it comes after the last user message: by `seq` when
/// both have one, and always when there is no user message.
fn latest(c: &Call, boundary: Option<u8>) -> bool {
    match (c.seq, boundary) {
        (_, None) => true,
        (Some(call), Some(user)) => call > user,
        (None, Some(_)) => false,
    }
}

proptest! {
    /// From 887bed08f (#2249): a sub-agent counts as running only while its chat's agent is
    /// live. A chat whose agent is gone (held `closed` or `error`) runs none, whatever its
    /// tool-call log still says.
    #[test]
    fn a_dead_agent_runs_no_subagents(calls in proptest::collection::vec(call(), 0..8), user in proptest::option::of(0u8..6)) {
        let calls: Vec<Object> = calls.iter().enumerate().map(|(i, c)| object(i, c)).collect();
        let boundary = user.map(|seq| Boundary { seq: Some(f64::from(seq)), timestamp: None });
        prop_assert!(running_background(&calls, boundary.as_ref(), false).is_empty());
    }

    /// With a live agent, the running ones are exactly the sub-agent calls, in log order, that
    /// were not restored from a summary, are not `idle` or `unknown`, and either report live
    /// progress (as a background or active launch) or are a background launch completed in the
    /// latest turn.
    #[test]
    fn a_live_agent_runs_exactly_its_unfinished_subagents(calls in proptest::collection::vec(call(), 0..8), user in proptest::option::of(0u8..6)) {
        let objects: Vec<Object> = calls.iter().enumerate().map(|(i, c)| object(i, c)).collect();
        let boundary = user.map(|seq| Boundary { seq: Some(f64::from(seq)), timestamp: None });
        let want: Vec<String> = calls
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                let Some(r) = &c.record else { return false };
                if c.restored || matches!(r.activity, Some("idle" | "unknown")) {
                    return false;
                }
                let background = r.background == Some(true);
                let active = matches!(r.activity, Some("running" | "requires_action"));
                let progress = r.live_progress == Some(true);
                (progress && (background || active)) || (background && c.status == "completed" && latest(c, user))
            })
            .map(|(i, _)| format!("c{i}"))
            .collect();
        prop_assert_eq!(running_background(&objects, boundary.as_ref(), true), want);
    }
}
