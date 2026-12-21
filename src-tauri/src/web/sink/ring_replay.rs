//! Cursor replay served from the in-memory ring.
//!
//! A reconnecting client usually misses only the last few events, and the
//! ring still holds them. Reading the durable log for those cost a full JSONL
//! parse per subscribe (5-7 s on a 100 MB session), which kept relay clients
//! in a reconnect loop. When the ring holds every seq from `cursor + 1`
//! through the frontier, the replay comes from the ring and the disk is not
//! touched.
//!
//! The writer barrier the durable path needs (`flush_session` before the
//! read) exists so that a seq not yet on disk is still found in the ring.
//! Here every seq in range is already in the ring, read under the same
//! `sessions` lock registration takes, so no barrier is needed: an event
//! published after this check lands after registration and arrives live.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

use crate::web::ws::SequencedEvent;

use super::fanout::Gaps;
use super::session_log::SessionState;
use super::{ClientId, EventStream, LogHead, ReplayResult, StreamItem, WsRelaySink};

/// What a subscribe answers: the client id, its stream, the replay outcome
/// and the log head on success.
pub(super) type Subscribed = (ClientId, EventStream, ReplayResult, Option<LogHead>);

/// The ring's events after `cursor` when they cover every seq from
/// `cursor + 1` through the ring's frontier, else `None`. An empty ring, a
/// cursor older than the ring's oldest event, or a seq the ring never held
/// (one the writer's seq authority allocated) all need the durable read.
pub(super) fn ring_covering(
    state: &SessionState,
    cursor: u64,
) -> Option<BTreeMap<u64, SequencedEvent>> {
    let start = cursor.checked_add(1)?;
    if state.events.is_empty() || start < state.base_seq {
        return None;
    }
    // Check coverage on the seqs alone: this runs under the global
    // `sessions` lock, so a ring that cannot serve the cursor must not clone
    // its events first.
    let held: HashSet<u64> = state
        .events
        .iter()
        .map(|event| event.seq)
        .filter(|seq| *seq > cursor)
        .collect();
    if !(start..=state.last_seq).all(|seq| held.contains(&seq)) {
        return None;
    }
    Some(
        state
            .events
            .iter()
            .filter(|event| event.seq > cursor)
            .map(|event| (event.seq, event.clone()))
            .collect(),
    )
}

/// Live events a replay never carries: an offer valid only at the moment it
/// was made. A prompt suggestion that arrived while a client was away is
/// stale by the time it reconnects (ACP RFD "Prompt Suggestions": not
/// replayed). The ring keeps the event so its seq still counts toward the
/// coverage check; the replay just skips it, as the durable log already does.
const NOT_REPLAYED: &[&str] = &["prompt_suggestions"];

/// `events` without the [`NOT_REPLAYED`] types.
pub(super) fn without_offers(
    events: BTreeMap<u64, SequencedEvent>,
) -> BTreeMap<u64, SequencedEvent> {
    events
        .into_iter()
        .filter(|(_, event)| !NOT_REPLAYED.contains(&event.type_.as_str()))
        .collect()
}

/// Turn ids of the `prompt_complete` records among `events`, for the
/// completed-turn watermark `claim_turn` checks.
pub(super) fn completed_turn_ids<'a>(
    events: impl IntoIterator<Item = (&'a str, &'a Value)>,
) -> Vec<String> {
    events
        .into_iter()
        .filter(|(type_, _)| *type_ == "prompt_complete")
        .filter_map(|(_, payload)| payload.get("turnId").and_then(Value::as_str))
        .filter(|turn_id| !turn_id.is_empty())
        .map(str::to_string)
        .collect()
}

impl WsRelaySink {
    /// Serve a cursor subscribe from the ring when it covers the cursor (see
    /// the module docs). `None` means the durable path must run. The caller
    /// holds the session's replay gate.
    pub(super) fn subscribe_from_ring(
        &self,
        sid: &str,
        cursor: u64,
        log_epoch: Option<&str>,
        client_id: ClientId,
        gaps: &Gaps,
        closing: &CancellationToken,
    ) -> Option<Subscribed> {
        let mut sessions = self.sessions.lock();
        let by_seq = ring_covering(sessions.get(sid)?, cursor)?;
        // Same lazy watermark restore the durable path does from its
        // records. Every ring event was published by this process, so its
        // completions are normally recorded already; this keeps the two
        // paths equivalent.
        let turn_ids = completed_turn_ids(
            by_seq
                .values()
                .map(|event| (event.type_.as_str(), &event.payload)),
        );
        let replayed = by_seq.len();
        let subscribed = self.register_cursor_replay(
            &mut sessions,
            sid,
            cursor,
            log_epoch,
            by_seq,
            client_id,
            gaps,
            closing,
        );
        drop(sessions);
        if !turn_ids.is_empty() {
            self.turn_watermark.restore_completed(sid, turn_ids);
        }
        debug!(
            "[ws] subscribe cursor {cursor} of session {} served {replayed} events from the ring",
            crate::logging::redact_session_id(sid)
        );
        Some(subscribed)
    }

    /// Validate the cursor against the log head and register the client
    /// with its replay, under the held `sessions` lock (so each event lands
    /// once: in the replay or live).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn register_cursor_replay(
        &self,
        sessions: &mut HashMap<String, SessionState>,
        sid: &str,
        cursor: u64,
        log_epoch: Option<&str>,
        by_seq: BTreeMap<u64, SequencedEvent>,
        client_id: ClientId,
        gaps: &Gaps,
        closing: &CancellationToken,
    ) -> Subscribed {
        let no_stream = || {
            let (_tx, rx) = mpsc::channel::<StreamItem>(1);
            EventStream::new(Vec::new(), rx, Gaps::default())
        };
        // Re-validate under the held `sessions` lock: the session may have
        // been forgotten while a durable replay was in flight.
        if !self.session_known_locked(sessions, sid) {
            return (client_id, no_stream(), ReplayResult::NotFound, None);
        }
        let head = self.session_head_locked(sessions, sid);
        if log_epoch.is_some_and(|epoch| epoch != head.log_epoch) || cursor > head.head_seq {
            info!(
                "[ws] subscribe cursor {cursor} does not belong to the log of session {} \
                 (head {})",
                crate::logging::redact_session_id(sid),
                head.head_seq
            );
            return (client_id, no_stream(), ReplayResult::Stale, None);
        }
        // The replay drains through the connection queue at the peer's
        // pace while live events keep arriving: room for what a long replay
        // can overlap, so a healthy phone catching up is not closed and
        // then replayed again forever. Bounded by the log capacity.
        let by_seq = without_offers(by_seq);
        let (tx, rx) = mpsc::channel::<StreamItem>(
            self.client_queue_capacity + by_seq.len().min(self.event_log_capacity),
        );
        self.register(client_id, sid, tx, std::sync::Arc::clone(gaps), closing);
        let count = by_seq.len() as u64;
        let stream = EventStream::new(
            by_seq.into_values().collect(),
            rx,
            std::sync::Arc::clone(gaps),
        );
        (client_id, stream, ReplayResult::Ok(count), Some(head))
    }
}
