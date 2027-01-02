//! The driver's side of native subagent requests that outlive their chat's
//! turn (`session::child_requests`).

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ElicitationScope, StopReason};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::acp::config::AgentId;
use crate::acp::events;
use crate::acp::session::child_requests::{
    flush_child_requests, publish_child_request, ChildRequestKind, EndedTurn, CHILD_REQUEST_KEY,
};
use crate::acp::session::{DriverState, TurnEnd};
use crate::web::EventSink;

/// A parked request that belongs to a native child.
pub(super) struct Owned {
    id: String,
    child: String,
}

/// The session an elicitation names, when it names one.
pub(super) fn asker(scope: &ElicitationScope) -> Option<String> {
    match scope {
        ElicitationScope::Session(session) => Some(session.session_id.0.to_string()),
        _ => None,
    }
}

/// Announce the ends of this connection's child requests until the handle
/// drops.
pub(super) fn watch(
    state: &Mutex<DriverState>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
) -> tokio_util::task::AbortOnDropHandle<()> {
    let outbox = state
        .lock()
        .announce_child_requests(sinks.to_vec(), agent_id.clone());
    tokio_util::task::AbortOnDropHandle::new(tokio::spawn(outbox.run()))
}

/// Give request `id`, just parked, to the native child that asked.
pub(super) fn own(
    state: &mut DriverState,
    id: &str,
    asker: Option<&str>,
    kind: ChildRequestKind,
) -> Option<Owned> {
    let child = state.own_child_request(id, asker?, kind)?;
    Some(Owned {
        id: id.to_string(),
        child,
    })
}

/// [`events::fan_out`] for a request event, marked when a child owns it.
pub(super) fn fan_out<P: Serialize>(
    state: &Mutex<DriverState>,
    owned: Option<Owned>,
    sinks: &[Arc<dyn EventSink>],
    sid: &str,
    type_: &'static str,
    event: &P,
) {
    let Some(owned) = owned else {
        return events::fan_out(sinks, Some(sid), type_, event);
    };
    let mut payload = match serde_json::to_value(event) {
        Ok(payload) => payload,
        Err(error) => {
            log::error!("[acp] skipping {type_} event: payload failed to serialize: {error}");
            return;
        }
    };
    payload[CHILD_REQUEST_KEY] = Value::String(owned.child);
    let published = publish_child_request(state, &owned.id, || {
        events::fan_out(sinks, Some(sid), type_, &payload);
    });
    if !published {
        log::info!(
            "[acp] subagent request {} ended before it was shown",
            owned.id
        );
    }
}

/// Cancel the requests of children that stopped working.
pub(super) async fn end_stopped(state: &Mutex<DriverState>) {
    let ended = state.lock().end_stopped_child_requests();
    for requests in ended {
        requests.cancel().await;
    }
}

/// The user stopped `child`.
pub(super) async fn end_of(state: &Mutex<DriverState>, child: &str) {
    let ended = state.lock().end_child_requests(child);
    if let Some(requests) = ended {
        requests.cancel().await;
    }
}

/// Judge how turn `number` ended, before its requests are drained.
pub(super) fn ended_turn<E>(
    state: &Mutex<DriverState>,
    session_id: &str,
    number: u64,
    outcome: &Result<StopReason, E>,
) -> EndedTurn {
    state
        .lock()
        .ended_turn(session_id, number, TurnEnd::of(outcome))
}

/// `cancel_permissions` for the end of `turn`.
pub(super) async fn cancel_turn_permissions(
    state: &Mutex<DriverState>,
    session_id: &str,
    turn: EndedTurn,
) {
    let drained = state.lock().drain_turn(session_id, turn);
    flush_child_requests(state);
    drained.cancel().await;
}
