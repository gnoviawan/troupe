//! Reads what `WsEventType` cannot hold: a host newer than this client sends event types it does
//! not know, alone and inside a snapshot.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use troupe_protocol::ws::{SessionSnapshotEvent, WsEvent, WsEventType};

/// The seq, type and payload of an event whose type `WsEventType` may not have.
pub(super) fn raw_event(value: &Value) -> Option<(u64, String, Value)> {
    let kind = value.get("type")?.as_str()?.to_owned();
    let seq = value.get("seq").and_then(Value::as_u64).unwrap_or(0);
    Some((seq, kind, value.get("payload")?.clone()))
}

/// Raw events by seq: the type and the payload.
pub(super) type RawEvents = BTreeMap<u64, (String, Value)>;

/// A snapshot, and apart from it the events in it whose type this client does not know. The host
/// sends its whole log, and one such event must not cost the chat.
pub(super) fn read_snapshot(mut payload: Value) -> Option<(SessionSnapshotEvent, RawEvents)> {
    let logged = std::mem::replace(payload.get_mut("events")?, Value::Array(Vec::new()));
    let Value::Array(logged) = logged else { return None };
    let mut snapshot: SessionSnapshotEvent = serde_json::from_value(payload).ok()?;
    let mut raw = RawEvents::new();
    for event in logged {
        let known = event.get("type").is_some_and(|kind| WsEventType::deserialize(kind).is_ok());
        if known && let Ok(event) = WsEvent::deserialize(&event) {
            snapshot.events.push(event);
        } else if !known && let Some((seq, kind, payload)) = raw_event(&event) {
            raw.insert(seq, (kind, payload));
        } else {
            log::warn!("[client] left an unreadable event out of the snapshot of {}", snapshot.session_id);
        }
    }
    Some((snapshot, raw))
}
