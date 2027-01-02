//! `ask_user` for agents that give up on a tool call after a fixed time.
//!
//! Codex ends an MCP call after 300 s. Before that the call returns "still
//! waiting" and the question stays open. The next `ask_user` of that session
//! with the same question takes it up again and gets the answer, also one
//! given between the two calls.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::oneshot;

use super::{outcome_reply, AskOutcome};
use crate::acp::config::AgentConfig;
use crate::acp::host_mcp::parent::HostPlanServer;
use crate::acp::host_mcp::{FrameReply, TermulAskUserInput};
use crate::acp::vendor::Vendor;
use crate::logging::redact_session_id;

/// Well inside Codex's 300 s.
const CODEX_LIMIT: Duration = Duration::from_secs(240);

/// A question and the end its outcome arrives at.
pub(super) struct OpenAsk {
    pub question_id: String,
    pub agent_id: String,
    pub session_id: String,
    pub card_session_id: String,
    pub asked: String,
    pub option_labels: Vec<String>,
    pub waiting: oneshot::Receiver<AskOutcome>,
}

#[derive(Default)]
pub(in crate::acp::host_mcp::parent) struct HeldAsks {
    /// How long one call of an agent may wait.
    limits: Mutex<HashMap<String, Duration>>,
    /// Questions no call waits for now. Taken after `pending_asks`.
    held: Mutex<Vec<OpenAsk>>,
}

fn plain(question: &str) -> String {
    question
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl HeldAsks {
    pub(super) fn limit(&self, agent_id: &str) -> Option<Duration> {
        self.limits.lock().get(agent_id).copied()
    }

    fn take_where(&self, gone: impl Fn(&OpenAsk) -> bool) -> Vec<OpenAsk> {
        let mut held = self.held.lock();
        let (taken, kept) = std::mem::take(&mut *held).into_iter().partition(gone);
        *held = kept;
        taken
    }

    pub(super) fn forget(&self, session_id: &str, agent_id: Option<&str>) {
        let gone = self.take_where(|ask| {
            ask.session_id == session_id && agent_id.is_none_or(|agent| ask.agent_id == agent)
        });
        if !gone.is_empty() {
            log::info!(
                "[host-mcp] dropped {} held ask_user question(s) of session {}",
                gone.len(),
                redact_session_id(session_id)
            );
        }
    }

    /// The held question `input` asks again: the one with its text, or else
    /// the session's only one when it offers the same choices.
    fn resume(
        &self,
        agent_id: &str,
        session_id: &str,
        input: &TermulAskUserInput,
    ) -> Option<OpenAsk> {
        let mut held = self.held.lock();
        let own: Vec<usize> = (0..held.len())
            .filter(|&at| held[at].agent_id == agent_id && held[at].session_id == session_id)
            .collect();
        let asked = plain(&input.question);
        let at = own
            .iter()
            .copied()
            .find(|&at| plain(&held[at].asked) == asked)
            .or_else(|| match own[..] {
                [only]
                    if !input.options.is_empty()
                        && held[only]
                            .option_labels
                            .iter()
                            .eq(input.options.iter().map(|o| &o.label)) =>
                {
                    Some(only)
                }
                _ => None,
            })?;
        Some(held.remove(at))
    }
}

pub(super) async fn limit_reached(limit: Option<Duration>) {
    match limit {
        Some(limit) => tokio::time::sleep(limit).await,
        None => std::future::pending().await,
    }
}

/// Neither `answers` nor `cancelled`, by which clients know an outcome.
fn still_waiting(asked: &str) -> FrameReply {
    FrameReply::ok_with(json!({
        "status": "still_waiting",
        "question": asked,
        "message": "The user has not answered yet. The question is still open on their screen. \
    Call ask_user again now with exactly the same question and options to keep waiting for the \
    answer. Do not end your turn and do not decide for the user.",
    }))
}

impl HostPlanServer {
    /// Bound each `ask_user` call of an agent that times tool calls out.
    pub(crate) fn limit_asks_of(&self, agent_id: &str, config: &AgentConfig) {
        if Vendor::of(config) == Some(Vendor::Codex) {
            self.held_asks
                .limits
                .lock()
                .insert(agent_id.to_string(), CODEX_LIMIT);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_ask_limit_for_tests(&self, agent_id: &str, limit: Duration) {
        self.held_asks
            .limits
            .lock()
            .insert(agent_id.to_string(), limit);
    }

    #[cfg(test)]
    pub(crate) fn ask_limit_for_tests(&self, agent_id: &str) -> Option<Duration> {
        self.held_asks.limit(agent_id)
    }

    pub(crate) fn forget_ask_limit(&self, agent_id: &str) {
        self.held_asks.limits.lock().remove(agent_id);
        self.drop_held_asks(agent_id, None);
    }

    pub(in crate::acp::host_mcp::parent) async fn ask_or_resume(
        &self,
        agent_id: &str,
        session_id: &str,
        card_session_id: &str,
        input: TermulAskUserInput,
        hung_up: impl Future<Output = ()>,
    ) -> FrameReply {
        if self.held_asks.limit(agent_id).is_some() && !input.question.trim().is_empty() {
            if let Some(open) = self.held_asks.resume(agent_id, session_id, &input) {
                log::info!(
                    "[host-mcp] ask_user took up its held question in session {}",
                    redact_session_id(session_id)
                );
                return self.await_answer(open, hung_up).await;
            }
        }
        self.ask_user(agent_id, session_id, card_session_id, input, hung_up)
            .await
    }

    /// End the call and keep its question.
    pub(super) async fn hold_ask(&self, open: OpenAsk) -> FrameReply {
        let mut open = {
            let pending = self.pending_asks.lock();
            if !pending.contains_key(&open.question_id)
                || self.held_asks.limit(&open.agent_id).is_none()
            {
                open
            } else {
                log::info!(
                "[host-mcp] ask_user in session {} returns before the agent's timeout; the question stays open",
                redact_session_id(&open.session_id)
            );
                let reply = still_waiting(&open.asked);
                self.held_asks.held.lock().push(open);
                return reply;
            }
        };
        // Answered or cancelled just now, or the agent went away.
        self.withdraw_ask(&open.agent_id, &open.card_session_id, &open.question_id);
        let outcome = (&mut open.waiting)
            .await
            .unwrap_or(AskOutcome::Cancelled);
        outcome_reply(&open, outcome)
    }

    /// Close the held questions of an agent, in one session or in all, where
    /// no turn end tells the clients.
    pub(in crate::acp::host_mcp::parent) fn drop_held_asks(
        &self,
        agent_id: &str,
        session_id: Option<&str>,
    ) {
        let gone = self.held_asks.take_where(|ask| {
            ask.agent_id == agent_id && session_id.is_none_or(|s| ask.session_id == s)
        });
        for ask in gone {
            self.withdraw_ask(&ask.agent_id, &ask.card_session_id, &ask.question_id);
        }
    }
}

#[cfg(test)]
#[path = "ask_hold_tests.rs"]
mod tests;
