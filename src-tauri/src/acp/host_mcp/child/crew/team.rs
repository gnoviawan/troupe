//! The `crew_team_propose` tool: forwards the input to the parent and returns
//! its reply.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::crew_team::{TeamInput, DESCRIPTION, LATE};
use crate::acp::host_mcp::{FrameKind, FrameRequest};

/// The host saves the proposal before it answers.
const ROUND_TRIP: std::time::Duration = std::time::Duration::from_secs(20);

#[tool_router(router = team_tool_router, vis = "pub(in crate::acp::host_mcp::child)")]
impl TermulPlanServer {
    // Closed: it only puts a card in the chat, and nothing of the team is there
    // before a person presses that.
    #[tool(
        name = "crew_team_propose",
        description = DESCRIPTION,
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false)
    )]
    async fn crew_team_propose(&self, Parameters(input): Parameters<TeamInput>) -> CallToolResult {
        let request = FrameRequest {
            crew_team: Some(input),
            ..self.frame(FrameKind::CrewTeam)
        };
        self.text_call_or("crew_team_propose", request, ROUND_TRIP, LATE)
            .await
    }
}

#[cfg(test)]
#[path = "team_tests.rs"]
mod tests;
