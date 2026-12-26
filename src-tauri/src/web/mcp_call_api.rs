//! `POST /mcp-servers/call`: one tool call on a project's MCP server, for a
//! chat card an agent wrote (`Query` and `Mutation` in OpenUI Lang).
//!
//! A tool its server marks as read-only runs at once. Any other answers
//! `NEEDS_APPROVAL` without being called, until the same request comes with
//! `approved: true`, which the app sends only after the user said yes to that
//! tool with those arguments. A device that may not approve cannot send it.
//!
//! Every call can start a host command, so the route takes the same write
//! guard as the MCP probe. Logs name the server, tool, outcome and duration,
//! never argument values or results.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::request::Parts;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::acp::manager::ChatMcpError;
use crate::acp::AcpManager;
use crate::automation::mcp::{agent_servers, CallOutcome, McpFailure, McpServerEntry, McpTools, ToolResponse};
use crate::web::auth::approving_off::{approving_off, approving_off_body};
use crate::web::capabilities::WriteFlags;
use crate::web::fs_api::{check_local_only, IpcBody};

const LOG_TARGET: &str = "termul::web::mcp_call";
const ROUTE: &str = "/mcp-servers/call";
const TIMEOUT: Duration = Duration::from_secs(60);
/// Largest result sent back, as JSON.
const MAX_RESULT_BYTES: usize = 512 * 1024;
/// Characters of a tool's own error text sent back.
const ERROR_TEXT_CHARS: usize = 500;

#[derive(Clone)]
pub struct McpCallState {
    /// `None` when the host's automation service, which owns the project's
    /// MCP servers, could not open.
    pub tools: Option<Arc<McpTools>>,
    pub chat_servers: ChatServers,
    pub write_flags: WriteFlags,
}

/// The ids of the servers a chat may use, `None` for every enabled one.
pub type ChatServers = Arc<dyn Fn(&str) -> Option<Vec<String>> + Send + Sync>;

/// What `acp` has saved for each chat. A chat with no record gets no server: its list is not
/// known here.
pub fn chat_servers(acp: Arc<AcpManager>) -> ChatServers {
    Arc::new(move |chat| match acp.chat_mcp_server_ids(chat) {
        Ok(ids) => ids,
        Err(ChatMcpError::Unavailable) => None,
        Err(_) => Some(Vec::new()),
    })
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpCallRequest {
    /// The project whose servers may be called. A stdio server starts in its
    /// folder.
    #[serde(default)]
    project_id: String,
    /// The chat the card is in. It may call only the servers that chat has.
    #[serde(default)]
    chat_id: Option<String>,
    /// `mcp__<server>__<tool>`, as agents see it, or `<server>.<tool>`.
    tool: String,
    #[serde(default)]
    arguments: Map<String, Value>,
    /// The user said yes to this call.
    #[serde(default)]
    approved: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(crate) struct McpCallReply {
    /// The structured result, else the text one, read as JSON when it is.
    result: Value,
}

pub fn mcp_call_router<S>(state: McpCallState) -> Router<S> {
    Router::new()
        .route("/mcp-servers/call", post(call))
        .with_state(state)
}

/// The server's name as agents see it in a tool's name.
fn exposed(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect()
}

/// The server `name` calls and the tool on it. The longest server name wins,
/// so `git` does not answer for `git_hub`.
fn resolve<'a, 'n>(servers: &'a [McpServerEntry], name: &'n str) -> Option<(&'a McpServerEntry, &'n str)> {
    let name = name.trim();
    servers
        .iter()
        .filter_map(|server| {
            let seen = exposed(&server.name);
            [format!("mcp__{seen}__"), format!("{seen}."), format!("{}.", server.name)]
                .iter()
                .find_map(|prefix| name.strip_prefix(prefix.as_str()))
                .filter(|tool| !tool.is_empty())
                .map(|tool| (server, tool))
        })
        .min_by_key(|(_, tool)| tool.len())
}

async fn call(
    State(state): State<McpCallState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    body: Bytes,
) -> Json<IpcBody<McpCallReply>> {
    let flags = state.write_flags;
    if let Some(refused) = check_local_only(peer, flags.allow_remote_writes, flags.shared_live_writes_denied, ROUTE) {
        return Json(refused);
    }
    let request: McpCallRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(_) => return Json(IpcBody::err("Malformed MCP call", "MCP_CALL_INVALID")),
    };
    if request.approved && approving_off(&parts) {
        tracing::info!(target: LOG_TARGET, "refused: the device may not approve");
        return Json(approving_off_body());
    }
    let Some(tools) = state.tools else {
        return Json(IpcBody::err("MCP servers are not available on this host", "MCP_UNAVAILABLE"));
    };
    let enabled = tools.servers(&request.project_id);
    let scope = request.chat_id.as_deref().and_then(|chat| (state.chat_servers)(chat));
    let servers: Vec<McpServerEntry> = agent_servers(scope.as_deref(), &enabled).into_iter().cloned().collect();
    let Some((server, tool)) = resolve(&servers, &request.tool) else {
        let names: Vec<String> = servers.iter().map(|s| exposed(&s.name)).collect();
        let names = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
        return Json(IpcBody::err(
            format!("No MCP server for \"{}\". Installed: {names}", request.tool),
            "MCP_SERVER_UNKNOWN",
        ));
    };
    let root = tools.root(&request.project_id);
    let client = tools.client();
    let started = Instant::now();
    let called = if request.approved {
        client.call_tool(&server.config, root.as_deref(), tool, request.arguments)
    } else {
        client.call_read_tool(&server.config, root.as_deref(), tool, request.arguments)
    };
    let reply = match tokio::time::timeout(TIMEOUT, called).await {
        Err(_) => Err(("The tool took longer than a minute".to_owned(), "MCP_TIMEOUT")),
        Ok(Err(failure)) => Err(refusal(failure, tool)),
        Ok(Ok(outcome)) => result_of(outcome),
    };
    tracing::info!(
        target: LOG_TARGET,
        server = %server.server_id,
        tool,
        approved = request.approved,
        outcome = reply.as_ref().map_or_else(|(_, code)| *code, |_| "ok"),
        ms = started.elapsed().as_millis() as u64,
        "a card called an MCP tool",
    );
    Json(match reply {
        Ok(result) => IpcBody::ok(McpCallReply { result }),
        Err((message, code)) => IpcBody::err(message, code),
    })
}

fn refusal(failure: McpFailure, tool: &str) -> (String, &'static str) {
    match failure {
        McpFailure::NotReadOnly => (format!("{tool} can change things, so the user has to allow it"), "NEEDS_APPROVAL"),
        McpFailure::AuthRequired => ("The server needs a sign-in".to_owned(), "MCP_AUTH_REQUIRED"),
        McpFailure::Unavailable(reason) => (format!("The server did not answer: {reason}"), "MCP_SERVER_UNAVAILABLE"),
        McpFailure::UnknownTool => (format!("The server has no tool \"{tool}\""), "MCP_TOOL_UNKNOWN"),
    }
}

fn result_of(outcome: CallOutcome) -> Result<Value, (String, &'static str)> {
    let (structured, text) = match outcome.response {
        ToolResponse::Complete { is_error: true, text, .. } => {
            return Err((text.chars().take(ERROR_TEXT_CHARS).collect(), "MCP_TOOL_ERROR"))
        }
        ToolResponse::Complete { structured, text, .. } => (structured, text),
        ToolResponse::InputRequired => return Err(("The tool asked for more input".to_owned(), "MCP_INPUT_REQUIRED")),
        ToolResponse::Task => return Err(("The tool started a task, which a card cannot follow".to_owned(), "MCP_TASK")),
    };
    let result = structured.unwrap_or_else(|| {
        serde_json::from_str(&text)
            .ok()
            .filter(|v: &Value| v.is_object() || v.is_array())
            .unwrap_or(Value::String(text))
    });
    if result.to_string().len() > MAX_RESULT_BYTES {
        return Err(("The result is too large for a card".to_owned(), "MCP_RESULT_TOO_LARGE"));
    }
    Ok(result)
}

#[cfg(test)]
#[path = "mcp_call_api_tests.rs"]
mod tests;
