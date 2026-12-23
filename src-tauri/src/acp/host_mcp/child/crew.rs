//! The `crew_hand_off` tool: forwards the input to the parent and returns
//! its JSON reply.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::crew_tools::{HandOffInput, HAND_OFF_DESCRIPTION, HAND_OFF_LATE};
use crate::acp::host_mcp::{FrameKind, FrameRequest};

/// The host only stores the hand-off before it answers.
const ROUND_TRIP: std::time::Duration = std::time::Duration::from_secs(20);

#[tool_router(router = crew_tool_router, vis = "pub(super)")]
impl TermulPlanServer {
    #[tool(
        name = "crew_hand_off",
        description = HAND_OFF_DESCRIPTION,
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false)
    )]
    async fn crew_hand_off(&self, Parameters(input): Parameters<HandOffInput>) -> CallToolResult {
        let request = FrameRequest {
            crew_hand_off: Some(input),
            ..self.frame(FrameKind::Crew)
        };
        self.text_call_or("crew_hand_off", request, ROUND_TRIP, HAND_OFF_LATE)
            .await
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
