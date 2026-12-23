//! Queue an edited draft through shared user-prompt admission once the old
//! turn finishes. A rejected tool does not necessarily finish its turn yet,
//! so a busy chat is retried, for at most [`MAX_WAIT`]. The outcome is
//! recorded on the request (`followUp`), so a prompt that never went out is
//! visible instead of silently dropped.
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::requests::{ApprovalRequest, FollowUp};
use super::CrewStore;
use crate::acp::{AcpManager, SessionId};
use crate::web::prompt_turn::{accept_prompt_turn, complete_prompt_turn, tell_refused, PromptAdmission, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

/// How long a busy chat is retried before the follow-up gives up.
pub const MAX_WAIT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_millis(250);

pub fn edit_text(text: &str) -> String {
    format!("Use this version instead of what you drafted:\n\n{text}")
}

pub fn queue_edit(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>, store: Arc<CrewStore>, entry: ApprovalRequest, text: String) {
    tokio::spawn(async move {
        let outcome = deliver(&acp, &relay, &entry, &text, MAX_WAIT).await;
        if outcome == FollowUp::NotDelivered {
            log::warn!("[crew-approvals] edited follow-up was not delivered");
        }
        store.requests.set_follow_up(&entry.request_id, outcome);
    });
    log::info!("[crew-approvals] edited follow-up queued");
}

/// Send the follow-up, retrying a busy chat until `max_wait` has passed.
pub(crate) async fn deliver(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, entry: &ApprovalRequest, text: &str, max_wait: Duration) -> FollowUp {
    let blocks = vec![ContentBlock::Text(TextContent::new(edit_text(text)))];
    let deadline = tokio::time::Instant::now() + max_wait;
    loop {
        let session_id = SessionId(entry.session_id.clone());
        let Some(agent_id) = crate::acp::chat_turn::live_owner(acp, &session_id).await else {
            log::warn!("[crew-approvals] edited follow-up has no live chat owner");
            return FollowUp::NotDelivered;
        };
        let request = PromptTurnRequest {
            agent_id: agent_id.clone(), session_id: session_id.clone(),
            content: blocks.clone(), record_content: blocks.clone(),
            turn_id: Some(format!("crew-edit-{}", entry.request_id)), origin: TurnOrigin::User,
        };
        match accept_prompt_turn(acp, relay, request).await {
            Ok(PromptAdmission::Running(running)) => {
                if complete_prompt_turn(acp, running).await.is_err() {
                    log::warn!("[crew-approvals] edited follow-up turn failed");
                }
                return FollowUp::Delivered;
            }
            Ok(PromptAdmission::Receipt(_)) => return FollowUp::Delivered,
            Err(error) if crate::acp::chat_turn::is_busy(&error) => {
                if tokio::time::Instant::now() + RETRY > deadline {
                    log::warn!("[crew-approvals] chat stayed busy; edited follow-up gave up");
                    return FollowUp::NotDelivered;
                }
                tokio::time::sleep(RETRY).await;
            }
            Err(error) => {
                tell_refused(acp, &agent_id, &session_id, &error);
                log::warn!("[crew-approvals] queued edited follow-up could not be admitted");
                return FollowUp::NotDelivered;
            }
        }
    }
}
