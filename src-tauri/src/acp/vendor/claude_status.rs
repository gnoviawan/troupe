//! Notices, compaction, API retries and the end of a model turn of one Claude
//! session, as the updates the driver knows.

use serde_json::{json, Value};

use super::{list, text};
use crate::acp::session_trace::{self, Kind};

/// Notices one session may leave in its transcript.
const MAX_NOTICES: u32 = 200;

/// The raw SDK messages this translation reads.
pub(super) fn raw_filters() -> [Value; 3] {
    [
        json!({ "type": "result" }),
        json!({ "type": "system", "subtype": "api_retry" }),
        json!({ "type": "system", "subtype": "compact_boundary" }),
    ]
}

fn status(key: &str, body: Value) -> Value {
    json!({ "sessionUpdate": "session_info_update", "_meta": { key: body } })
}

fn trace(call: Value) -> Value {
    status(session_trace::SIGNAL, json!({ "trace": call }))
}

#[derive(Default, Clone, PartialEq)]
struct Facts {
    trigger: Option<String>,
    before: Option<u64>,
    after: Option<u64>,
}

impl Facts {
    fn of_boundary(meta: &Value) -> Self {
        Self {
            trigger: text(meta, "trigger").map(str::to_string),
            before: meta.get("pre_tokens").and_then(Value::as_u64),
            after: meta.get("post_tokens").and_then(Value::as_u64),
        }
    }

    /// The facts an older adapter or an AIR client gets.
    fn of_report(facts: &Value) -> Self {
        Self {
            trigger: text(facts, "trigger").map(str::to_string),
            before: facts.get("preTokens").and_then(Value::as_u64),
            after: facts.get("postTokens").and_then(Value::as_u64),
        }
    }

    fn merge(&mut self, newer: Self) -> bool {
        let old = self.clone();
        self.trigger = newer.trigger.or(self.trigger.take());
        self.before = newer.before.or(self.before);
        self.after = newer.after.or(self.after);
        *self != old
    }

    fn automatic(&self) -> bool {
        matches!(self.trigger.as_deref(), Some("auto" | "automatic" | "idle"))
    }

    fn title(&self) -> String {
        let mut title = String::from("Context compacted");
        if self.automatic() {
            title.push_str(" automatically");
        }
        match (self.before, self.after) {
            (Some(before), Some(after)) => {
                title.push_str(&format!(" · {} → {} tokens", tokens(before), tokens(after)));
            }
            (Some(before), None) => title.push_str(&format!(" · from {} tokens", tokens(before))),
            _ => {}
        }
        title
    }
}

/// `842`, `37.8k`, `1.2M`.
fn tokens(count: u64) -> String {
    let short = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    match count {
        0..=999 => count.to_string(),
        1_000..=999_949 => short(count as f64 / 1_000.0, "k"),
        _ => short(count as f64 / 1_000_000.0, "M"),
    }
}

#[derive(Default)]
struct Compaction {
    id: String,
    summary: String,
    facts: Facts,
    /// How it ended: `Some(true)` when it worked.
    ended: Option<bool>,
}

impl Compaction {
    fn carrier(&self, update: bool) -> Value {
        session_trace::carrier(
            &session_trace::id(Kind::Compaction, &self.id),
            &self.facts.title(),
            if update { "" } else { &self.summary },
            false,
            update,
        )
    }
}

/// What one session is going through.
#[derive(Default)]
pub(super) struct Status {
    retrying: bool,
    compaction: Option<Compaction>,
    /// Facts that came before the compaction they belong to.
    early: Option<Facts>,
    notices: u32,
    /// `session/load` replays history.
    pub(super) replaying: bool,
    /// The prompt is `/compact`.
    pub(super) manual: bool,
}

impl Status {
    pub(super) fn busy(&self) -> bool {
        self.retrying
    }

    pub(super) fn clear_retry(&mut self, out: &mut Vec<Value>) {
        if std::mem::take(&mut self.retrying) {
            out.push(status("opencode/retry", Value::Null));
        }
    }

    /// The prompt turn is over.
    pub(super) fn turn_over(&mut self, out: &mut Vec<Value>) {
        self.clear_retry(out);
        self.early = None;
        self.manual = false;
        self.forget_ended();
    }

    fn forget_ended(&mut self) {
        if self.compaction.as_ref().is_some_and(|c| c.ended.is_some()) {
            self.compaction = None;
        }
    }

    pub(super) fn notice(&mut self, update: &Value, out: &mut Vec<Value>) {
        let Some(title) = text(update, "title") else {
            log::debug!("[acp-claude] dropped a notice without a title");
            return;
        };
        if self.notices >= MAX_NOTICES {
            return;
        }
        self.notices += 1;
        let kind = Kind::of_severity(text(update, "severity"));
        log::info!("[acp-claude] session notice ({kind:?})");
        let id = session_trace::id(kind, &uuid::Uuid::new_v4().simple().to_string());
        let detail = text(update, "description").unwrap_or_default();
        out.push(trace(session_trace::carrier(
            &id, title, detail, false, false,
        )));
    }

    pub(super) fn summary_chunk(&mut self, update: &Value) {
        let chunk = update.pointer("/content/text").and_then(Value::as_str);
        if let (Some(open), Some(chunk)) = (self.open(text(update, "compactionId")), chunk) {
            if open.summary.len() < session_trace::MAX_DETAIL_CHARS * 4 {
                open.summary.push_str(chunk);
            }
        }
    }

    fn open(&mut self, id: Option<&str>) -> Option<&mut Compaction> {
        self.compaction
            .as_mut()
            .filter(|c| Some(c.id.as_str()) == id)
    }

    pub(super) fn compaction(&mut self, update: &Value, out: &mut Vec<Value>) {
        let (Some(id), Some(state)) = (text(update, "compactionId"), text(update, "status")) else {
            log::warn!("[acp-claude] dropped a compaction update without id or status");
            return;
        };
        if self.open(Some(id)).is_none() {
            let mut facts = self.early.take().unwrap_or_default();
            if facts.trigger.is_none() && self.manual {
                facts.trigger = Some("manual".into());
            }
            self.compaction = Some(Compaction {
                id: id.to_string(),
                facts,
                ..Compaction::default()
            });
        }
        let replaying = self.replaying;
        let Some(current) = self.compaction.as_mut() else {
            return;
        };
        let reported = update
            .pointer("/_meta/jetbrains/air/contextCompaction")
            .map(Facts::of_report)
            .unwrap_or_default();
        let learned = current.facts.merge(reported);
        if let Some(ended) = current.ended {
            if ended && learned {
                out.push(trace(current.carrier(true)));
            }
            return;
        }
        let summary: String = list(update, "summary")
            .iter()
            .filter_map(|block| block.get("text")?.as_str())
            .collect();
        if !summary.is_empty() {
            current.summary = summary;
        }
        let mut body = json!({ "messageId": id });
        if current.facts.automatic() {
            body["reason"] = json!("auto");
        } else if current.facts.trigger.is_some() {
            body["reason"] = json!("manual");
        }
        match state {
            "in_progress" => body["status"] = json!("started"),
            "completed" => {
                body["status"] = json!("completed");
                current.ended = Some(true);
                out.push(trace(current.carrier(false)));
            }
            "failed" => {
                let why = text(update, "error").unwrap_or_default();
                body["status"] = json!("failed");
                if !why.is_empty() {
                    body["error"] = json!({ "message": why });
                }
                current.ended = Some(false);
                let id = session_trace::id(Kind::Compaction, id);
                out.push(trace(session_trace::carrier(
                    &id,
                    "Compaction failed",
                    why,
                    true,
                    false,
                )));
            }
            "cancelled" => {
                // The status line has no word for it: it only goes away.
                body["status"] = json!("completed");
                current.ended = Some(false);
            }
            _ => return,
        }
        log::info!("[acp-claude] compaction {state}");
        if !replaying {
            out.insert(0, status("opencode/compaction", body));
        }
    }

    /// One raw SDK message.
    pub(super) fn raw(&mut self, message: &Value, out: &mut Vec<Value>) {
        match (text(message, "type"), text(message, "subtype")) {
            (Some("system"), Some("api_retry")) => self.retry(message, out),
            (Some("system"), Some("compact_boundary")) => {
                let facts = Facts::of_boundary(&message["compact_metadata"]);
                match self.compaction.as_mut() {
                    // Claude reports the end first and the facts after it.
                    Some(c) if c.ended == Some(true) && c.facts.before.is_none() => {
                        if c.facts.merge(facts) {
                            out.push(trace(c.carrier(true)));
                        }
                    }
                    Some(c) if c.ended.is_none() => {
                        c.facts.merge(facts);
                    }
                    _ => self.early = Some(facts),
                }
            }
            (Some("result"), _) => {
                self.clear_retry(out);
                self.early = None;
                self.forget_ended();
                // A placeholder result comes before the turn that answers it.
                let placeholder = message.get("num_turns").and_then(Value::as_u64) == Some(0)
                    && message.get("is_error") != Some(&Value::Bool(true));
                let queued = message
                    .get("queued_turn_count")
                    .and_then(Value::as_u64)
                    .is_some_and(|count| count > 0);
                if !placeholder && !queued {
                    out.push(status(session_trace::SIGNAL, json!({ "ended": true })));
                }
            }
            _ => {}
        }
    }

    fn retry(&mut self, message: &Value, out: &mut Vec<Value>) {
        let Some(attempt) = message.get("attempt").and_then(Value::as_u64) else {
            return;
        };
        let code = message.get("error_status").and_then(Value::as_u64);
        // Claude Code checks its sign-in once before it reports a sign-out.
        if attempt <= 1 && matches!(code, Some(401 | 403)) {
            return;
        }
        let kind = text(message, "error")
            .filter(|kind| *kind != "unknown")
            .map(|kind| kind.replace('_', " "));
        let mut why = match (code, kind) {
            (Some(code), Some(kind)) => format!("HTTP {code} ({kind})"),
            (Some(code), None) => format!("HTTP {code}"),
            (None, Some(kind)) => kind,
            (None, None) => "Connection error".to_string(),
        };
        if let Some(max) = message.get("max_retries").and_then(Value::as_u64) {
            why.push_str(&format!(", up to {max} attempts"));
        }
        let mut body = json!({ "attempt": attempt, "error": { "message": why } });
        if let Some(delay) = message.get("retry_delay_ms").and_then(Value::as_f64) {
            let at =
                chrono::Utc::now() + chrono::Duration::milliseconds(delay.clamp(0.0, 3.6e6) as i64);
            body["nextRetryAt"] = json!(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        }
        log::info!("[acp-claude] API retry, attempt {attempt}");
        self.retrying = true;
        out.push(status("opencode/retry", body));
    }
}

#[cfg(test)]
#[path = "claude_status_tests.rs"]
mod tests;
