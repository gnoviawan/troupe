//! The shared last-read marker (`useChatReadMarker`, `chat-read-sync.ts`): every shown chat
//! the host calls unread is reported read up to its newest turn end, so its "New activity"
//! dot clears on every surface. A hidden or unfocused window reads nothing. The host answers
//! on the `chat_activity` watch.

use std::collections::BTreeMap;

use model::chat_activity::TurnEnd;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

/// The wait before each resend of a point the host failed to take, in seconds
/// (`RETRY_DELAYS_MS`).
const RETRY_DELAYS: [f64; 3] = [1.0, 5.0, 15.0];

/// A resend waiting for its delay: its due time is set on the first tick after the failure.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Retry {
    session_id: String,
    point: TurnEnd,
    attempt: usize,
    due: Option<f64>,
}

/// What this client told the host it read.
#[derive(Default)]
pub struct ReadMarks {
    /// The newest point sent per chat: in flight, waiting for a resend, or answered.
    pub(crate) sent: BTreeMap<String, TurnEnd>,
    pub(crate) retries: Vec<Retry>,
    /// Points whose resends ran out, per chat, while it stays shown and attended. React's
    /// effect only runs again when something changes; Rune's marker runs every frame, so this
    /// keeps it from starting the resends over until the chat is shown again or a newer turn
    /// end arrives.
    pub(crate) exhausted: BTreeMap<String, TurnEnd>,
}

/// `isAfter`: no point yet, another epoch, or a later seq in the same one.
fn is_after(point: &TurnEnd, earlier: Option<&TurnEnd>) -> bool {
    earlier.is_none_or(|e| point.log_epoch != e.log_epoch || point.seq > e.seq)
}

impl State {
    /// `useChatReadMarker`: while the window is focused and on screen, reports each shown
    /// chat the host calls unread as read up to its turn end. A point already sent is not
    /// sent again.
    pub(crate) fn rail_read_marker(&mut self) {
        if !(self.notify.focused && self.notify.visible) {
            self.rail.read.exhausted.clear();
            return;
        }
        let viewing = self.viewing();
        self.rail.read.exhausted.retain(|id, _| viewing.contains(id));
        for session_id in viewing {
            let Some(point) = self.rail.live.activity.get(&session_id).filter(|r| r.unread).and_then(|r| r.turn_end.clone()) else {
                continue;
            };
            if !is_after(&point, self.rail.read.sent.get(&session_id))
                || self.rail.read.exhausted.get(&session_id) == Some(&point)
            {
                continue;
            }
            self.rail.read.exhausted.remove(&session_id);
            self.rail.read.sent.insert(session_id.clone(), point.clone());
            self.send_chat_read(session_id, point, 0);
        }
    }

    fn send_chat_read(&mut self, session_id: String, point: TurnEnd, attempt: usize) {
        let mut payload = json!({ "sessionId": session_id, "seq": point.seq });
        if !point.log_epoch.is_empty() {
            payload["logEpoch"] = Value::String(point.log_epoch.clone());
        }
        self.call(WsRequestType::MarkChatRead, payload, Pending::ChatRead { session_id, point, attempt });
    }

    /// The host's answer to `mark_chat_read`: a failure is logged and resent after a delay, a
    /// few times; once the resends run out, the next show (or a newer turn end) sends again.
    pub(crate) fn chat_read_replied(&mut self, session_id: String, point: TurnEnd, attempt: usize, result: Result<Option<Value>, WsError>) {
        let Err(e) = result else { return };
        log::warn!("[rail] mark_chat_read failed for a chat at seq {}: {}: {}", point.seq, e.code, e.message);
        if attempt == RETRY_DELAYS.len() {
            if self.rail.read.sent.get(&session_id) == Some(&point) {
                self.rail.read.sent.remove(&session_id);
                self.rail.read.exhausted.insert(session_id, point);
            }
            return;
        }
        self.rail.read.retries.push(Retry { session_id, point, attempt, due: None });
    }

    /// Mark all as read (the rail's View options): every chat the host calls unread is reported
    /// read up to its newest turn end (`markAllChatsRead`). A point already sent is not sent
    /// again. Returns how many chats it marked.
    pub(crate) fn mark_all_chats_read(&mut self) -> usize {
        let unread: Vec<(String, TurnEnd)> = self
            .rail
            .live
            .activity
            .sessions
            .iter()
            .filter(|(_, r)| r.unread)
            .filter_map(|(id, r)| Some((id.clone(), r.turn_end.clone()?)))
            .collect();
        log::info!("[rail] mark all read ({} chats)", unread.len());
        for (session_id, point) in &unread {
            if !is_after(point, self.rail.read.sent.get(session_id)) {
                continue;
            }
            self.rail.read.sent.insert(session_id.clone(), point.clone());
            self.send_chat_read(session_id.clone(), point.clone(), 0);
        }
        unread.len()
    }

    /// Whether any chat is unread (Mark all as read has something to do).
    pub(crate) fn any_unread_chat(&self) -> bool {
        self.rail.live.activity.sessions.values().any(|r| r.unread)
    }

    /// Resends the due retries, unless a newer point was sent or the host no longer calls the
    /// chat unread. The next resend's time, for the frame's wake.
    pub(crate) fn rail_read_tick(&mut self, now: f64) -> Option<f64> {
        for retry in &mut self.rail.read.retries {
            retry.due.get_or_insert(now + RETRY_DELAYS[retry.attempt]);
        }
        let (due, waiting): (Vec<Retry>, Vec<Retry>) =
            std::mem::take(&mut self.rail.read.retries).into_iter().partition(|r| r.due.is_some_and(|d| d <= now));
        self.rail.read.retries = waiting;
        for retry in due {
            if self.rail.read.sent.get(&retry.session_id) != Some(&retry.point) {
                continue;
            }
            if !self.rail.live.activity.get(&retry.session_id).is_some_and(|r| r.unread) {
                self.rail.read.sent.remove(&retry.session_id);
                continue;
            }
            log::info!("[rail] resending a chat read marker (attempt {})", retry.attempt + 1);
            self.send_chat_read(retry.session_id, retry.point, retry.attempt + 1);
        }
        self.rail.read.retries.iter().filter_map(|r| r.due).reduce(f64::min)
    }
}

#[cfg(test)]
#[path = "rail_read_tests.rs"]
mod tests;
