//! Host-start reconcile of open work (#2205): the sub-agent records and tool
//! calls a dead host left open.
//!
//! `recover()` runs this per session before any manager, orchestrator or
//! agent exists. No agent process, native child or orchestrated run outlives
//! the host, so every sub-agent record still active (`running`,
//! `requires_action` or `unknown`) ends `unexplained`, and every tool call
//! without a terminal status is marked `failed`. The ends are appended to
//! `tool-calls.jsonl`, so a reload and every other device read the same end.
//! Nothing is relaunched here. An orchestrated run is resumed later by the
//! orchestrator from its durable run ledger (`orchestrator/ledger.rs`,
//! at boot): its resume card moves this `unexplained` end back to running, and a
//! run that cannot resume gets a `failed` card and wakes its parent chat.
//!
//! The log is streamed line by line. A verdict with nothing open is memoized
//! as the session's `open_work_checkpoint` (the log length): an unchanged log
//! costs one `stat` on the next launch, and a grown one is read only past it.

use std::io::{BufRead, BufReader, Seek, SeekFrom};

use serde_json::json;

use super::*;
use crate::acp::subagents::{HOST_RESTARTED_ERROR, SUBAGENT_META_KEY};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    session_id: String,
    #[serde(rename = "type")]
    type_: String,
    payload: LinePayload,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinePayload {
    agent_id: Option<Value>,
    tool_call: Option<LineTool>,
    update: Option<LineTool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LineTool {
    tool_call_id: Option<String>,
    status: Option<Value>,
    #[serde(rename = "_meta")]
    meta: Option<LineMeta>,
}

#[derive(Deserialize)]
struct LineMeta {
    #[serde(rename = "termul/subagent")]
    subagent: Option<Value>,
}

/// One tool call that may still be open.
struct OpenCall {
    first_seen: usize,
    agent_id: Option<Value>,
    open: bool,
    /// The newest sub-agent record its dispatch carried.
    record: Option<Value>,
}

impl OpenCall {
    /// An active record ends `unexplained`; a call still open without one
    /// (or after its record went idle) ends with a terminal status.
    fn needs_end(&self) -> bool {
        self.open || self.record.as_ref().is_some_and(record_is_active)
    }
}

fn record_is_active(record: &Value) -> bool {
    matches!(
        record.get("activity").and_then(Value::as_str),
        Some("running" | "requires_action" | "unknown")
    )
}

/// The tool calls of one log, folded to their latest status and record.
#[derive(Default)]
struct OpenWorkFold {
    calls: HashMap<String, OpenCall>,
    seen: usize,
}

impl OpenWorkFold {
    fn apply(&mut self, session_id: &str, line: Line) {
        if line.session_id != session_id {
            return;
        }
        let (tool, created) = match line.type_.as_str() {
            "tool_call" => (line.payload.tool_call, true),
            "tool_call_update" => (line.payload.update, false),
            _ => return,
        };
        let Some(tool) = tool else { return };
        let Some(id) = tool.tool_call_id.filter(|id| !id.is_empty()) else {
            return;
        };
        let seen = self.seen;
        self.seen += 1;
        let call = self.calls.entry(id.clone()).or_insert(OpenCall {
            first_seen: seen,
            agent_id: None,
            open: false,
            record: None,
        });
        if let Some(agent) = line.payload.agent_id {
            call.agent_id = Some(agent);
        }
        match tool.status.as_ref().and_then(Value::as_str) {
            Some("completed" | "failed") => call.open = false,
            Some(_) => call.open = true,
            None if created => call.open = true,
            None => {}
        }
        if let Some(record) = tool.meta.and_then(|meta| meta.subagent) {
            call.record = Some(record);
        }
        // Only calls that may still need an end are kept.
        if !call.open && call.record.is_none() {
            self.calls.remove(&id);
        }
    }

    /// The `tool_call_update` payloads that end the open work, in first-seen
    /// order, each flagged when it ends a sub-agent record.
    #[cfg(test)]
    fn ends(self, session_id: &str, now_ms: u64) -> Vec<(Value, bool)> {
        self.ends_because(session_id, now_ms, HOST_RESTARTED_ERROR)
    }

    fn ends_because(self, session_id: &str, now_ms: u64, why: &str) -> Vec<(Value, bool)> {
        let mut open: Vec<(String, OpenCall)> = self
            .calls
            .into_iter()
            .filter(|(_, call)| call.needs_end())
            .collect();
        open.sort_by_key(|(_, call)| call.first_seen);
        open.into_iter()
            .map(|(id, call)| {
                let active = call.record.as_ref().is_some_and(record_is_active);
                let subagent = active;
                let update = match call.record {
                    Some(mut record) if active => {
                        record["activity"] = json!("idle");
                        record["end"] = json!({ "reason": "unexplained", "error": why });
                        record["endedAt"] = json!(now_ms);
                        json!({
                            "toolCallId": id,
                            "status": "completed",
                            "_meta": { SUBAGENT_META_KEY: record },
                        })
                    }
                    Some(record) => {
                        let completed = record.pointer("/end/reason").and_then(Value::as_str)
                            == Some("completed");
                        let status = if completed { "completed" } else { "failed" };
                        json!({ "toolCallId": id, "status": status })
                    }
                    None => json!({ "toolCallId": id, "status": "failed" }),
                };
                let mut payload = json!({ "sessionId": session_id, "update": update });
                if let Some(agent) = call.agent_id {
                    payload["agentId"] = agent;
                }
                (payload, subagent)
            })
            .collect()
    }
}

/// What one session's reconcile did.
#[derive(Default)]
pub(super) struct OpenWorkOutcome {
    /// Sub-agent records ended `unexplained`.
    pub(super) subagents: usize,
    /// Tool calls marked `failed`.
    pub(super) tool_calls: usize,
    /// `open_work_checkpoint` changed.
    pub(super) checkpoint_changed: bool,
}

impl OpenWorkOutcome {
    pub(super) fn appended(&self) -> bool {
        self.subagents + self.tool_calls > 0
    }
}

/// Fold `tool-calls.jsonl` from byte `from` (a line start).
fn fold_log(path: &Path, from: u64, session_id: &str) -> io::Result<OpenWorkFold> {
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut reader = BufReader::new(file);
    let mut fold = OpenWorkFold::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(fold);
        }
        if let Ok(parsed) = serde_json::from_slice::<Line>(&line) {
            fold.apply(session_id, parsed);
        }
    }
}

/// True when byte `offset` of the log starts a line.
fn starts_line(path: &Path, offset: u64) -> io::Result<bool> {
    if offset == 0 {
        return Ok(true);
    }
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset - 1))?;
    let mut byte = [0u8; 1];
    io::Read::read_exact(&mut file, &mut byte)?;
    Ok(byte[0] == b'\n')
}

fn log_len(path: &Path) -> io::Result<u64> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

/// End the sub-agent records and tool calls one recovered session left open,
/// and keep its `open_work_checkpoint` current. Idempotent: a second run finds
/// the ends and writes nothing.
///
/// The ends are bookkeeping, not activity: `last_activity_at` keeps its
/// pre-crash value so the history list does not reorder.
pub(super) fn reconcile_open_work(
    root: &Path,
    metadata: &mut SessionMetadata,
    now_ms: u64,
) -> OpenWorkOutcome {
    end_open_work(root, metadata, now_ms, HOST_RESTARTED_ERROR)
}

/// [`reconcile_open_work`] with `why` as the error of each ended sub-agent.
pub(super) fn end_open_work(
    root: &Path,
    metadata: &mut SessionMetadata,
    now_ms: u64,
    why: &str,
) -> OpenWorkOutcome {
    let path = root.join(&metadata.storage_key).join(TOOL_CALLS_FILE);
    let session = crate::logging::redact_session_id(&metadata.session_id);
    let mut outcome = OpenWorkOutcome::default();
    let scanned = log_len(&path).and_then(|len| {
        let from = match metadata.open_work_checkpoint {
            Some(checkpoint) if checkpoint == len => return Ok(None),
            Some(checkpoint) if checkpoint < len && starts_line(&path, checkpoint)? => checkpoint,
            _ => 0,
        };
        let fold = if len == 0 {
            OpenWorkFold::default()
        } else {
            fold_log(&path, from, &metadata.session_id)?
        };
        Ok(Some((len, fold)))
    });
    let (len, fold) = match scanned {
        Ok(Some(scanned)) => scanned,
        Ok(None) => return outcome,
        Err(error) => {
            log::warn!(
                "[acp-history] open-work reconcile could not read the tool log of session {session}: {error}"
            );
            return outcome;
        }
    };
    let payloads = fold.ends_because(&metadata.session_id, now_ms, why);
    if payloads.is_empty() {
        if metadata.open_work_checkpoint != Some(len) {
            metadata.open_work_checkpoint = Some(len);
            outcome.checkpoint_changed = true;
        }
        return outcome;
    }
    let total = payloads.len();
    let activity = metadata.last_activity_at;
    let shared = Arc::new(Mutex::new(metadata.clone()));
    let mut tails = TailState::default();
    for (payload, subagent) in payloads {
        let seq = shared.lock().last_seq + 1;
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: metadata.session_id.clone(),
            seq,
            type_: "tool_call_update".to_string(),
            recorded_at: now_ms,
            payload: normalize_durable_payload("tool_call_update", &payload),
        };
        if let Err(error) = append_record(root, &shared, &mut tails, record) {
            log::warn!(
                "[acp-history] open-work reconcile could not append an end to session {session}: {error}"
            );
            break;
        }
        if subagent {
            outcome.subagents += 1;
        } else {
            outcome.tool_calls += 1;
        }
    }
    *metadata = shared.lock().clone();
    metadata.last_activity_at = activity;
    if outcome.subagents + outcome.tool_calls == total {
        if let Ok(len) = log_len(&path) {
            metadata.open_work_checkpoint = Some(len);
        }
    } else {
        metadata.open_work_checkpoint = None;
    }
    outcome.checkpoint_changed = true;
    log::info!(
        "[acp-history] recover() ended {} sub-agent(s) as unexplained and {} open tool call(s) as failed in session {session}",
        outcome.subagents,
        outcome.tool_calls
    );
    outcome
}

#[cfg(test)]
#[path = "open_work_props_tests.rs"]
mod props_tests;
