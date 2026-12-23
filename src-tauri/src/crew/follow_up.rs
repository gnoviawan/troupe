//! Queue an edited draft through shared user-prompt admission once the old
//! turn finishes. A rejected tool does not necessarily finish its turn yet,
//! so a busy chat is retried, for at most [`MAX_WAIT`]. The outcome is
//! recorded on the request (`followUp`), so a prompt that never went out is
//! visible instead of silently dropped. The text stays in the request ledger
//! until then: after a restart [`resume_queued`] sends what was still queued,
//! under the same turn id, so a chat that already took it does not run it
//! again.
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::requests::{ApprovalRequest, FollowUp};
use super::store::now_ms;
use super::CrewStore;
use crate::acp::{AcpManager, SessionId};
use crate::web::prompt_turn::{accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

/// How long a busy chat is retried before the follow-up gives up.
pub const MAX_WAIT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_millis(250);
/// Longest wait between two looks for a chat that is not open yet.
const MAX_LOOK: Duration = Duration::from_secs(10);

pub fn edit_text(text: &str) -> String {
    format!("Use this version instead of what you drafted:\n\n{text}")
}

pub fn queue_edit(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>, store: Arc<CrewStore>, entry: ApprovalRequest, text: String) {
    tokio::spawn(async move { send(&acp, &relay, &store, &entry, &text).await; });
    log::info!("[crew-approvals] edited follow-up queued");
}

/// Boot: send each edit the last host still had queued, once its chat has a
/// live agent again. It opens no chat itself.
pub fn resume_queued(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &Arc<CrewStore>, handle: &tokio::runtime::Handle) {
    let queued = store.requests.queued_edits();
    if !queued.is_empty() {
        log::info!("[crew-approvals] {} edited follow-up(s) wait for their chat after the restart", queued.len());
    }
    for (entry, text) in queued {
        let (acp, relay, store) = (Arc::clone(acp), Arc::clone(relay), Arc::clone(store));
        handle.spawn(async move {
            if chat_opened(&acp, &entry).await {
                send(&acp, &relay, &store, &entry, &text).await;
            } else {
                log::warn!("[crew-approvals] edited follow-up gave up; its chat was not opened in time");
                store.requests.set_follow_up(&entry.request_id, FollowUp::NotDelivered);
            }
        });
    }
}

/// Wait until the request's chat has a live agent. False when the edit's time
/// is over first.
async fn chat_opened(acp: &AcpManager, entry: &ApprovalRequest) -> bool {
    let session_id = SessionId(entry.session_id.clone());
    let mut delay = RETRY;
    loop {
        if crate::acp::chat_turn::live_owner(acp, &session_id).await.is_some() { return true; }
        let left = entry.edit_deadline().unwrap_or(0).saturating_sub(now_ms());
        if left == 0 { return false; }
        tokio::time::sleep(delay.min(Duration::from_millis(left))).await;
        delay = (delay * 2).min(MAX_LOOK);
    }
}

/// Deliver the follow-up and record the outcome, which drops the saved text.
async fn send(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &CrewStore, entry: &ApprovalRequest, text: &str) {
    let outcome = deliver(acp, relay, entry, text, MAX_WAIT).await;
    if outcome == FollowUp::NotDelivered {
        log::warn!("[crew-approvals] edited follow-up was not delivered");
    }
    store.requests.set_follow_up(&entry.request_id, outcome);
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
            agent_id, session_id,
            content: blocks.clone(), record_content: blocks.clone(),
            turn_id: Some(format!("crew-edit-{}", entry.request_id)), origin: TurnOrigin::User,
        };
        match accept_prompt_turn(acp, relay, request).await {
            Ok(PromptAdmission::Running(running)) => {
                // The chat took it: say so now, not when a long turn ends.
                let acp = Arc::clone(acp);
                tokio::spawn(async move {
                    if complete_prompt_turn(&acp, running).await.is_err() {
                        log::warn!("[crew-approvals] edited follow-up turn failed");
                    }
                });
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
            Err(_) => {
                log::warn!("[crew-approvals] queued edited follow-up could not be admitted");
                return FollowUp::NotDelivered;
            }
        }
    }
}

#[cfg(test)]
#[path = "follow_up_tests.rs"]
mod tests;
