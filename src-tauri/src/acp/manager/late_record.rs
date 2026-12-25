//! Host-authored records (an account switch, a scheduled resume) in a chat's
//! history. A chat whose last agent stopped has no history writer, yet the
//! host may still have news for it: a switch that failed must show when the
//! user opens the chat (#3502). Such a record waits here for a writer the host
//! installs for it and closes again.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;

use super::AcpManager;
use crate::acp::session_persistence::{SessionPersistence, SessionPersistenceError};
use crate::logging::redact_session_id;
use crate::web::sink::{record_host_event, HostRecordError, HostRecordFanout};
use crate::web::EventSink;

struct LateRecord {
    session_id: String,
    type_: &'static str,
    payload: Value,
}

/// The records waiting for a writer, in the order they were made.
#[derive(Default)]
struct Waiting {
    records: VecDeque<LateRecord>,
    /// Per session, how many of its records wait or are being written now.
    of_session: HashMap<String, usize>,
}

#[derive(Default)]
pub(super) struct LateRecords {
    waiting: Mutex<Waiting>,
    /// Held while one record is written, so the queue's order is the log's.
    turn: tokio::sync::Mutex<()>,
}

impl LateRecords {
    fn push(&self, record: LateRecord) {
        let mut waiting = self.waiting.lock();
        *waiting
            .of_session
            .entry(record.session_id.clone())
            .or_default() += 1;
        waiting.records.push_back(record);
    }

    /// Whether an earlier record of the session is not in its log yet. A new
    /// one waits behind it: the writer that record installed may take records
    /// already, or be closing again.
    fn is_behind(&self, session_id: &str) -> bool {
        self.waiting.lock().of_session.contains_key(session_id)
    }

    fn written(&self, session_id: &str) {
        let mut waiting = self.waiting.lock();
        if let Some(count) = waiting.of_session.get_mut(session_id) {
            *count -= 1;
            if *count == 0 {
                waiting.of_session.remove(session_id);
            }
        }
    }

    /// Write the oldest waiting record. Every record starts one such call.
    async fn write_next(&self, sinks: &[Arc<dyn EventSink>], persistence: &SessionPersistence) {
        let _turn = self.turn.lock().await;
        let Some(record) = self.waiting.lock().records.pop_front() else {
            return;
        };
        let LateRecord {
            session_id,
            type_,
            payload,
        } = record;
        let written = match persistence.reopen_writer_for(&session_id, None).await {
            Ok(claim) => {
                let written = record_host_event(
                    sinks,
                    &session_id,
                    type_,
                    &payload,
                    HostRecordFanout::AllSinks,
                );
                // Leaves a writer an agent claimed in the meantime.
                persistence.release_claim(&session_id, None, claim).await;
                written.map(|_| ()).map_err(|error| error.to_string())
            }
            Err(error) => Err(error.to_string()),
        };
        match written {
            Ok(()) => log::info!(
                "[acp] recorded {type_} for session {}, which had no agent",
                redact_session_id(&session_id)
            ),
            Err(error) => deliver_live_only(sinks, &session_id, type_, &payload, &error),
        }
        self.written(&session_id);
    }
}

fn deliver_live_only<P: serde::Serialize>(
    sinks: &[Arc<dyn EventSink>],
    session_id: &str,
    type_: &'static str,
    payload: &P,
    error: &str,
) {
    log::warn!(
        "[acp] {type_} for session {} not recorded ({error}); delivered live only",
        redact_session_id(session_id)
    );
    crate::acp::events::fan_out(sinks, Some(session_id), type_, payload);
}

impl AcpManager {
    /// Record a host-authored event in the session's log and deliver it to
    /// every sink. A saved session with no writer gets one for the record; a
    /// session that cannot take the record still gets it live.
    pub fn record_session_event<P: serde::Serialize>(
        &self,
        session_id: &str,
        type_: &'static str,
        payload: &P,
    ) {
        if self.late_records.is_behind(session_id) && self.record_late(session_id, type_, payload) {
            return;
        }
        let error = match record_host_event(
            &self.sinks,
            session_id,
            type_,
            payload,
            HostRecordFanout::AllSinks,
        ) {
            Ok(_) => return,
            Err(error) => error,
        };
        // Only a missing writer kept it out of the log: it waits for one.
        let no_writer = matches!(
            error,
            HostRecordError::Persistence(SessionPersistenceError::SessionNotFound)
        );
        if no_writer && self.record_late(session_id, type_, payload) {
            return;
        }
        deliver_live_only(&self.sinks, session_id, type_, payload, &error.to_string());
    }

    /// Queue the record of a saved session. Returns whether it was queued.
    fn record_late<P: serde::Serialize>(
        &self,
        session_id: &str,
        type_: &'static str,
        payload: &P,
    ) -> bool {
        let Some(persistence) = self
            .persistence
            .clone()
            .filter(|persistence| persistence.metadata(session_id).is_ok())
        else {
            return false;
        };
        let (Ok(runtime), Ok(payload)) = (
            tokio::runtime::Handle::try_current(),
            serde_json::to_value(payload),
        ) else {
            return false;
        };
        let records = Arc::clone(&self.late_records);
        records.push(LateRecord {
            session_id: session_id.to_string(),
            type_,
            payload,
        });
        let sinks = self.sinks.clone();
        runtime.spawn(async move { records.write_next(&sinks, &persistence).await });
        true
    }
}

#[cfg(test)]
#[path = "late_record_tests.rs"]
mod tests;
