//! The `crew_until_done` tool: forwards the input to the parent and returns its
//! reply.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::crew_until_done::{UntilDoneInput, DESCRIPTION, LATE};
use crate::acp::host_mcp::{FrameKind, FrameRequest};

/// The host looks at the files and saves the job before it answers.
const ROUND_TRIP: std::time::Duration = std::time::Duration::from_secs(20);

#[tool_router(router = until_done_tool_router, vis = "pub(in crate::acp::host_mcp::child)")]
impl TermulPlanServer {
    // Closed: it changes a card in the member's own chat, and only the user's
    // words or a press let the member go on. What it then does is asked about
    // as ever.
    #[tool(
        name = "crew_until_done",
        description = DESCRIPTION,
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false)
    )]
    async fn crew_until_done(
        &self,
        Parameters(input): Parameters<UntilDoneInput>,
    ) -> CallToolResult {
        let request = FrameRequest {
            crew_until_done: Some(input),
            ..self.frame(FrameKind::CrewUntilDone)
        };
        self.text_call_or("crew_until_done", request, ROUND_TRIP, LATE)
            .await
    }
}

#[cfg(test)]
#[path = "until_done_tests.rs"]
mod tests;
