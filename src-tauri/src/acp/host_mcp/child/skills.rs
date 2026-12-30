//! The `crew_skill_read`, `crew_skill_save` and `crew_note_change` tools: forward the input to the
//! parent and return its reply.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::skill_tools::{
    NoteChangeInput, SkillCall, SkillReadInput, SkillSaveInput, NOTE_DESCRIPTION, NOTE_LATE,
    READ_DESCRIPTION, READ_LATE, SAVE_DESCRIPTION, SAVE_LATE,
};
use crate::acp::host_mcp::{FrameKind, FrameRequest};

/// The host only reads or writes one small file before it answers.
const ROUND_TRIP: std::time::Duration = std::time::Duration::from_secs(20);

#[tool_router(router = skills_tool_router, vis = "pub(super)")]
impl TermulPlanServer {
    #[tool(
        name = "crew_skill_read",
        description = READ_DESCRIPTION,
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn crew_skill_read(
        &self,
        Parameters(input): Parameters<SkillReadInput>,
    ) -> CallToolResult {
        let request = self.skill_frame(SkillCall::Read(input));
        self.text_call_or("crew_skill_read", request, ROUND_TRIP, READ_LATE)
            .await
    }

    // Not destructive although it changes a skill: the host keeps the words
    // from before, and the user takes a change back with one press.
    #[tool(
        name = "crew_skill_save",
        description = SAVE_DESCRIPTION,
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false)
    )]
    async fn crew_skill_save(
        &self,
        Parameters(input): Parameters<SkillSaveInput>,
    ) -> CallToolResult {
        let request = self.skill_frame(SkillCall::Save(input));
        self.text_call_or("crew_skill_save", request, ROUND_TRIP, SAVE_LATE)
            .await
    }

    // Not destructive although it can drop a note: the host keeps the words, and
    // the user takes the change back with one press.
    #[tool(
        name = "crew_note_change",
        description = NOTE_DESCRIPTION,
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = false)
    )]
    async fn crew_note_change(
        &self,
        Parameters(input): Parameters<NoteChangeInput>,
    ) -> CallToolResult {
        let request = self.skill_frame(SkillCall::Note(input));
        self.text_call_or("crew_note_change", request, ROUND_TRIP, NOTE_LATE)
            .await
    }

    fn skill_frame(&self, call: SkillCall) -> FrameRequest {
        FrameRequest {
            crew_skill: Some(call),
            ..self.frame(FrameKind::CrewSkill)
        }
    }
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
