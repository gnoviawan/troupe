//! Host-authored records (an account switch, a scheduled resume) in a chat's
//! history. A chat whose last agent stopped has no history writer, yet the
//! host may still have news for it: a switch that failed must show when the
//! user opens the chat (#3502). Such a record waits here for a writer the host
//! installs for it and closes again.

use std::collections::VecDeque;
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
pub(super) struct LateRecords {
    queue: Mutex<VecDeque<LateRecord>>,
    /// Held while one record is written, so the queue's order is the log's.
    turn: tokio::sync::Mutex<()>,
}

impl LateRecords {
    /// Write the oldest waiting record. Every record starts one such call.
    async fn write_next(&self, sinks: &[Arc<dyn EventSink>], persistence: &SessionPersistence) {
        let _turn = self.turn.lock().await;
        let Some(record) = self.queue.lock().pop_front() else {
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
        if self.record_late(session_id, type_, payload, &error) {
            return;
        }
        deliver_live_only(&self.sinks, session_id, type_, payload, &error.to_string());
    }

    /// Queue the record when only a missing writer kept it out of the log.
    fn record_late<P: serde::Serialize>(
        &self,
        session_id: &str,
        type_: &'static str,
        payload: &P,
        error: &HostRecordError,
    ) -> bool {
        if !matches!(
            error,
            HostRecordError::Persistence(SessionPersistenceError::SessionNotFound)
        ) {
            return false;
        }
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
        records.queue.lock().push_back(LateRecord {
            session_id: session_id.to_string(),
            type_,
            payload,
        });
        let sinks = self.sinks.clone();
        runtime.spawn(async move { records.write_next(&sinks, &persistence).await });
        true
    }
}
