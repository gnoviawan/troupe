//! What the disk refused. The session writer keeps it and writes it again, in order, so a disk
//! that is full for a while only delays the history of a chat.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use super::*;

/// How long the writer waits for a command before it tries the disk again.
const RETRY_AFTER: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2_000 });

/// How much of one chat waits in memory. A disk that stays full must not take the host's memory
/// too.
const LIMIT_BYTES: usize = if cfg!(test) {
    64 * 1024
} else {
    32 * 1024 * 1024
};

pub(super) struct Unsaved {
    session_id: String,
    pub(super) unhealthy: Arc<Mutex<Option<String>>>,
    /// Oldest first, each with its size. Later records wait behind these, even when the disk would
    /// take them, because the log only accepts rising sequence numbers.
    records: VecDeque<(PersistedEventRecord, usize)>,
    bytes: usize,
    /// A record did not fit into [`LIMIT_BYTES`]. Those after it are lost too until the disk takes
    /// something, so the history gets one gap and not many.
    over_limit: bool,
    /// `metadata.json` lacks a change.
    metadata: bool,
    /// The text that a refusal left in `unhealthy`. Another text there is a failure that writing
    /// again does not heal, such as a failed sync.
    mark: Option<String>,
}

impl Unsaved {
    pub(super) fn new(session_id: String, unhealthy: Arc<Mutex<Option<String>>>) -> Self {
        Self {
            session_id,
            unhealthy,
            records: VecDeque::new(),
            bytes: 0,
            over_limit: false,
            metadata: false,
            mark: None,
        }
    }

    fn is_empty(&self) -> bool {
        self.records.is_empty() && !self.metadata
    }

    /// The next command, or another try while something waits. `None` once no sender is left.
    pub(super) fn next_command(&self, rx: &Receiver<WriterCommand>) -> Option<WriterCommand> {
        if self.is_empty() {
            return rx.recv().ok();
        }
        match rx.recv_timeout(RETRY_AFTER) {
            Err(RecvTimeoutError::Timeout) => Some(WriterCommand::PersistMetadata),
            received => received.ok(),
        }
    }

    pub(super) fn push(&mut self, record: PersistedEventRecord) {
        if self.over_limit {
            return;
        }
        // Only a record that waits behind another one needs its size.
        let size = if self.records.is_empty() {
            0
        } else {
            serde_json::to_vec(&record).map_or(0, |line| line.len())
        };
        if self.bytes + size > LIMIT_BYTES {
            self.over_limit = true;
            log::warn!(
                "[acp-history] session {} has too much unsaved history; losing records from seq {}",
                crate::logging::redact_session_id(&self.session_id),
                record.seq
            );
            return;
        }
        self.bytes += size;
        self.records.push_back((record, size));
    }

    /// Write what waits, in order, up to the first thing the disk refuses.
    pub(super) fn write(
        &mut self,
        inner: &Inner,
        metadata: &session_cache::CatalogEntry,
        tails: &mut TailState,
    ) -> Result<()> {
        while let Some((record, size)) = self.records.front() {
            let size = *size;
            #[cfg(test)]
            inner.refuse_when_full()?;
            let derived = session_cache::AppendedLogDerived::of(record);
            // Applied under the entry lock: a salvage cannot rewrite the
            // log and forget the caches between the write and the apply.
            let written = append_record_then(&inner.root, metadata, tails, record, || {
                if let Some(derived) = derived {
                    derived.apply(inner, metadata);
                }
            });
            if matches!(written, Err(SessionPersistenceError::Io(_))) {
                return written;
            }
            // Saved, or a record that the log can never take.
            self.records.pop_front();
            self.bytes -= size;
            self.over_limit = false;
            written?;
        }
        if self.metadata {
            #[cfg(test)]
            inner.refuse_when_full()?;
            let snapshot = metadata.lock().clone();
            persist_metadata_at_root(&inner.root, &snapshot)?;
            self.metadata = false;
        }
        Ok(())
    }

    /// [`Self::write`], and `metadata.json` after it.
    pub(super) fn write_with_metadata(
        &mut self,
        inner: &Inner,
        metadata: &session_cache::CatalogEntry,
        tails: &mut TailState,
    ) -> Result<()> {
        self.metadata = true;
        self.write(inner, metadata, tails)
    }

    /// Mark the writer as failed, or take that mark back once the disk took everything. A mark
    /// that this did not set stays, until a reopen or the next turn replaces the writer.
    pub(super) fn settle(&mut self, result: &Result<()>) {
        let Err(error) = result else {
            if let Some(mark) = self.mark.take() {
                let mut unhealthy = self.unhealthy.lock();
                if *unhealthy == Some(mark) {
                    *unhealthy = None;
                    log::info!(
                        "[acp-history] session {} saved what the disk refused earlier",
                        crate::logging::redact_session_id(&self.session_id)
                    );
                }
            }
            return;
        };
        let own = *self.unhealthy.lock() == self.mark;
        latch_unhealthy(&self.unhealthy, error);
        let heals = own && !self.is_empty() && matches!(error, SessionPersistenceError::Io(_));
        if heals && self.mark.is_none() {
            log::warn!(
                "[acp-history] session {} cannot save its history; trying again until the disk takes it: {error}",
                crate::logging::redact_session_id(&self.session_id)
            );
        }
        self.mark = heals.then(|| error.to_string());
    }

    /// The last try, before the writer closes.
    pub(super) fn close(
        &mut self,
        inner: &Inner,
        metadata: &session_cache::CatalogEntry,
        tails: &mut TailState,
    ) {
        let written = self.write(inner, metadata, tails);
        self.settle(&written);
        if !self.records.is_empty() {
            log::warn!(
                "[acp-history] session {} closes without {} records that the disk refused",
                crate::logging::redact_session_id(&self.session_id),
                self.records.len()
            );
        }
    }
}
