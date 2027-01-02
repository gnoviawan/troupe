//! The child as the shared server of an OpenCode process
//! (`host_mcp::opencode`): each call runs on a copy that names its caller.

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{CallToolRequestParams, CallToolResponse};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer};
use serde_json::Value;

use super::{ChildConfig, TermulPlanServer};
use crate::acp::host_mcp::{opencode, session_instructions};

impl TermulPlanServer {
    pub(super) fn instructions(&self) -> String {
        if opencode::is_shared(&self.config.session_id) {
            opencode::instructions(self.config.cards)
        } else {
            session_instructions(self.config.cards)
        }
    }

    pub(super) async fn call_for(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if !opencode::is_shared(&self.config.session_id) {
            return self.tool_router.call(ToolCallContext::new(self, request, context)).await;
        }
        let caller = context.meta.get(opencode::CALLER_META).and_then(Value::as_str);
        let config = ChildConfig {
            session_id: opencode::with_caller(&self.config.session_id, caller),
            ..self.config.clone()
        };
        // The routes live in `self`; a route reads only the config of its service.
        let service = Self { config, tool_router: ToolRouter::new() };
        self.tool_router.call(ToolCallContext::new(&service, request, context)).await
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
