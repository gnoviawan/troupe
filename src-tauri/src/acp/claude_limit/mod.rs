//! The host acts when a managed Claude chat reaches its account's plan limit,
//! with or without a client connected: it moves that chat alone to the
//! signed-in account with the most room and continues it there, or continues
//! it when the limit resets. The renderer only shows what happened
//! (`acp:claude_limit_action`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub(crate) use crate::acp::limit_runtime::{Deciding, LimitedAccounts, TurnClock, Undecided};

use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

use crate::acp::claude_accounts::usage::ClaudeRateLimit;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::events::{EVENT_AGENT_DISCONNECTED, EVENT_USAGE_UPDATE};
use crate::acp::AcpManager;
use crate::web::sink::{AcpEvent, EventSink};
use crate::web::WsRelaySink;

pub mod decide;
mod relaunch;
pub(crate) mod schedule;
pub(crate) mod supervisor;
mod windows;

pub const CLAUDE_CONFIG_ID: &str = "acp-registry:claude-acp";

pub const RESUME_GRACE: Duration = Duration::from_secs(15);

const SCHEDULE_FILE: &str = "claude-limit-resumes.json";

pub(crate) enum Input {
    Limit {
        agent_id: AgentId,
        session_id: SessionId,
        limit: ClaudeRateLimit,
        undecided: Undecided,
    },
    SetResume {
        session_id: SessionId,
        at: Option<SystemTime>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// The chat started turn `seq` of the [`TurnClock`]. Sent from the driver
    /// before the agent sees the prompt, so it arrives ahead of any limit
    /// that turn reaches.
    TurnStarted { session_id: SessionId, seq: u64 },
    /// The chat was closed, or deleted with its log.
    Closed {
        session_id: SessionId,
        deleted: bool,
    },
    /// The agent stopped (killed, reaped or crashed).
    AgentStopped { agent_id: AgentId },
}

#[derive(Clone)]
pub struct ClaudeLimitHandle {
    tx: mpsc::UnboundedSender<Input>,
    clock: Arc<TurnClock>,
    limited: Arc<LimitedAccounts>,
    deciding: Arc<Deciding>,
}

pub struct ClaudeLimitInbox {
    pub(crate) rx: mpsc::UnboundedReceiver<Input>,
    pub(crate) clock: Arc<TurnClock>,
    pub(crate) limited: Arc<LimitedAccounts>,
}

impl ClaudeLimitHandle {
    #[must_use]
    pub fn channel() -> (Self, ClaudeLimitInbox) {
        let (tx, rx) = mpsc::unbounded_channel();
        let clock = Arc::new(TurnClock::default());
        let limited = Arc::new(LimitedAccounts::default());
        (
            Self {
                tx,
                clock: Arc::clone(&clock),
                limited: Arc::clone(&limited),
                deciding: Arc::default(),
            },
            ClaudeLimitInbox { rx, clock, limited },
        )
    }

    /// The event sink that forwards limit signals. Add it to the manager's
    /// sinks.
    #[must_use]
    pub fn sink(&self) -> Arc<dyn EventSink> {
        Arc::new(LimitSignalSink {
            tx: self.tx.clone(),
            deciding: Arc::clone(&self.deciding),
        })
    }

    /// A person has the chat continue at `at`, or cancels its scheduled resume
    /// with `None`. A job of a teammate does not go on by itself then either.
    pub async fn set_resume(
        &self,
        session_id: SessionId,
        at: Option<SystemTime>,
    ) -> Result<(), String> {
        let cancelled = at.is_none().then(|| session_id.0.clone());
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Input::SetResume {
                session_id,
                at,
                reply,
            })
            .map_err(|_| "the Claude limit supervisor is not running".to_string())?;
        answer
            .await
            .map_err(|_| "the Claude limit supervisor stopped".to_string())??;
        if let Some(chat) = cancelled {
            crate::crew::rooms::will_not_resume(&chat);
        }
        Ok(())
    }

    /// The supervisor was told that the chat reached a limit, and is not done
    /// with it.
    #[must_use]
    pub(crate) fn is_deciding(&self, chat: &str) -> bool {
        self.deciding.is_on(chat)
    }

    /// The Accounts the supervisor saw reach a limit, and when each resets.
    #[must_use]
    pub(crate) fn limited_until(&self) -> HashMap<String, SystemTime> {
        self.limited.snapshot()
    }

    /// A turn of the chat started: its scheduled resume no longer applies.
    pub fn turn_started(&self, session_id: SessionId) {
        let seq = self.clock.start(&session_id.0);
        let _ = self.tx.send(Input::TurnStarted { session_id, seq });
    }

    /// The chat closed, or was deleted with its log: drop its scheduled
    /// resume.
    pub fn chat_closed(&self, session_id: SessionId, deleted: bool) {
        let _ = self.tx.send(Input::Closed {
            session_id,
            deleted,
        });
    }
}

struct LimitSignalSink {
    tx: mpsc::UnboundedSender<Input>,
    deciding: Arc<Deciding>,
}

impl EventSink for LimitSignalSink {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == EVENT_AGENT_DISCONNECTED {
            if let Some(agent_id) = event.payload.get("agentId").and_then(|id| id.as_str()) {
                let _ = self.tx.send(Input::AgentStopped {
                    agent_id: AgentId(agent_id.to_string()),
                });
            }
            return;
        }
        if event.type_ != EVENT_USAGE_UPDATE {
            return;
        }
        let Some(limit) = event
            .payload
            .get("limitReached")
            .and_then(|value| serde_json::from_value::<ClaudeRateLimit>(value.clone()).ok())
        else {
            return;
        };
        if !limit.blocks_chat() {
            return;
        }
        let text = |key: &str| event.payload.get(key)?.as_str().map(str::to_string);
        let (Some(agent_id), Some(session_id)) = (text("agentId"), text("sessionId")) else {
            return;
        };
        let undecided = self.deciding.begin(&session_id);
        let _ = self.tx.send(Input::Limit {
            agent_id: AgentId(agent_id),
            session_id: SessionId(session_id),
            limit,
            undecided,
        });
    }
}

pub fn start(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    handle: ClaudeLimitHandle,
    inbox: ClaudeLimitInbox,
    runtime: &tokio::runtime::Handle,
) {
    let path = acp
        .claude_agent()
        .state_dir()
        .map(|dir| dir.join(SCHEDULE_FILE));
    acp.set_claude_limit(handle);
    let ClaudeLimitInbox { rx, clock, limited } = inbox;
    let supervisor = supervisor::Supervisor::new(
        Arc::clone(acp),
        Arc::clone(relay),
        schedule::Schedule::load(path),
        RESUME_GRACE,
        clock,
        limited,
    );
    runtime.spawn(supervisor.run(rx));
    log::info!("[claude-limit] supervisor started");
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountRef {
    pub id: String,
    pub name: String,
}

/// Payload of `acp:claude_limit_action`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeLimitActionEvent {
    pub session_id: String,
    pub project_id: String,
    #[serde(flatten)]
    pub action: ClaudeLimitAction,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ClaudeLimitAction {
    /// The chat continues on `to`, in a new agent.
    #[serde(rename_all = "camelCase")]
    Switched {
        from: AccountRef,
        to: AccountRef,
        from_agent_id: String,
        new_agent_id: String,
    },
    /// The chat continues at `at`, epoch milliseconds.
    ResumeScheduled {
        at: i64,
    },
    ResumeCancelled,
    #[serde(rename_all = "camelCase")]
    Resumed {
        from_agent_id: Option<String>,
        new_agent_id: String,
    },
    Failed {
        reason: String,
    },
}

#[must_use]
pub fn window_name(kind: Option<&str>) -> &'static str {
    match kind {
        Some("five_hour") => "5-hour",
        Some("seven_day") => "weekly",
        Some("seven_day_opus") => "Opus weekly",
        Some("seven_day_sonnet") => "Sonnet weekly",
        _ => "usage",
    }
}

#[must_use]
pub fn switch_notice(from: &str, to: &str, window: &str) -> String {
    format!(
        "Troupe moved this chat from Claude account {from} to {to} because {from} reached its \
         {window} limit. Continue the task you were working on. Subagents and background \
         commands that were running before the switch were stopped; restart the ones that are \
         still needed."
    )
}

#[must_use]
pub fn resume_notice(account: &str, window: &str, reset: &str) -> String {
    format!(
        "Troupe continued this chat because the {window} limit of Claude account {account} \
         reset at {reset}. Continue the task you were working on. Subagents and background \
         commands that were running when the limit was reached may have stopped; restart the \
         ones that are still needed."
    )
}

#[cfg(test)]
#[path = "real_loop_tests.rs"]
pub(crate) mod real_loop_tests;

#[cfg(test)]
mod prompt_error_tests;
