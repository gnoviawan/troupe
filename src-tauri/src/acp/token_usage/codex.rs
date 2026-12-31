//! A Codex rollout: `token_count` events carry the running total of the thread
//! and the last request's own counts, and no model. The model is the one of the
//! `turn_context` before them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;

use super::{hashed, Request, Tokens, Transcript};

/// Before the first `turn_context`, which only an old rollout has.
const UNKNOWN_MODEL: &str = "unknown";

#[derive(Debug, Default)]
pub(super) struct State {
    model: Option<Arc<str>>,
    total: Option<Counts>,
    /// The rollout's own `session_meta`. A fork also copies its parent's.
    thread: Option<Thread>,
}

#[derive(Debug)]
struct Thread {
    id: String,
    parent: Option<String>,
    started: DateTime<Utc>,
}

/// A fork writes its parent's lines as it starts. When the parent's rollout is
/// gone, this long after the start is still the copy.
const COPY_TIME: TimeDelta = TimeDelta::seconds(2);

fn parent_of(transcript: &Transcript) -> Option<&str> {
    transcript.codex.thread.as_ref()?.parent.as_deref()
}

/// Call `count` for every request of `threads` once. A fork's request that one of
/// its ancestors made is the ancestor's. Requests of threads that are not related
/// can have equal counts, and each of them is its own.
pub(super) fn count_threads(threads: &[&Transcript], mut count: impl FnMut(&Request)) {
    let by_id: HashMap<&str, &Transcript> = threads
        .iter()
        .filter_map(|t| Some((t.codex.thread.as_ref()?.id.as_str(), *t)))
        .collect();
    for transcript in threads {
        let mut copied: HashSet<Option<u64>> = HashSet::new();
        let mut visited: HashSet<&str> = HashSet::new();
        let mut next = parent_of(transcript);
        let mut orphan = false;
        while let Some(id) = next.filter(|id| visited.insert(id)) {
            let Some(ancestor) = by_id.get(id) else {
                orphan = true;
                break;
            };
            copied.extend(ancestor.requests.iter().map(|request| request.key));
            next = parent_of(ancestor);
        }
        let copy_ends = transcript
            .codex
            .thread
            .as_ref()
            .filter(|_| orphan)
            .map(|thread| thread.started + COPY_TIME);
        for request in &transcript.requests {
            let is_copy =
                copied.contains(&request.key) || copy_ends.is_some_and(|end| request.at <= end);
            if !is_copy {
                count(request);
            }
        }
    }
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    timestamp: DateTime<Utc>,
    payload: Payload,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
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
    pub(super) fn read_line(&mut self, text: &str, out: &mut Vec<Request>) {
        let marked = |name: &str| text.contains(name);
        if !marked("\"token_count\"") && !marked("\"turn_context\"") && !marked("\"session_meta\"")
        {
            return;
        }
        let Ok(Line {
            kind,
            timestamp,
            payload,
        }) = serde_json::from_str::<Line>(text)
        else {
            return;
        };
        if kind == "session_meta" {
            if let (None, Some(id)) = (&self.thread, payload.id) {
                self.thread = Some(Thread {
                    id,
                    parent: payload.forked_from_id,
                    started: timestamp,
                });
            }
            return;
        }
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
