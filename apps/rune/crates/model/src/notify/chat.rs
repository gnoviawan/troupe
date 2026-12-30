//! Agent chat notifications: a finished turn, a waiting permission, a waiting question. Port
//! of `lib/agent-chat-notify.ts` ([`decide`]) and of the deferred-finish bookkeeping in
//! `hooks/use-agent-chat-notification.ts` ([`ChatNotifier`]).
//!
//! The first snapshot is silent, so chats already waiting at startup do not ping. A later
//! turn end pings only for a finished turn (a notifiable stop reason) with an empty prompt
//! queue. A new permission or question pings once. A turn that ends with a background
//! command still running is not finished: its ping waits until the chat has been idle with
//! no background command for [`DEFERRED_FINISH_SETTLE`] seconds. Nothing pings for the chat
//! the user is looking at (its tab is active and the window has focus).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{Notice, Target, clean};
use crate::acp;

/// `DEFERRED_FINISH_SETTLE_MS`: how long a chat stays idle after its last background command
/// ends before its deferred "finished" ping goes out.
pub const DEFERRED_FINISH_SETTLE: f64 = 5.0;

/// `NOTIFIABLE_STOP_REASONS`.
const NOTIFIABLE_STOP_REASONS: [&str; 4] = ["end_turn", "refusal", "max_tokens", "max_turn_requests"];

/// `isNotifiableStopReason`: a turn that ended with something to look at (not a cancel).
pub fn is_notifiable_stop_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| NOTIFIABLE_STOP_REASONS.contains(&reason))
}

/// Whether a turn ended with an error. Such an end pings only where [`Session::tells_failure`] says so.
pub fn is_failure(reason: Option<&str>) -> bool {
    matches!(reason, Some("error" | "timeout" | "crashed"))
}

/// `AgentChatNotifySession`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub project_id: String,
    pub ephemeral: bool,
    pub busy: bool,
    pub queue_length: usize,
    pub turn_end_seq: u64,
    pub stop_reason: Option<String>,
    /// A command the agent left running in the background has not ended.
    pub background_running: bool,
    /// A failed turn pings too: this is the chat of a teammate, whom somebody waits for. The React
    /// client has no such chats.
    pub tells_failure: bool,
}

impl Session {
    /// `sessionCanNotify`: a saved chat with a project.
    fn can_notify(&self) -> bool {
        !self.ephemeral && !self.project_id.is_empty()
    }

    /// Whether the last turn ended in a way that pings.
    fn end_pings(&self) -> bool {
        let reason = self.stop_reason.as_deref();
        is_notifiable_stop_reason(reason) || self.tells_failure && is_failure(reason)
    }

    fn idle(&self) -> bool {
        !self.busy && !self.background_running && self.queue_length == 0
    }
}

/// `AgentChatNotifyRequest`: a waiting permission or question, by its own id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub session_id: String,
}

/// `AgentChatNotifySnapshot`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub sessions: BTreeMap<String, Session>,
    pub permissions: Vec<Request>,
    pub questions: Vec<Request>,
    /// The active agent-chat tab while the window has focus; otherwise none.
    pub viewing_session_id: Option<String>,
    pub notify_turn_finished: bool,
    pub notify_needs_you: bool,
    /// Sessions whose finished ping waits on a background command.
    pub deferred_finishes: BTreeSet<String>,
}

/// `AgentChatNotifyEvent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    TurnFinished { session_id: String, deferred: bool },
    TurnFinishDeferred { session_id: String },
    NeedsApproval { session_id: String, request_id: String },
    HasQuestion { session_id: String, question_id: String },
}

impl Event {
    pub fn session_id(&self) -> &str {
        match self {
            Event::TurnFinished { session_id, .. }
            | Event::TurnFinishDeferred { session_id }
            | Event::NeedsApproval { session_id, .. }
            | Event::HasQuestion { session_id, .. } => session_id,
        }
    }
}

/// `decideAgentChatNotifications`: the events between two snapshots.
pub fn decide(prev: Option<&Snapshot>, next: &Snapshot) -> Vec<Event> {
    let Some(prev) = prev else { return Vec::new() };
    let mut events = Vec::new();

    if next.notify_turn_finished {
        for (session_id, session) in &next.sessions {
            let prev_seq = prev.sessions.get(session_id).map_or(0, |s| s.turn_end_seq);
            if session.turn_end_seq <= prev_seq
                || !session.can_notify()
                || session.busy
                || session.queue_length > 0
                || !session.end_pings()
                || next.viewing_session_id.as_deref() == Some(session_id.as_str())
            {
                continue;
            }
            if session.background_running {
                events.push(Event::TurnFinishDeferred { session_id: session_id.clone() });
                continue;
            }
            events.push(Event::TurnFinished { session_id: session_id.clone(), deferred: false });
        }

        for session_id in &next.deferred_finishes {
            let Some(session) = next.sessions.get(session_id) else { continue };
            if events.iter().any(|event| event.session_id() == session_id) || !session.idle() {
                continue;
            }
            events.push(Event::TurnFinished { session_id: session_id.clone(), deferred: true });
        }
    }

    if next.notify_needs_you {
        let viewing = |session_id: &str| next.viewing_session_id.as_deref() == Some(session_id);
        let notifiable = |session_id: &str| next.sessions.get(session_id).is_some_and(Session::can_notify);
        let seen: BTreeSet<&str> = prev.permissions.iter().map(|r| r.id.as_str()).collect();
        for permission in &next.permissions {
            if seen.contains(permission.id.as_str()) || !notifiable(&permission.session_id) || viewing(&permission.session_id) {
                continue;
            }
            events.push(Event::NeedsApproval {
                session_id: permission.session_id.clone(),
                request_id: permission.id.clone(),
            });
        }
        let seen: BTreeSet<&str> = prev.questions.iter().map(|r| r.id.as_str()).collect();
        for question in &next.questions {
            if seen.contains(question.id.as_str()) || !notifiable(&question.session_id) || viewing(&question.session_id) {
                continue;
            }
            events.push(Event::HasQuestion {
                session_id: question.session_id.clone(),
                question_id: question.id.clone(),
            });
        }
    }

    events
}

/// What one [`ChatNotifier::step`] decided.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The notifications to post now.
    pub send: Vec<Event>,
    /// Finished turns whose ping now waits on a background command (logged by the app).
    pub deferred: Vec<String>,
}

/// The hook's state across snapshots: the previous snapshot, the finished turns waiting on a
/// background command, and their settle timers (due times on the caller's clock).
#[derive(Clone, Debug, Default)]
pub struct ChatNotifier {
    prev: Option<Snapshot>,
    deferred: BTreeSet<String>,
    settle: BTreeMap<String, f64>,
}

impl ChatNotifier {
    /// Reconciles the waiting finishes with `next`, fires the settle timers due by `now`, then
    /// compares `next` with the previous snapshot (the hook's `emit`, which runs on every store
    /// change).
    pub fn step(&mut self, mut next: Snapshot, now: f64) -> Step {
        let mut out = Step::default();
        let prev = self.prev.take();
        for session_id in self.deferred.clone() {
            let session = next.sessions.get(&session_id);
            let prev_seq = prev.as_ref().and_then(|p| p.sessions.get(&session_id)).map_or(0, |s| s.turn_end_seq);
            // A newer turn end supersedes the waiting finish: a cancel drops it, and `decide`
            // judges a newer finish on its own (deferring it again if a command still runs).
            let superseded = session.is_some_and(|s| s.turn_end_seq > prev_seq);
            match session {
                None => self.forget(&session_id),
                Some(_) if !next.notify_turn_finished || superseded => self.forget(&session_id),
                // Not idle (the agent woke up, a command or prompt came back): the next idle
                // stretch gets a full settle window.
                Some(s) if !s.idle() => {
                    self.settle.remove(&session_id);
                }
                Some(_) => {}
            }
        }
        self.fire_settled(&next, now, &mut out);
        next.deferred_finishes = self.deferred.clone();
        let events = decide(prev.as_ref(), &next);
        self.prev = Some(next);
        for event in events {
            match event {
                Event::TurnFinishDeferred { session_id } => {
                    self.deferred.insert(session_id.clone());
                    out.deferred.push(session_id);
                }
                Event::TurnFinished { session_id, deferred: true } => {
                    self.settle.entry(session_id).or_insert(now + DEFERRED_FINISH_SETTLE);
                }
                event => {
                    if let Event::TurnFinished { session_id, .. } = &event {
                        self.forget(session_id);
                    }
                    out.send.push(event);
                }
            }
        }
        out
    }

    /// The earliest settle timer, for the app's next wake.
    pub fn next_due(&self) -> Option<f64> {
        self.settle.values().copied().reduce(f64::min)
    }

    fn forget(&mut self, session_id: &str) {
        self.deferred.remove(session_id);
        self.settle.remove(session_id);
    }

    /// The settle timer's callback: a deferred finish still idle after the window pings.
    fn fire_settled(&mut self, now_snapshot: &Snapshot, now: f64, out: &mut Step) {
        let due: Vec<String> = self.settle.iter().filter(|(_, at)| **at <= now).map(|(id, _)| id.clone()).collect();
        for session_id in due {
            self.settle.remove(&session_id);
            if !self.deferred.contains(&session_id) {
                continue;
            }
            let Some(session) = now_snapshot.sessions.get(&session_id) else { continue };
            if !session.idle() {
                continue;
            }
            self.deferred.remove(&session_id);
            if !now_snapshot.notify_turn_finished || now_snapshot.viewing_session_id.as_deref() == Some(session_id.as_str()) {
                continue;
            }
            out.send.push(Event::TurnFinished { session_id, deferred: true });
        }
    }
}

/// `readSnapshot`'s ACP half: every session, its queue, its turn-end notice and its
/// background commands, and the waiting permissions and questions.
pub fn snapshot(
    acp: &acp::State,
    viewing_session_id: Option<String>,
    notify_turn_finished: bool,
    notify_needs_you: bool,
) -> Snapshot {
    let sessions = acp
        .sessions
        .iter()
        .map(|(session_id, session)| {
            let notice = acp.turn_end_notices.get(session_id);
            let background_running = session.background_commands.as_ref().is_some_and(|list| {
                list.get("agentId").and_then(Value::as_str) == Some(session.agent_id.as_str())
                    && list
                        .get("commands")
                        .and_then(Value::as_array)
                        .is_some_and(|commands| commands.iter().any(|c| c.get("state").and_then(Value::as_str) == Some("running")))
            });
            let entry = Session {
                project_id: session.rest.get("projectId").and_then(Value::as_str).unwrap_or_default().to_owned(),
                ephemeral: acp.is_ephemeral_session(session_id),
                busy: session.turn_busy(),
                queue_length: acp.prompt_queues.get(session_id).map_or(0, Vec::len),
                turn_end_seq: notice.and_then(|n| n.get("seq")).and_then(Value::as_f64).map_or(0, |seq| seq.max(0.0) as u64),
                stop_reason: notice.and_then(|n| n.get("stopReason")).and_then(Value::as_str).map(str::to_owned),
                background_running,
                tells_failure: false,
            };
            (session_id.clone(), entry)
        })
        .collect();
    Snapshot {
        sessions,
        permissions: acp
            .pending_permissions
            .values()
            .map(|p| Request { id: p.request_id.clone(), session_id: p.session_id.clone() })
            .collect(),
        questions: acp
            .pending_questions
            .values()
            .map(|q| Request { id: q.question_id.clone(), session_id: q.session_id.clone() })
            .collect(),
        viewing_session_id,
        notify_turn_finished,
        notify_needs_you,
        deferred_finishes: BTreeSet::new(),
    }
}

/// `notificationCopy`: the project's name (else "Troupe") over "<chat> — finished", "needs
/// approval" or "has a question"; a click opens the chat.
pub fn notice(event: &Event, project_name: Option<&str>, chat_title: Option<&str>) -> Notice {
    let title = clean(project_name.unwrap_or("Troupe"));
    let chat = clean(chat_title.filter(|t| !t.is_empty()).unwrap_or("Agent Chat"));
    let suffix = match event {
        Event::TurnFinished { .. } | Event::TurnFinishDeferred { .. } => "finished",
        Event::NeedsApproval { .. } => "needs approval",
        Event::HasQuestion { .. } => "has a question",
    };
    Notice { title, body: format!("{chat} — {suffix}"), target: Some(Target::Chat(event.session_id().to_owned())), id: None }
}
