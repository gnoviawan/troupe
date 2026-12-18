//! Mid-turn steering: a queued prompt sent into the running turn
//! (`steer_prompt`) instead of stopping the turn. Port of
//! `slices/prompt-steer.ts`, the steer branch of `sendQueuedPromptNow` and
//! `_onUserSteer` in `slices/transcript.ts`.
//!
//! The item waits in `book.send_now` with `steering` set while the steer is
//! out, so a turn end does not send it as a prompt behind the steer's back.
//! [`Event::SteerSettled`](super::Event::SteerSettled) decides what happens
//! to it.

use serde::Deserialize;
use serde_json::{Value, json};

use super::prompt::SendNow;
use super::types::{ChatMessage, Object, Role};
use super::wire_display::wire_blocks_to_display_with_skills;
use super::{Effect, Env, State, clamp};

/// `user_steer`: input the agent took into its running turn.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSteerEvent {
    pub session_id: String,
    #[serde(default)]
    pub steer_id: Option<String>,
    #[serde(default)]
    pub content: Option<Vec<Value>>,
}

/// What became of a steer (`SteerAttempt` in `prompt-steer.ts`, plus the
/// failure the TypeScript surfaces as a rejection).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SteerOutcome {
    /// The agent took it into the running turn. Done.
    Injected,
    /// No turn was running on the host: send it as a prompt.
    PromptRequired,
    /// The agent does not steer after all: stop the turn and send it.
    Unavailable,
    /// The command failed: the prompt goes back to the queue.
    Failed { message: String },
    /// The reply was lost or outcome-unknown: the steer may have landed. Held
    /// until its `user_steer` or its turn end, with no failure shown.
    Uncertain,
}

/// The `steer_prompt` command an [`Effect::SteerPrompt`] sent has settled.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteerSettled {
    pub session_id: String,
    pub outcome: SteerOutcome,
}

fn landed_key(session_id: &str, steer_id: &str) -> String {
    format!("{session_id}|{steer_id}")
}

/// `agentSupportsSteering`: the host copies the agent's `initialize`
/// `_meta.steering` onto its capabilities' `_meta`.
#[must_use]
pub fn supports_steering(capabilities: Option<&Value>) -> bool {
    capabilities
        .and_then(|caps| caps.get("_meta"))
        .and_then(|meta| meta.get("steering"))
        .and_then(|steering| steering.get("supported"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

impl State {
    /// `sessionCanSteer`: whether the session's agent takes input into its
    /// running turn.
    #[must_use]
    pub fn session_can_steer(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|session| {
            supports_steering(
                self.agents
                    .get(&session.agent_id)
                    .and_then(|agent| agent.get("capabilities")),
            )
        })
    }

    /// The steer branch of `sendQueuedPromptNow`: send `item` into the running
    /// turn and hold it until the reply settles.
    pub(crate) fn steer_queued_prompt(
        &mut self,
        session_id: &str,
        agent_id: String,
        item: Value,
        fx: &mut Vec<Effect>,
    ) {
        let mut blocks = item
            .get("blocks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // A read-only GitHub chat leads every dispatch with its guard, steers too.
        if let Some(guard) = self.read_only_guard(session_id) {
            blocks.insert(0, json!({ "type": "text", "text": guard }));
        }
        let steer_id = item.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        fx.push(Effect::SteerPrompt {
            agent_id,
            session_id: session_id.to_owned(),
            blocks,
            steer_id,
        });
        self.book
            .send_now
            .insert(session_id.to_owned(), SendNow { item, steering: true });
    }

    /// The steer's reply: done, send it as a prompt, stop and send, or put it
    /// back in the queue.
    pub(crate) fn on_steer_settled(&mut self, settled: SteerSettled, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let session_id = settled.session_id;
        let Some(pending) = self
            .book
            .send_now
            .get_mut(&session_id)
            .filter(|pending| pending.steering)
        else {
            return;
        };
        let label = match &settled.outcome {
            SteerOutcome::Injected => "injected",
            SteerOutcome::PromptRequired => "promptRequired",
            SteerOutcome::Unavailable => "unavailable",
            SteerOutcome::Failed { .. } => "failed",
            SteerOutcome::Uncertain => "uncertain",
        };
        fx.push(Effect::info(
            "acp-store:prompt-steer",
            format!("Steer into chat {session_id}: {label}"),
        ));
        // One answer per steer: forget that it landed either way.
        let steer_id = pending
            .item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let landed = self.book.landed_steers.remove(&landed_key(&session_id, &steer_id));
        match settled.outcome {
            SteerOutcome::Failed { .. } | SteerOutcome::Uncertain if landed => {
                // Its reply was lost but the host recorded it: done, not requeued.
                self.book.send_now.remove(&session_id);
                self.suppress_queue_flush.remove(&session_id);
                // A turn end while the steer was out skipped its flush.
                self.flush_next_queued_prompt(&session_id, env, fx);
            }
            SteerOutcome::Uncertain => {
                // Held out of the queue: no false failure, no second Steer.
                let item = self.book.send_now.remove(&session_id).map(|pending| pending.item);
                // A chat closed meanwhile discarded its queue: this goes with it.
                let closed = self
                    .sessions
                    .get(&session_id)
                    .is_none_or(|session| session.status == super::types::SessionStatus::Closed);
                if let Some(item) = item.filter(|_| !closed) {
                    self.book
                        .parked_steers
                        .entry(session_id.clone())
                        .or_default()
                        .push(item);
                }
                self.suppress_queue_flush.remove(&session_id);
                // A turn that already ended skipped its flush: the host sends
                // `user_steer` before the turn end, so this puts it back.
                self.flush_next_queued_prompt(&session_id, env, fx);
            }
            SteerOutcome::Injected => {
                self.book.send_now.remove(&session_id);
                self.suppress_queue_flush.remove(&session_id);
                // A turn end while the steer was out skipped its flush; a
                // no-op while the turn still runs.
                self.flush_next_queued_prompt(&session_id, env, fx);
            }
            SteerOutcome::PromptRequired => {
                pending.steering = false;
                self.resume_send_now(&session_id, env, fx);
            }
            SteerOutcome::Unavailable => {
                pending.steering = false;
                if let Some(session) = self.sessions.get(&session_id) {
                    fx.push(Effect::CancelPrompt {
                        agent_id: session.agent_id.clone(),
                        session_id: session_id.clone(),
                    });
                }
                self.resume_send_now(&session_id, env, fx);
            }
            SteerOutcome::Failed { message } => {
                let item = self.book.send_now.remove(&session_id).map(|pending| pending.item);
                if let Some(item) = item {
                    self.prompt_queues
                        .entry(session_id.clone())
                        .or_default()
                        .insert(0, item);
                }
                self.suppress_queue_flush.remove(&session_id);
                fx.push(Effect::warn(
                    "acp-store:prompt-steer",
                    format!("Steer into chat {session_id} failed: {message}"),
                ));
                fx.push(Effect::rejected(message));
            }
        }
    }

    /// `_onUserSteer`: a `steer:<steerId>` user bubble that leaves the turn
    /// state alone.
    pub(crate) fn on_user_steer(&mut self, event: UserSteerEvent, event_seq: Option<f64>, env: &mut Env<'_>) {
        let session_id = event.session_id;
        // The steer landed: a copy back in the queue (its reply was lost and
        // the send put it back) must not run again.
        if let Some(steer_id) = event.steer_id.as_deref().filter(|id| !id.is_empty()) {
            self.book.landed_steers.insert(landed_key(&session_id, steer_id));
            if let Some(parked) = self.book.parked_steers.get_mut(&session_id) {
                parked.retain(|item| item.get("id").and_then(Value::as_str) != Some(steer_id));
                if parked.is_empty() {
                    self.book.parked_steers.remove(&session_id);
                }
            }
            if let Some(queue) = self.prompt_queues.get_mut(&session_id) {
                queue.retain(|item| item.get("id").and_then(Value::as_str) != Some(steer_id));
            }
        }
        if self.book.history_covered(&session_id, event_seq) {
            return;
        }
        // A read-only chat's steer leads with its guard: off the display, kept
        // on the message like a prompt's.
        let (guard, blocks) = super::transcript::split_read_only_guard(event.content.unwrap_or_default());
        let content: Vec<Value> = wire_blocks_to_display_with_skills(blocks)
            .0
            .into_iter()
            .map(clamp::content_block)
            .collect();
        if content.is_empty() || !self.sessions.contains_key(&session_id) {
            return;
        }
        let id = event
            .steer_id
            .filter(|id| !id.is_empty())
            .map_or_else(|| env.new_id("msg"), |id| format!("steer:{id}"));
        if self
            .messages
            .get(&session_id)
            .is_some_and(|list| list.iter().any(|message| message.id == id))
        {
            return;
        }
        let seq = self.book.next_seq();
        let mut rest = Object::new();
        rest.insert("steered".into(), Value::Bool(true));
        self.messages.entry(session_id).or_default().push(ChatMessage {
            id,
            role: Role::User,
            blocks: content,
            streaming: false,
            timestamp: env.now,
            seq: Some(seq),
            host_seq: event_seq,
            message_id: None,
            read_only_guard: guard,
            rest,
        });
    }
}
