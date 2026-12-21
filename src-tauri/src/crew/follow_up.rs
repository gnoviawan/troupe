//! Queue an edited draft through shared user-prompt admission once the old
//! turn finishes. A rejected tool does not necessarily finish its turn yet.
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::requests::ApprovalRequest;
use crate::acp::{AcpManager, SessionId};
use crate::web::prompt_turn::{accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

pub fn edit_text(text: &str) -> String {
    format!("Use this version instead of what you drafted:\n\n{text}")
}

pub fn queue_edit(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>, entry: ApprovalRequest, text: String) {
    let blocks = vec![ContentBlock::Text(TextContent::new(edit_text(&text)))];
    tokio::spawn(async move {
        loop {
            let session_id = SessionId(entry.session_id.clone());
            let Some(agent_id) = crate::acp::chat_turn::live_owner(&acp, &session_id).await else {
                log::warn!("[crew-approvals] edited follow-up has no live chat owner");
                break;
            };
            let request = PromptTurnRequest {
                agent_id, session_id,
                content: blocks.clone(), record_content: blocks.clone(),
                turn_id: Some(format!("crew-edit-{}", entry.request_id)), origin: TurnOrigin::User,
            };
            match accept_prompt_turn(&acp, &relay, request).await {
                Ok(PromptAdmission::Running(running)) => {
                    if complete_prompt_turn(&acp, running).await.is_err() {
                        log::warn!("[crew-approvals] edited follow-up turn failed");
                    }
                    break;
                }
                Ok(PromptAdmission::Receipt(_)) => break,
                Err(error) if crate::acp::chat_turn::is_busy(&error) => {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                Err(_) => {
                    log::warn!("[crew-approvals] queued edited follow-up could not be admitted");
                    break;
                }
            }
        }
    });
    log::info!("[crew-approvals] edited follow-up queued");
}
