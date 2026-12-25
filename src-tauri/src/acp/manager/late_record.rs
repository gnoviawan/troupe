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
use crate::acp::session_persistence::{
    PersistedSessionStatus, SessionPersistence, SessionPersistenceError,
};
use crate::logging::redact_session_id;
use crate::web::sink::{record_host_event, HostRecordError, HostRecordFanout};
use crate::web::EventSink;

struct LateRecord {
    session_id: String,
    /// The log it is for: a chat deleted and imported again under the same id
    /// has another one.
    log_epoch: Option<String>,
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

impl Waiting {
    fn push(&mut self, record: LateRecord) {
        *self
            .of_session
            .entry(record.session_id.clone())
            .or_default() += 1;
        self.records.push_back(record);
    }

    fn written(&mut self, session_id: &str) {
        if let Some(count) = self.of_session.get_mut(session_id) {
            *count -= 1;
            if *count == 0 {
                self.of_session.remove(session_id);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct LateRecords {
    /// Also held while a record goes to its log directly, so no writer for an
    /// earlier one can come or go between the look at the queue and the write.
    waiting: Mutex<Waiting>,
    /// Held while the queue is written, so its order is the log's.
    turn: tokio::sync::Mutex<()>,
}

impl LateRecords {
    /// Write the waiting records, those that arrive meanwhile included.
    async fn write_all(&self, sinks: &[Arc<dyn EventSink>], persistence: &SessionPersistence) {
        let _turn = self.turn.lock().await;
        loop {
            let next = self.waiting.lock().records.pop_front();
            let Some(record) = next else {
                return;
            };
            let session_id = record.session_id.clone();
            write(record, sinks, persistence).await;
            self.waiting.lock().written(&session_id);
        }
    }
}

async fn write(record: LateRecord, sinks: &[Arc<dyn EventSink>], persistence: &SessionPersistence) {
    let LateRecord {
        session_id,
        log_epoch,
        type_,
        payload,
    } = record;
    let Ok(before) = persistence.metadata(&session_id) else {
        log::info!("[acp] dropped {type_} of a deleted session");
        return;
    };
    if before.log_epoch != log_epoch {
        log::info!("[acp] dropped {type_} of a session whose log was replaced");
        return;
    }
    let status = match before.status {
        PersistedSessionStatus::Active => PersistedSessionStatus::Closed,
        ended => ended,
    };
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
            persistence
                .release_claim_as(&session_id, None, claim, status)
                .await;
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
        let mut waiting = self.late_records.waiting.lock();
        // An earlier record of the session is not in its log yet: the writer
        // it got may take records already, or be closing again. This one waits
        // behind it, and whoever writes that one writes this one too.
        if waiting.of_session.contains_key(session_id) {
            let epoch = self
                .persistence
                .as_ref()
                .and_then(|p| p.log_epoch(session_id));
            if let Some(record) = late_record(session_id, epoch, type_, payload) {
                waiting.push(record);
                return;
            }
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
        let saved = self
            .persistence
            .clone()
            .filter(|persistence| no_writer && persistence.metadata(session_id).is_ok());
        let epoch = saved.as_ref().and_then(|p| p.log_epoch(session_id));
        if let (Some(persistence), Ok(runtime), Some(record)) = (
            saved,
            tokio::runtime::Handle::try_current(),
            late_record(session_id, epoch, type_, payload),
        ) {
            waiting.push(record);
            let (records, sinks) = (Arc::clone(&self.late_records), self.sinks.clone());
            runtime.spawn(async move { records.write_all(&sinks, &persistence).await });
            return;
        }
        drop(waiting);
        deliver_live_only(&self.sinks, session_id, type_, payload, &error.to_string());
    }
}

fn late_record<P: serde::Serialize>(
    session_id: &str,
    log_epoch: Option<String>,
    type_: &'static str,
    payload: &P,
) -> Option<LateRecord> {
    Some(LateRecord {
        session_id: session_id.to_string(),
        log_epoch,
        type_,
        payload: serde_json::to_value(payload).ok()?,
    })
}

#[cfg(test)]
#[path = "late_record_tests.rs"]
mod tests;
