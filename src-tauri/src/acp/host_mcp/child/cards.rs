//! The `read_cards_guide` tool. It answers from the binary alone.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};

use super::TermulPlanServer;
use crate::acp::host_mcp::cards_guide::{read_guide, ReadCardsGuideInput, DESCRIPTION};

#[tool_router(router = cards_tool_router, vis = "pub(super)")]
impl TermulPlanServer {
    #[tool(
        name = "read_cards_guide",
        description = DESCRIPTION,
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn read_cards_guide(
        &self,
        Parameters(input): Parameters<ReadCardsGuideInput>,
    ) -> Result<String, String> {
        read_guide(input.topic.as_deref())
            .map(str::to_string)
            .inspect_err(|e| eprintln!("[host-mcp-child] read_cards_guide: {e}"))
    }
}
