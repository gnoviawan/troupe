//! A Codex rollout: `token_count` events carry the running total of the thread
//! and the last request's own counts, and no model. The model is the one of the
//! `turn_context` before them.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::{hashed, Request, Tokens};

/// Before the first `turn_context`, which only an old rollout has.
const UNKNOWN_MODEL: &str = "unknown";

#[derive(Debug, Default)]
pub(super) struct State {
    model: Option<Arc<str>>,
    total: Option<Counts>,
    fork: bool,
}

#[derive(Deserialize)]
struct Line {
    timestamp: DateTime<Utc>,
    payload: Payload,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    model: Option<String>,
    forked_from_id: Option<String>,
    info: Option<Info>,
}

#[derive(Deserialize)]
struct Info {
    total_token_usage: Counts,
    last_token_usage: Counts,
}

/// Codex counts cached tokens inside `input_tokens`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(default)]
struct Counts {
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: u64,
    output_tokens: u64,
}

impl Counts {
    /// What was used since `earlier`; `None` when the total started again.
    fn since(self, earlier: Self) -> Option<Self> {
        Some(Self {
            input_tokens: self.input_tokens.checked_sub(earlier.input_tokens)?,
            cached_input_tokens: self
                .cached_input_tokens
                .checked_sub(earlier.cached_input_tokens)?,
            cache_write_input_tokens: self
                .cache_write_input_tokens
                .checked_sub(earlier.cache_write_input_tokens)?,
            output_tokens: self.output_tokens.checked_sub(earlier.output_tokens)?,
        })
    }

    fn tokens(self) -> Tokens {
        Tokens {
            input: self
                .input_tokens
                .saturating_sub(self.cached_input_tokens)
                .saturating_sub(self.cache_write_input_tokens),
            cache_read: self.cached_input_tokens,
            cache_write: self.cache_write_input_tokens,
            output: self.output_tokens,
        }
    }
}

impl State {
    pub(super) fn is_fork(&self) -> bool {
        self.fork
    }

    pub(super) fn read_line(&mut self, text: &str, out: &mut Vec<Request>) {
        let marked = |name: &str| text.contains(name);
        if !marked("\"token_count\"") && !marked("\"turn_context\"") && !marked("\"session_meta\"")
        {
            return;
        }
        let Ok(Line { timestamp, payload }) = serde_json::from_str::<Line>(text) else {
            return;
        };
        self.fork |= payload.forked_from_id.is_some();
        if let Some(model) = payload.model.filter(|model| !model.is_empty()) {
            self.model = Some(Arc::from(model));
        }
        let Some(info) = payload
            .info
            .filter(|_| payload.kind.as_deref() == Some("token_count"))
        else {
            return;
        };
        let total = info.total_token_usage;
        // The first total can hold a chat this one continues, so only the
        // request itself counts. A repeated total adds nothing.
        let used = match self.total {
            Some(earlier) => total.since(earlier).unwrap_or(info.last_token_usage),
            None => info.last_token_usage,
        };
        self.total = Some(total);
        let tokens = used.tokens();
        if tokens.is_zero() {
            return;
        }
        out.push(Request {
            key: Some(hashed((total, info.last_token_usage))),
            at: timestamp,
            model: self
                .model
                .clone()
                .unwrap_or_else(|| Arc::from(UNKNOWN_MODEL)),
            tokens,
        });
    }
}
