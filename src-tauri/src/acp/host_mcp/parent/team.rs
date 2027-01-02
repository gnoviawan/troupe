//! `CrewTeam` frames: a member suggests new teammates or a group. Logs hold ids
//! and codes, never who or what is suggested.

use serde_json::json;

use super::crew::refusal;
use super::HostPlanServer;
use crate::acp::host_mcp::crew_team::TeamInput;
use crate::acp::host_mcp::FrameReply;
use crate::crew::teams::{NotSuggested, Suggested};

const NOTE: &str = "The user now sees a card with this team. Nobody is hired yet. Finish your \
                    reply, and do not ask in words. You hear what the user decided.";
const WAITS: &str = "The card with this team still waits for the user. Do not suggest it again. \
                     Finish your reply.";

impl HostPlanServer {
    /// `crew_team_propose` from the chat `session_id`.
    pub(super) async fn suggest_team(
        &self,
        agent_id: &str,
        session_id: &str,
        input: Option<TeamInput>,
    ) -> FrameReply {
        let Some(input) = input else {
            return FrameReply::err("a frame about a team needs people or a group");
        };
        // With more than one chat at work nobody can say under which answer the
        // card belongs.
        let suggested = if self.is_only_one_at_work(agent_id, session_id) {
            suggest(session_id, input).await
        } else {
            Err(NotSuggested {
                code: "no_turn",
                message: "Troupe cannot tell which chat this is for, so nothing was suggested; \
                          say in your reply which people are missing"
                    .to_string(),
            })
        };
        match suggested {
            Ok(suggested) => FrameReply::ok_with(json!({
                "proposalId": suggested.proposal.id,
                "note": if suggested.waited { WAITS } else { NOTE },
            })),
            Err(NotSuggested { code, message }) => {
                let session = crate::logging::redact_session_id(session_id);
                log::warn!("[host-mcp] crew_team_propose refused for session {session}: {code}");
                refusal(code, &message)
            }
        }
    }
}

async fn suggest(chat: &str, input: TeamInput) -> Result<Suggested, NotSuggested> {
    let unavailable = || NotSuggested {
        code: "unavailable",
        message: "Crew is not available on this host".to_string(),
    };
    let crew = crate::crew::installed().ok_or_else(unavailable)?;
    let id = chat.to_string();
    // The disk may take a while, and this thread serves every chat.
    let suggested = tokio::task::spawn_blocking(move || crew.suggest_team(&id, input));
    let suggested = suggested.await.map_err(|_| {
        // Not the error: a panic's message can hold a text of the team.
        log::error!("[host-mcp] crew_team_propose stopped");
        unavailable()
    })??;
    // In a group the answer that the card stands under is never a quiet one.
    crate::crew::rooms::left_something_in(chat);
    Ok(suggested)
}

#[cfg(test)]
#[path = "team_tests.rs"]
mod tests;
