//! The `crew_hand_off`, `crew_look_back` and `crew_projects` tools: forward the input to the
//! parent and return its reply.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::crew_tools::{
    HandOffInput, LookBackInput, ProjectsInput, HAND_OFF_DESCRIPTION, HAND_OFF_LATE,
    LOOK_BACK_DESCRIPTION, LOOK_BACK_LATE, PROJECTS_DESCRIPTION, PROJECTS_LATE,
};
use crate::acp::host_mcp::{FrameKind, FrameRequest};

mod team;
mod until_done;

/// The host only stores the hand-off before it answers.
const ROUND_TRIP: std::time::Duration = std::time::Duration::from_secs(20);

#[tool_router(router = crew_tool_router, vis = "pub(super)")]
impl TermulPlanServer {
    // Closed although it reaches another agent: the host decides about each
    // hand-off itself, by the limits and by whom the member may ask, and what
    // the teammate then does is asked about by its own setting and its group's
    // (`crew::asking::before_turn`). A question here too would come at every
    // hand-off, for ever, and hold up the group while it waits.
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

    #[tool(
        name = "crew_look_back",
        description = LOOK_BACK_DESCRIPTION,
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn crew_look_back(&self, Parameters(input): Parameters<LookBackInput>) -> CallToolResult {
        let request = FrameRequest {
            crew_look_back: Some(input),
            ..self.frame(FrameKind::CrewLookBack)
        };
        self.text_call_or("crew_look_back", request, ROUND_TRIP, LOOK_BACK_LATE)
            .await
    }

    #[tool(
        name = "crew_projects",
        description = PROJECTS_DESCRIPTION,
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn crew_projects(&self, Parameters(input): Parameters<ProjectsInput>) -> CallToolResult {
        let request = FrameRequest {
            crew_projects: Some(input),
            ..self.frame(FrameKind::CrewProjects)
        };
        self.text_call_or("crew_projects", request, ROUND_TRIP, PROJECTS_LATE)
            .await
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
