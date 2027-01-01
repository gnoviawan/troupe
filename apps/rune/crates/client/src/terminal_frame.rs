//! Reads a `/terminal/ws` message.
//!
//! [`WebTerminalFrame`] is `untagged`: serde first builds a general tree of the whole message,
//! a value for each byte of output, and then tries every kind of message on it. So the two kinds
//! that carry output are read straight into their own types first. These take exactly the fields
//! the host writes. A message with any other field, a missing one or a wrong one is read as
//! before, so what is read and what is refused stays the same.

use serde::Deserialize;
use troupe_protocol::terminal::{
    DataTag, GitStatus, ReplayTag, TerminalStateSnapshot, WebTerminalDataFrame, WebTerminalFrame, WebTerminalReplayChunk,
    WebTerminalReplayFrame,
};

/// Reads one message.
///
/// # Errors
/// The message is none of the known kinds.
pub(crate) fn read(text: &str) -> serde_json::Result<WebTerminalFrame> {
    match output(text) {
        Some(frame) => Ok(frame),
        None => serde_json::from_str(text),
    }
}

/// A message that carries output, when it has just the fields the host writes. Any other one
/// fails at its first field or two.
fn output(text: &str) -> Option<WebTerminalFrame> {
    if let Ok(Data { kind, terminal_id, seq, data }) = serde_json::from_str(text) {
        return Some(WebTerminalFrame::Data(WebTerminalDataFrame { kind, terminal_id, seq, data }));
    }
    let replay: Replay = serde_json::from_str(text).ok()?;
    Some(WebTerminalFrame::Replay(replay.into()))
}

// The fields are in the order of the protocol's types: an array is read by position.

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Data {
    #[serde(rename = "type")]
    kind: DataTag,
    terminal_id: String,
    seq: u64,
    data: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Replay {
    #[serde(rename = "type")]
    kind: ReplayTag,
    terminal_id: String,
    chunks: Vec<Chunk>,
    gap: bool,
    reset: bool,
    log_epoch: String,
    latest_seq: u64,
    snapshot: Snapshot,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    seq: u64,
    data: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    cwd: Option<String>,
    git_branch: Option<String>,
    git_status: Option<Git>,
    exit_code: Option<i32>,
    exited: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Git {
    modified: u32,
    staged: u32,
    untracked: u32,
    ahead: u32,
    behind: u32,
    has_changes: bool,
}

impl From<Replay> for WebTerminalReplayFrame {
    fn from(replay: Replay) -> Self {
        let Replay { kind, terminal_id, chunks, gap, reset, log_epoch, latest_seq, snapshot } = replay;
        let Snapshot { cwd, git_branch, git_status, exit_code, exited } = snapshot;
        let git_status = git_status.map(|Git { modified, staged, untracked, ahead, behind, has_changes }| GitStatus {
            modified,
            staged,
            untracked,
            ahead,
            behind,
            has_changes,
        });
        Self {
            kind,
            terminal_id,
            chunks: chunks.into_iter().map(|Chunk { seq, data }| WebTerminalReplayChunk { seq, data }).collect(),
            gap,
            reset,
            log_epoch,
            latest_seq,
            snapshot: TerminalStateSnapshot { cwd, git_branch, git_status, exit_code, exited },
        }
    }
}

#[cfg(test)]
#[path = "terminal_frame_props_tests.rs"]
mod props_tests;
