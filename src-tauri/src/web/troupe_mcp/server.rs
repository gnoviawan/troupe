//! The Troupe MCP tools another AI app calls: read the projects, agents and
//! chats on this host and follow one chat's status and replies. Each call goes
//! through the host's [`ThreadControl`]. Results are JSON text; a refusal is
//! an error result whose text says what to do next.

use std::sync::Arc;
use std::time::Duration;

use std::net::SocketAddr;

use axum::extract::ConnectInfo;
use axum::http::request::Parts;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::{Extension, ToolCallContext};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, ListToolsResult, PaginatedRequestParams,
    ProtocolVersion, ResultType,
};
use rmcp::service::RequestContext;
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};

use super::clients::{self, Caller, Transport};
use crate::acp::thread_control::{StartThread, ThreadControl, ThreadControlError, MAX_STATUS_WAIT};
use crate::web::capabilities::{write_decision, WriteFlags};

/// What a connecting AI reads first: how the tools fit together.
pub const INSTRUCTIONS: &str = "Troupe runs AI coding agents in chats grouped by project. \
Use list_projects to find a project and list_threads to see its chats. \
get_thread_status tells you whether a chat is working, needs the user (a permission request \
or question waiting in Troupe), idle, or stopped, plus the start of its newest reply; pass \
wait_seconds to wait for a working chat to settle instead of calling it in a loop. \
read_thread returns the whole transcript in pages. start_thread starts a chat in a project and \
sends its first message; send_to_thread sends a follow-up once the chat is idle; cancel_thread \
stops the current turn. When a chat needs the user, list_pending_approvals shows what it asks; \
respond_approval answers only when the user turned that on in Troupe, otherwise tell the user to \
answer in Troupe. Keep answers to the user short: summarize the newest reply rather than reading \
whole transcripts aloud.";

#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
pub struct ListThreadsInput {
    /// Only chats of this project (a projectId from list_projects).
    #[serde(default)]
    pub project_id: Option<String>,
    /// How many chats, newest first: 20 by default, at most 50.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct ThreadStatusInput {
    /// The chat's threadId.
    pub thread_id: String,
    /// Wait up to this many seconds (at most 25) for a working chat to
    /// finish or need the user before answering. 0, the default, answers now.
    #[serde(default)]
    pub wait_seconds: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct StartThreadInput {
    /// The project to start the chat in (a projectId from list_projects).
    pub project_id: String,
    /// The first message to the agent.
    pub prompt: String,
    /// The agent to run (an agentId from list_agents). Leave it out to use
    /// the agent of the project's newest chat that ran a saved agent config.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// A short title for the chat list.
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct SendToThreadInput {
    /// The chat's threadId.
    pub thread_id: String,
    /// The message to send.
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct ThreadInput {
    /// The chat's threadId.
    pub thread_id: String,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct RespondApprovalInput {
    /// The requestId from list_pending_approvals.
    pub request_id: String,
    /// The optionId to choose, from the same request.
    pub option_id: String,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct ReadThreadInput {
    /// The chat's threadId.
    pub thread_id: String,
    /// How many messages to skip; 0, the default, starts at the oldest.
    #[serde(default)]
    pub offset: Option<u32>,
    /// How many messages to return: 50 by default, at most 200.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One connection's view of the tools. Cheap to clone: the factory makes one
/// per MCP session or stateless request.
#[derive(Clone)]
pub struct TroupeMcpServer {
    control: Arc<ThreadControl>,
    /// `None` on the desktop's own listener, where every caller is this
    /// computer's user; the shared router's write flags otherwise.
    writes: Option<WriteFlags>,
    tool_router: ToolRouter<Self>,
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_string())
}

fn refusal(tool: &str, error: &ThreadControlError) -> String {
    log::info!("[troupe-mcp] {tool} refused ({})", error.code());
    error.message()
}

#[tool_router]
impl TroupeMcpServer {
    #[must_use]
    pub fn new(control: Arc<ThreadControl>, writes: Option<WriteFlags>) -> Self {
        Self {
            control,
            writes,
            tool_router: Self::tool_router(),
        }
    }

    /// Why this caller may not change anything, or `None` when it may. A
    /// shared-router call with no known peer address is refused.
    fn write_refusal(&self, tool: &str, parts: &Parts) -> Option<String> {
        let flags = self.writes?;
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(peer)| *peer);
        let refusal = match peer {
            Some(peer) => write_decision(peer, flags).refusal_message(peer),
            None => Some("this host could not tell where the request came from".to_string()),
        };
        refusal.map(|reason| {
            log::info!("[troupe-mcp] {tool} refused: this caller may only read");
            format!(
                "This Troupe host lets connected AI read but not change anything ({reason}). \
                 Ask the host owner to allow remote writes."
            )
        })
    }

    #[tool(
        name = "list_projects",
        description = "List the projects in Troupe: projectId, name, folder path and whether it is the default project.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_projects(&self) -> String {
        json(&serde_json::json!({ "projects": self.control.list_projects() }))
    }

    #[tool(
        name = "list_agents",
        description = "List the agents a new chat can run on: agentId and name.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_agents(&self) -> String {
        json(&serde_json::json!({ "agents": self.control.list_agents() }))
    }

    #[tool(
        name = "list_threads",
        description = "List chats, newest first, with threadId, projectId, title, status (working, needs_you, idle or stopped) and last activity time in milliseconds since the epoch.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_threads(
        &self,
        Parameters(input): Parameters<ListThreadsInput>,
    ) -> Result<String, String> {
        self.control
            .list_threads(input.project_id, input.limit.map(|limit| limit as usize))
            .await
            .map(|threads| json(&serde_json::json!({ "threads": threads })))
            .map_err(|error| refusal("list_threads", &error))
    }

    #[tool(
        name = "get_thread_status",
        description = "Get a chat's status (working, needs_you, idle or stopped), its title and the start of its newest reply. needs_you means a permission request or question waits for the user in Troupe. Pass wait_seconds (up to 25) to wait for a working chat to settle.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_thread_status(
        &self,
        Parameters(input): Parameters<ThreadStatusInput>,
    ) -> Result<String, String> {
        let wait = input
            .wait_seconds
            .map(|seconds| Duration::from_secs(u64::from(seconds)).min(MAX_STATUS_WAIT));
        self.control
            .status(input.thread_id, wait)
            .await
            .map(|report| json(&report))
            .map_err(|error| refusal("get_thread_status", &error))
    }

    #[tool(
        name = "start_thread",
        description = "Start a chat in a project and send it its first message. Returns the threadId. The chat shows up in Troupe at once and the user can take over. Follow it with get_thread_status.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn start_thread(
        &self,
        Parameters(input): Parameters<StartThreadInput>,
        Extension(parts): Extension<Parts>,
    ) -> Result<String, String> {
        if let Some(refusal) = self.write_refusal("start_thread", &parts) {
            return Err(refusal);
        }
        self.control
            .start(StartThread {
                project_id: input.project_id,
                agent_id: input.agent_id,
                prompt: input.prompt,
                title: input.title,
            })
            .await
            .map(|started| json(&started))
            .map_err(|error| refusal("start_thread", &error))
    }

    #[tool(
        name = "send_to_thread",
        description = "Send a follow-up message to a chat that is idle. A chat that is still working refuses it: wait with get_thread_status first.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn send_to_thread(
        &self,
        Parameters(input): Parameters<SendToThreadInput>,
        Extension(parts): Extension<Parts>,
    ) -> Result<String, String> {
        if let Some(refusal) = self.write_refusal("send_to_thread", &parts) {
            return Err(refusal);
        }
        self.control
            .send(input.thread_id.clone(), input.text)
            .await
            .map(|()| json(&serde_json::json!({ "threadId": input.thread_id, "sent": true })))
            .map_err(|error| refusal("send_to_thread", &error))
    }

    #[tool(
        name = "cancel_thread",
        description = "Stop the turn a chat is working on. The chat stays open for new messages.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn cancel_thread(
        &self,
        Parameters(input): Parameters<ThreadInput>,
        Extension(parts): Extension<Parts>,
    ) -> Result<String, String> {
        if let Some(refusal) = self.write_refusal("cancel_thread", &parts) {
            return Err(refusal);
        }
        self.control
            .cancel(input.thread_id.clone())
            .await
            .map(|()| json(&serde_json::json!({ "threadId": input.thread_id, "cancelled": true })))
            .map_err(|error| refusal("cancel_thread", &error))
    }

    #[tool(
        name = "list_pending_approvals",
        description = "List the permission requests a chat waits on: requestId, what the agent wants to do, and the options to answer with.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_pending_approvals(
        &self,
        Parameters(input): Parameters<ThreadInput>,
    ) -> Result<String, String> {
        self.control
            .pending_approvals(&input.thread_id)
            .map(|approvals| {
                json(&serde_json::json!({
                    "approvals": approvals,
                    "canAnswer": super::settings::approvals_allowed(),
                }))
            })
            .map_err(|error| refusal("list_pending_approvals", &error))
    }

    #[tool(
        name = "respond_approval",
        description = "Answer a permission request with one of its options. Works only when the user turned on 'Let connected AI answer permission requests' in Troupe; otherwise tell the user to answer in Troupe.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn respond_approval(
        &self,
        Parameters(input): Parameters<RespondApprovalInput>,
        Extension(parts): Extension<Parts>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        if !super::settings::approvals_allowed() {
            log::info!("[troupe-mcp] respond_approval refused: approvals are off");
            return Err(
                "The user has not let connected AI answer permission requests. Tell the \
                        user to answer it in Troupe."
                    .to_string(),
            );
        }
        if let Some(refusal) = self.write_refusal("respond_approval", &parts) {
            return Err(refusal);
        }
        let answered_by = context
            .client_info()
            .map(|info| info.name.trim().to_string())
            .filter(|name| !name.is_empty());
        self.control
            .respond_approval_by(input.request_id.clone(), input.option_id, answered_by)
            .await
            .map(|()| json(&serde_json::json!({ "requestId": input.request_id, "answered": true })))
            .map_err(|error| refusal("respond_approval", &error))
    }

    #[tool(
        name = "read_thread",
        description = "Read a chat's transcript in pages: a header, then messages with their tool calls. Use offset and limit to page through long chats.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn read_thread(
        &self,
        Parameters(input): Parameters<ReadThreadInput>,
    ) -> Result<String, String> {
        self.control
            .read(input.thread_id, input.offset, input.limit)
            .await
            .map(|page| page.text)
            .map_err(|error| refusal("read_thread", &error))
    }
}

impl TroupeMcpServer {
    /// Who sent this request, for the connected-apps list.
    fn caller(&self, context: &RequestContext<RoleServer>) -> Caller {
        let info = context.client_info();
        Caller {
            name: info.as_ref().map(|info| info.name.clone()),
            version: info.map(|info| info.version),
            transport: if self.writes.is_some() {
                Transport::Remote
            } else {
                Transport::Local
            },
            address: context
                .extensions
                .get::<Parts>()
                .and_then(|parts| parts.extensions.get::<ConnectInfo<SocketAddr>>())
                .map(|ConnectInfo(peer)| peer.ip()),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TroupeMcpServer {
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let caller = self.caller(&context);
        let tool = request.name.to_string();
        let thread_id = request
            .arguments
            .as_ref()
            .and_then(|arguments| arguments.get("thread_id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let response = self
            .tool_router
            .call(ToolCallContext::new(self, request, context))
            .await;
        let ok = matches!(
            &response,
            Ok(CallToolResponse::Complete(result)) if result.is_error != Some(true)
        );
        clients::registry().called(&caller, &tool, thread_id, ok);
        response
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        clients::registry().seen(&self.caller(&context));
        let cache_hints = context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28);
        Ok(ListToolsResult {
            result_type: Some(ResultType::COMPLETE),
            tools: self.tool_router.list_all(),
            meta: None,
            next_cursor: None,
            ttl_ms: cache_hints.then_some(0),
            cache_scope: cache_hints.then_some(CacheScope::Public),
        })
    }

    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
        .with_server_info(rmcp::model::Implementation::new(
            "troupe",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(INSTRUCTIONS)
    }
}
