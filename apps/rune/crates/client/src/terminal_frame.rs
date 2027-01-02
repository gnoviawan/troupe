//! Reads a `/terminal/ws` message.
//!
//! [`WebTerminalFrame`] is `untagged`: serde first builds a general tree of the whole message,
//! a value for each byte of output, and then tries every kind of message on it. So the kinds
//! that carry output are read straight into their own types first. These take exactly the fields
//! the host writes. A message with any other field, a missing one or a wrong one is read as
//! before, so what is read and what is refused stays the same.
//!
//! A host that knows `"output": "base64"` in an `attach` sends output as `data_base64` and
//! `replay_base64`, an older one as `data` and `replay`. Both read the same here.

use std::borrow::Cow;
use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::value::SeqAccessDeserializer;
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use troupe_protocol::terminal::{
    DataTag, GitStatus, ReplayTag, TerminalStateSnapshot, WebTerminalBase64Frame, WebTerminalDataFrame, WebTerminalFrame,
    WebTerminalReplayChunk, WebTerminalReplayFrame,
};

/// Reads one message.
///
/// # Errors
/// The message is none of the known kinds.
pub(crate) fn read(text: &str) -> serde_json::Result<WebTerminalFrame> {
    match output(text) {
        Some(frame) => Ok(frame),
        None => serde_json::from_str(text).or_else(|error| base64_with_more(text).ok_or(error)),
    }
}

/// A message that carries output, when it has just the fields the host writes. Any other one
/// fails at its first field or two.
fn output(text: &str) -> Option<WebTerminalFrame> {
    if let Ok(Data { kind, terminal_id, seq, data }) = serde_json::from_str(text) {
        let data = data.of(Form::of(&kind, "data")?)?;
        return Some(WebTerminalFrame::Data(WebTerminalDataFrame { kind: DataTag, terminal_id, seq, data }));
    }
    let Replay { kind, terminal_id, chunks, gap, reset, log_epoch, latest_seq, snapshot } = serde_json::from_str(text).ok()?;
    let form = Form::of(&kind, "replay")?;
    let chunks = chunks.into_iter().map(|Chunk { seq, data }| Some(WebTerminalReplayChunk { seq, data: data.of(form)? }));
    Some(WebTerminalFrame::Replay(WebTerminalReplayFrame {
        kind: ReplayTag,
        terminal_id,
        chunks: chunks.collect::<Option<_>>()?,
        gap,
        reset,
        log_epoch,
        latest_seq,
        snapshot: snapshot.into(),
    }))
}

/// Output as base64 from a host that adds a field to it some day.
fn base64_with_more(text: &str) -> Option<WebTerminalFrame> {
    let bytes = |data: String| STANDARD.decode(data).ok();
    Some(match serde_json::from_str(text).ok()? {
        WebTerminalBase64Frame::Data(frame) => WebTerminalFrame::Data(WebTerminalDataFrame {
            kind: DataTag,
            terminal_id: frame.terminal_id,
            seq: frame.seq,
            data: bytes(frame.data)?,
        }),
        WebTerminalBase64Frame::Replay(frame) => {
            let chunks = frame.chunks.into_iter().map(|chunk| Some(WebTerminalReplayChunk { seq: chunk.seq, data: bytes(chunk.data)? }));
            WebTerminalFrame::Replay(WebTerminalReplayFrame {
                kind: ReplayTag,
                terminal_id: frame.terminal_id,
                chunks: chunks.collect::<Option<_>>()?,
                gap: frame.gap,
                reset: frame.reset,
                log_epoch: frame.log_epoch,
                latest_seq: frame.latest_seq,
                snapshot: frame.snapshot,
            })
        }
    })
}

/// The two forms output is written in.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Numbers,
    Base64,
}

impl Form {
    /// What the `type` of a message says, for `name` and its base64 twin.
    fn of(kind: &str, name: &str) -> Option<Self> {
        match kind.strip_prefix(name)? {
            "" => Some(Self::Numbers),
            "_base64" => Some(Self::Base64),
            _ => None,
        }
    }
}

/// Output in either form. Base64 is decoded from the message itself, without a copy of the text.
struct Bytes(Form, Vec<u8>);

impl Bytes {
    fn of(self, form: Form) -> Option<Vec<u8>> {
        (self.0 == form).then_some(self.1)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Bytes;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("bytes as numbers or as base64")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, numbers: A) -> Result<Bytes, A::Error> {
                Vec::deserialize(SeqAccessDeserializer::new(numbers)).map(|bytes| Bytes(Form::Numbers, bytes))
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Bytes, E> {
                STANDARD.decode(text).map(|bytes| Bytes(Form::Base64, bytes)).map_err(E::custom)
            }
        }
        deserializer.deserialize_any(Either)
    }
}

// The fields are in the order of the protocol's types: an array is read by position.

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Data<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    terminal_id: String,
    seq: u64,
    data: Bytes,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Replay<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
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
    data: Bytes,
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

impl From<Snapshot> for TerminalStateSnapshot {
    fn from(snapshot: Snapshot) -> Self {
        let Snapshot { cwd, git_branch, git_status, exit_code, exited } = snapshot;
        let git_status = git_status.map(|Git { modified, staged, untracked, ahead, behind, has_changes }| GitStatus {
            modified,
            staged,
            untracked,
            ahead,
            behind,
            has_changes,
        });
        Self { cwd, git_branch, git_status, exit_code, exited }
    }
}

#[cfg(test)]
#[path = "terminal_frame_props_tests.rs"]
mod props_tests;
