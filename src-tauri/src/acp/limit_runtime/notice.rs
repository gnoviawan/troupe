//! The turn with which a chat goes on after an account limit: how it is sent,
//! and what becomes of it when the chat does not take it.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::scrub;
use crate::acp::chat_turn::is_busy;
use crate::acp::claude_limit::schedule::ScheduledResume;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::PromptAcceptHook;
use crate::acp::AcpManager;
use crate::crew::asking::CannotAskWhy;
use crate::crew::PausedTurn;
use crate::logging::redact_session_id;
use crate::web::prompt_turn::{
    accept_host_turn, complete_prompt_turn, HostPart, PromptAdmission, PromptTurnError,
    PromptTurnRequest, TurnOrigin,
};
use crate::web::WsRelaySink;

/// The labels of [`send_notice`], which begin the ids of its turns.
const NOTICE_LABELS: [&str; 3] = ["claude-limit", "codex-limit", "antigravity-limit"];

/// Whether `turn_id` is that of a turn from [`send_notice`].
pub(crate) fn is_notice_turn(turn_id: &str) -> bool {
    NOTICE_LABELS.iter().any(|label| {
        turn_id
            .strip_prefix(label)
            .is_some_and(|rest| rest.starts_with('-'))
    })
}

/// Why a chat did not go on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotTaken {
    /// It is busy, or its agent just stopped. It may take the turn later.
    Later,
    /// Someone stopped the turn before the agent got it.
    Stopped,
    /// In words for a person. Another try would end the same.
    Refused(String),
}

/// Start the continuation turn and return once the agent accepted it, so a
/// client that waited for the move finds the chat busy on the new agent.
/// `on_taken` runs when the agent took it, before anything of the turn is
/// recorded, and not at all when it did not.
pub(crate) async fn send_notice(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    agent_id: &AgentId,
    session_id: &SessionId,
    notice: &str,
    label: &str,
    on_taken: Option<PromptAcceptHook>,
) -> Result<(), NotTaken> {
    debug_assert!(NOTICE_LABELS.contains(&label));
    let chat = redact_session_id(&session_id.0);
    let blocks = vec![ContentBlock::Text(TextContent::new(notice))];
    let request = PromptTurnRequest {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(format!("{label}-{}", uuid::Uuid::new_v4())),
        origin: TurnOrigin::Host,
    };
    let part = HostPart {
        on_taken,
        ..HostPart::default()
    };
    match accept_host_turn(acp, relay, request, part).await {
        Ok(PromptAdmission::Running(running)) => {
            let acp = Arc::clone(acp);
            let label = label.to_string();
            tokio::spawn(async move {
                match complete_prompt_turn(&acp, running).await {
                    Ok(reason) => {
                        log::info!("[{label}] chat {chat} continued; turn ended ({reason:?})")
                    }
                    Err(_) => log::warn!("[{label}] the continuation turn of chat {chat} failed"),
                }
            });
            Ok(())
        }
        Ok(PromptAdmission::Receipt(_)) => {
            log::info!("[{label}] chat {chat} continued");
            Ok(())
        }
        Err(error) => {
            log::warn!(
                "[{label}] the continuation prompt of chat {chat} was not taken ({})",
                error.kind()
            );
            Err(not_taken(error, session_id, label))
        }
    }
}

fn not_taken(error: PromptTurnError, session_id: &SessionId, label: &str) -> NotTaken {
    if is_busy(&error) {
        return NotTaken::Later;
    }
    match error {
        PromptTurnError::Busy { .. } | PromptTurnError::NotOwned => NotTaken::Later,
        PromptTurnError::Stopped => NotTaken::Stopped,
        PromptTurnError::Paused(paused) => NotTaken::Refused(paused_words(&paused)),
        PromptTurnError::Ended(_) => {
            NotTaken::Refused("This chat is over, so its work did not go on.".to_string())
        }
        // Also while a supervisor holds the chat for this very turn.
        PromptTurnError::CannotAsk(refusal) if refusal.why == CannotAskWhy::Reopening => {
            NotTaken::Later
        }
        PromptTurnError::CannotAsk(refusal) => NotTaken::Refused(refusal.to_string()),
        PromptTurnError::Failed(why) => {
            log::warn!(
                "[{label}] chat {} did not go on: {}",
                redact_session_id(&session_id.0),
                scrub(&why, session_id)
            );
            NotTaken::Refused(
                "The agent did not take up the work again. Send a message to continue.".to_string(),
            )
        }
    }
}

fn paused_words(paused: &PausedTurn) -> String {
    match paused {
        PausedTurn::Member { member } => {
            let name = crate::crew::installed()
                .and_then(|crew| Some(crew.state().member(member)?.name.clone()))
                .unwrap_or_else(|| "This teammate".to_string());
            format!("{name} is paused. Resume {name}, then send a message to continue.")
        }
        PausedTurn::Crew { .. } => {
            "Your crew is paused. Resume it, then send a message to continue.".to_string()
        }
    }
}

/// What a supervisor does about a chat that did not go on.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NextStep {
    /// Put this into its schedule and tell the clients when that is.
    TryAgain(ScheduledResume),
    /// Tell the clients that nothing is scheduled any more.
    Cancelled,
    /// Tell the clients why.
    Failed(String),
}

/// What comes after `resume`, whose turn with `notice` the chat did not take at
/// `now` (epoch seconds).
pub(crate) fn next_step(
    resume: ScheduledResume,
    notice: String,
    why: NotTaken,
    now: i64,
) -> NextStep {
    match why {
        NotTaken::Later => resume.again(notice, now).map_or_else(
            || {
                NextStep::Failed(
                    "This chat was busy for a whole day, so its work did not go on. Send a \
                     message to continue."
                        .to_string(),
                )
            },
            NextStep::TryAgain,
        ),
        NotTaken::Stopped => NextStep::Cancelled,
        NotTaken::Refused(reason) => NextStep::Failed(reason),
    }
}

#[cfg(test)]
#[path = "notice_tests.rs"]
mod tests;
