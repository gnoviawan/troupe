//! One older page of a chat transcript (`get_session_payload_before`).
//!
//! The page holds the anchor message (`seq <= before_seq`, the newest such
//! message) and at least `older_limit` messages before it. The fold starts at
//! a turn start, and the page starts at a user row, so its older messages
//! match a full read and a hidden turn is never cut in half (the client
//! hides a greeting's replies only after it sees the turn's empty prompt).
//! Only that window is parsed. `exhausted` is set when the page includes the
//! first stored message.

use std::io;
use std::sync::Arc;

use super::tail_scan::{
    check_logs_disjoint, note_full_parses, read_message_records, scan_messages_log, scan_tool_log,
    tool_stubs, MessageEntry, ToolLogOutcome, ToolLogScan,
};
use super::*;
use crate::acp::session_payload::{
    materialize_session_payload, MaterializedSessionPayload, SessionProgress,
};

fn empty_tools() -> ToolLogScan {
    ToolLogScan {
        entries: Vec::new(),
        summaries: Vec::new(),
        parsed: 0,
    }
}

/// Keep the last `older_limit + 1` messages at or before `before_seq`, moved
/// back to the user row that opens the first kept turn when the fold has it.
/// `reached_head` is true when this fold started at the first stored record.
fn finish_page(
    mut payload: MaterializedSessionPayload,
    before_seq: u64,
    older_limit: usize,
    reached_head: bool,
) -> MaterializedSessionPayload {
    payload.messages.retain(|message| message.seq <= before_seq);
    let keep = older_limit.saturating_add(1).max(1);
    let mut exhausted = reached_head && payload.messages.len() <= keep;
    if payload.messages.len() > keep {
        let mut drop_count = payload.messages.len() - keep;
        while drop_count > 0 && payload.messages[drop_count].role != "user" {
            drop_count -= 1;
        }
        payload.messages.drain(..drop_count);
        exhausted = false;
    }
    let oldest = payload.messages.first().map(|message| message.seq);
    let newest = payload.messages.last().map(|message| message.seq);
    if let Some(oldest) = oldest {
        payload
            .switches
            .retain(|switch| switch.seq >= oldest && switch.seq <= before_seq);
        payload
            .tool_calls
            .retain(|call| call.seq >= oldest && call.seq <= before_seq);
    } else {
        payload.switches.clear();
        payload.tool_calls.clear();
    }
    payload.metadata.message_count = payload.messages.len() as u64;
    if let Some(newest) = newest {
        payload.metadata.last_seq = newest;
    }
    // A page is not a session snapshot. Live controls stay with the open chat.
    payload.commands = None;
    payload.controls = None;
    payload.progress = SessionProgress::default();
    payload.exhausted = Some(exhausted);
    payload
}

impl SessionPersistence {
    /// The transcript page that ends at `before_seq`.
    ///
    /// `older_limit` is how many messages to return before the anchor. The
    /// anchor itself is included so the client can place the page against the
    /// row on screen. The read parses that window, not the whole log.
    pub async fn session_payload_before_async(
        self: &Arc<Self>,
        session_id: &str,
        before_seq: u64,
        older_limit: usize,
    ) -> Result<MaterializedSessionPayload> {
        self.flush_session(session_id).await?;
        let persistence = Arc::clone(self);
        let id = session_id.to_string();
        tokio::task::spawn_blocking(move || {
            let page = persistence.read_with_salvage(&id, "payload_before", |persistence| {
                persistence.payload_before(&id, before_seq, older_limit)
            });
            #[cfg(test)]
            if let Some(hook) = persistence.replay_hook.lock().clone() {
                hook.wait();
            }
            page
        })
        .await
        .map_err(|error| SessionPersistenceError::PersistenceUnhealthy(error.to_string()))?
    }

    fn payload_before(
        &self,
        session_id: &str,
        before_seq: u64,
        older_limit: usize,
    ) -> Result<MaterializedSessionPayload> {
        let metadata = self.metadata(session_id)?;
        let dir = self.session_dir(&metadata.storage_key)?;
        let messages_path = dir.join(MESSAGES_FILE);
        let messages = scan_messages_log(&messages_path, session_id)?;
        let tools = match scan_tool_log(
            &dir.join(TOOL_CALLS_FILE),
            session_id,
            &messages.tool_log_records,
        ) {
            Ok(ToolLogOutcome::Scanned(tools)) => tools,
            Ok(ToolLogOutcome::Unordered) => {
                log::info!(
                    "[acp-history] payload_before session_id={} before_seq={} \
                     source=full (tool log out of seq order)",
                    crate::logging::redact_session_id(session_id),
                    before_seq
                );
                let records = self.replay_after(session_id, 0)?;
                let payload = materialize_session_payload(&metadata, &records);
                return Ok(finish_page(payload, before_seq, older_limit, true));
            }
            Err(SessionPersistenceError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                empty_tools()
            }
            Err(error) => return Err(error),
        };
        // A seq in both logs is corrupt, as in the full read (`validate_and_sort`).
        check_logs_disjoint(&messages.entries, &tools.entries)?;
        let end = messages
            .entries
            .partition_point(|entry| entry.seq <= before_seq);
        if end == 0 {
            log::info!(
                "[acp-history] payload_before session_id={} before_seq={} messages=0 exhausted=true",
                crate::logging::redact_session_id(session_id),
                before_seq
            );
            let payload = materialize_session_payload(&metadata, &[]);
            return Ok(finish_page(payload, before_seq, older_limit, true));
        }
        let prefix = &messages.entries[..end];
        let mut lines = older_limit.saturating_mul(4).max(older_limit + 4);
        let payload = loop {
            let at_head = lines >= prefix.len();
            let start_seq = if at_head {
                0
            } else {
                let window = &prefix[prefix.len() - lines..];
                // Only a turn start: a fold from a tool call inside a turn
                // would page that turn's replies without its prompt.
                match window.iter().find(|entry| entry.kind.starts_turn()) {
                    Some(entry) => entry.seq,
                    None => {
                        lines = lines.saturating_mul(2);
                        continue;
                    }
                }
            };
            let from = prefix.partition_point(|entry: &MessageEntry| entry.seq < start_seq);
            let wanted: Vec<MessageEntry> = prefix[from..].to_vec();
            note_full_parses(session_id, wanted.len());
            let mut records = read_message_records(&messages_path, session_id, wanted)?;
            records.extend(tool_stubs(&tools, start_seq));
            records.sort_by_key(|record| record.seq);
            let mut payload = materialize_session_payload(&metadata, &records);
            let folded = payload
                .messages
                .iter()
                .filter(|message| message.seq >= start_seq && message.seq <= before_seq)
                .count();
            if at_head || folded > older_limit {
                log::info!(
                    "[acp-history] payload_before session_id={} before_seq={} limit={} \
                     records={} start_seq={} at_head={}",
                    crate::logging::redact_session_id(session_id),
                    before_seq,
                    older_limit,
                    records.len(),
                    start_seq,
                    at_head
                );
                // The stubs carry no tool data; the scan folded the calls.
                payload.tool_calls = tools.summaries;
                break finish_page(payload, before_seq, older_limit, at_head);
            }
            lines = lines.saturating_mul(2);
        };
        Ok(payload)
    }
}
