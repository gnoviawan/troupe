//! How one connection gets the output of a terminal. As numbers, `data` and `replay`, as always.
//! Or as base64, `data_base64` and `replay_base64`, when its `attach` asks for that: about 2.6
//! times smaller, and much quicker to read. Only a client that asked knows those types.

use axum::extract::ws::Message;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use troupe_protocol::terminal::{
    DataBase64Tag, DataTag, TerminalOutputFormat, WebTerminalDataBase64Frame, WebTerminalDataFrame,
};

use super::send_json;
use crate::pty::manager::{TerminalOutputChunk, TerminalReplay};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutputFormat {
    Numbers,
    Base64,
}

impl OutputFormat {
    /// What an `attach` asks for. A format this host doesn't know gets numbers, which every
    /// client reads.
    pub(super) fn asked(attach: &Value) -> Self {
        if attach["output"] == TerminalOutputFormat::Base64.as_str() {
            Self::Base64
        } else {
            Self::Numbers
        }
    }

    /// One piece of live output.
    pub(super) async fn send(
        self,
        tx: &mpsc::Sender<Message>,
        terminal_id: &str,
        TerminalOutputChunk { seq, data }: TerminalOutputChunk,
    ) -> Result<(), String> {
        let terminal_id = terminal_id.to_string();
        match self {
            Self::Numbers => {
                let kind = DataTag;
                send_json(tx, WebTerminalDataFrame { kind, terminal_id, seq, data }).await
            }
            Self::Base64 => {
                let (kind, data) = (DataBase64Tag, STANDARD.encode(data));
                send_json(tx, WebTerminalDataBase64Frame { kind, terminal_id, seq, data }).await
            }
        }
    }

    /// The saved output a client has not seen, with the terminal's state.
    pub(super) async fn send_replay(
        self,
        tx: &mpsc::Sender<Message>,
        terminal_id: &str,
        replay: &TerminalReplay,
        snapshot: Value,
    ) -> Result<(), String> {
        let chunks: Vec<Value> = replay
            .chunks
            .iter()
            .map(|chunk| match self {
                Self::Numbers => json!({ "seq": chunk.seq, "data": chunk.data }),
                Self::Base64 => json!({ "seq": chunk.seq, "data": STANDARD.encode(&chunk.data) }),
            })
            .collect();
        let kind = match self {
            Self::Numbers => "replay",
            Self::Base64 => "replay_base64",
        };
        send_json(
            tx,
            json!({
                "type": kind,
                "terminalId": terminal_id,
                "chunks": chunks,
                "gap": replay.gap,
                "reset": replay.reset,
                "logEpoch": replay.log_epoch,
                "latestSeq": replay.latest_seq,
                "snapshot": snapshot,
            }),
        )
        .await
    }
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
