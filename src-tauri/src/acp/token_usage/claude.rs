//! A Claude Code transcript line: `{"type":"assistant","timestamp":…,
//! "requestId":…,"message":{"id":…,"model":…,"usage":{…}}}`. Claude Code writes
//! one line per content block, and each repeats the usage of the whole reply.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::{hashed, Request, Tokens};

/// The model of a reply Claude Code wrote itself, with no request behind it.
const NO_MODEL: &str = "<synthetic>";

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    timestamp: DateTime<Utc>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: String,
    usage: Usage,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Usage {
    input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

pub(super) fn read_line(text: &str, out: &mut Vec<Request>) {
    // Most lines are messages and tool results: skip them before the parse.
    if !text.contains("\"usage\"") || !text.contains("\"assistant\"") {
        return;
    }
    let Ok(line) = serde_json::from_str::<Line>(text) else {
        return;
    };
    let model = line.message.model;
    if line.kind != "assistant" || model.is_empty() || model == NO_MODEL {
        return;
    }
    let usage = line.message.usage;
    let request = Request {
        key: (line.message.id.is_some() || line.request_id.is_some())
            .then(|| hashed((&line.message.id, &line.request_id))),
        at: line.timestamp,
        model: Arc::from(model),
        tokens: Tokens {
            input: usage.input_tokens.unwrap_or(0),
            cache_read: usage.cache_read_input_tokens.unwrap_or(0),
            cache_write: usage.cache_creation_input_tokens.unwrap_or(0),
            output: usage.output_tokens.unwrap_or(0),
        },
    };
    // The lines of one reply follow each other: keep one of them.
    match out.last_mut() {
        Some(last) if last.key.is_some() && last.key == request.key => {
            last.tokens = last.tokens.max(request.tokens);
        }
        _ => out.push(request),
    }
}
