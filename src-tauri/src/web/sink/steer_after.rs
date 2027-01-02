//! Places a steer after the message that was streaming when the agent took
//! it.
//!
//! OpenCode queues a steer and reads it once its current step is done. A
//! `user_steer` recorded at once would cut the streaming message in two. So
//! the record waits until that message ends: another message, a tool call,
//! a question or the end of the turn comes next, the stream pauses, or
//! [`LONGEST`] passes. Live clients and the stored history see one order.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use super::{AcpEvent, WsRelaySink};

/// A message with no chunk for this long counts as ended.
pub(super) const QUIET: Duration = Duration::from_millis(1500);
/// The longest a record waits.
pub(super) const LONGEST: Duration = Duration::from_secs(8);
const MAX_TRACKED: usize = 256;

#[derive(Default)]
pub(crate) struct SteerAfter(Mutex<HashMap<String, Stream>>);

struct Stream {
    message: String,
    last: Instant,
    waiting: Vec<Value>,
    since: Instant,
}

impl Stream {
    fn due(&self) -> Instant {
        (self.last + QUIET).min(self.since + LONGEST)
    }
}

/// What an event means for the streaming message.
enum Seen<'a> {
    Chunk(&'a str),
    Ends,
    Passes,
}

fn seen(event: &AcpEvent) -> Seen<'_> {
    let payload = &event.payload;
    let field = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    };
    match event.type_.strip_prefix("acp:").unwrap_or(event.type_) {
        "message_chunk" if field("parentToolCallId").is_some() => Seen::Passes,
        "message_chunk" => field("messageId").map_or(Seen::Ends, Seen::Chunk),
        "tool_call"
        | "prompt_complete"
        | "session_closed"
        | "agent_error"
        | "agent_switch"
        | "permission_request"
        | "question_request"
        | "elicitation_request" => Seen::Ends,
        "agent_working" if payload.get("working") == Some(&Value::Bool(false)) => Seen::Ends,
        _ => Seen::Passes,
    }
}

impl WsRelaySink {
    /// Note `event` before it is published, and record the steers that
    /// waited for the message it ends.
    pub(super) fn steer_after_sees(&self, event: &AcpEvent) {
        let Some(sid) = event.sid.as_deref() else {
            if matches!(event.type_, "acp:agent_disconnected" | "acp:agent_crashed") {
                let mut streams = self.steer_holds.after.0.lock();
                for (sid, stream) in streams.drain() {
                    self.record_steers(&sid, stream.waiting);
                }
            }
            return;
        };
        let seen = seen(event);
        if matches!(seen, Seen::Passes) {
            return;
        }
        let mut streams = self.steer_holds.after.0.lock();
        match seen {
            Seen::Chunk(message) => {
                let now = Instant::now();
                if let Some(stream) = streams.get_mut(sid) {
                    if stream.message == message {
                        stream.last = now;
                        return;
                    }
                }
                if let Some(stream) = streams.remove(sid) {
                    self.record_steers(sid, stream.waiting);
                }
                if streams.len() >= MAX_TRACKED {
                    streams
                        .retain(|_, s| !s.waiting.is_empty() || now.duration_since(s.last) < QUIET);
                }
                streams.insert(
                    sid.to_owned(),
                    Stream {
                        message: message.to_owned(),
                        last: now,
                        waiting: Vec::new(),
                        since: now,
                    },
                );
            }
            Seen::Ends => {
                if let Some(stream) = streams.remove(sid) {
                    self.record_steers(sid, stream.waiting);
                }
            }
            Seen::Passes => {}
        }
    }

    /// Whether `event` ends the message that streams in its session.
    pub(super) fn steer_after_ended_by(&self, event: &AcpEvent) -> bool {
        match seen(event) {
            Seen::Ends => true,
            Seen::Passes => false,
            Seen::Chunk(message) => event.sid.as_deref().is_some_and(|sid| {
                self.steer_holds
                    .after
                    .0
                    .lock()
                    .get(sid)
                    .is_some_and(|s| s.message != message)
            }),
        }
    }

    /// A new prompt begins: what waited belongs before it.
    pub(super) fn steer_after_ends(&self, sid: &str) {
        let mut streams = self.steer_holds.after.0.lock();
        if let Some(stream) = streams.remove(sid) {
            self.record_steers(sid, stream.waiting);
        }
    }

    fn record_steers(&self, sid: &str, waiting: Vec<Value>) {
        for record in waiting {
            self.record_user_steer(sid, record);
        }
    }

    /// Record `steer` now, or after the message that streams in `sid`.
    pub(super) fn record_steer_after(self: &Arc<Self>, sid: &str, steer: Value) {
        let mut streams = self.steer_holds.after.0.lock();
        let now = Instant::now();
        let runtime = tokio::runtime::Handle::try_current().ok();
        let stream = streams
            .get_mut(sid)
            .filter(|s| !s.waiting.is_empty() || now.duration_since(s.last) < QUIET);
        let (Some(stream), Some(runtime)) = (stream, runtime) else {
            streams.remove(sid);
            self.record_user_steer(sid, steer);
            return;
        };
        stream.waiting.push(steer);
        if stream.waiting.len() > 1 {
            return;
        }
        stream.since = now;
        tracing::debug!(
            "[acp-opencode] a steer waits for the streaming message in session {}",
            crate::logging::redact_session_id(sid)
        );
        let relay = Arc::downgrade(self);
        let sid = sid.to_owned();
        runtime.spawn(async move {
            let mut wait = QUIET;
            loop {
                tokio::time::sleep(wait).await;
                let Some(relay) = relay.upgrade() else { return };
                let mut streams = relay.steer_holds.after.0.lock();
                let Some(stream) = streams.get_mut(&sid).filter(|s| s.since == now) else {
                    return;
                };
                let left = stream.due().saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let waiting = std::mem::take(&mut stream.waiting);
                    relay.record_steers(&sid, waiting);
                    return;
                }
                wait = left;
            }
        });
    }
}

#[cfg(test)]
#[path = "steer_after_tests.rs"]
mod tests;
