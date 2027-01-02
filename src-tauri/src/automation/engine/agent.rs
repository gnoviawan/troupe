//! `agent` nodes: one fresh ephemeral session per node, asked for a single
//! JSON value matching the node's schema. A reply that does not match is
//! re-prompted in the same session with the validation errors, up to
//! `max_attempts`, all inside the node's `timeout_ms`. The session is always
//! disposed. The host allows the tools on the node's list when the agent asks
//! for them, and refuses the rest. A node that lists `other` also starts with
//! the enabled MCP servers its `mcp_servers` scope names (all of them when
//! unset), as a chat session does. A node that lists `agents` may start
//! sub-agents; their tool calls meet the same allowlist.

use std::time::Duration;

use agent_client_protocol::v1::schema::ToolKind;
use serde_json::Value;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::nodes::{render_text, NodeError, NodeScope};
use crate::acp::oneshot::{OneShotError, OneShotRequest, OneShotSession};
use crate::acp::session::ToolAllowlist;
use crate::acp::slash;
use crate::automation::mcp::{agent_servers, McpServerEntry};
use crate::automation::model::{AgentTool, JsonSchemaSubset, Template};
use crate::automation::schema::{self, Schema};
use crate::automation::template::{self, RenderContext};

pub(super) struct AgentSpec<'a> {
    pub agent_id: &'a str,
    pub model: Option<&'a str>,
    pub prompt: &'a Template,
    pub output_schema: &'a JsonSchemaSubset,
    pub timeout_ms: u64,
    pub max_attempts: u8,
    pub tools: &'a [AgentTool],
    pub mcp_servers: Option<&'a [String]>,
}

/// Stands before what would be a command of the agent and is none of the person
/// who wrote the step.
const FROM_A_STEP: &str = "An earlier step gave this:";

/// What the step asks. The agent may take it as a command only when the person
/// wrote that command into the step. What a page, a message or another step
/// brought is none, whatever it begins with.
fn prompt_of(template: &Template, ctx: &RenderContext<'_>) -> Result<String, NodeError> {
    let prompt = render_text(template, ctx)?;
    let parsed = template::parse(template.as_str());
    if parsed.is_ok_and(|parsed| parsed.begins_with_own_command()) {
        return Ok(prompt);
    }
    Ok(slash::no_command_of(FROM_A_STEP, prompt))
}

pub(super) async fn run(scope: &NodeScope<'_>, spec: AgentSpec<'_>) -> Result<Value, NodeError> {
    let engine = scope.run.engine;
    let config = engine
        .agents
        .resolve_for(spec.agent_id, Some(scope.run.project_id))
        .ok_or_else(|| NodeError::failed("agent_unknown"))?;
    let schema = schema::parse(&spec.output_schema.0)
        .map_err(|e| NodeError::failed(format!("invalid_output_schema: {e}")))?;
    let prompt = prompt_of(spec.prompt, &scope.render_context(None))?;
    let first = format!(
        "{prompt}\n\nAnswer with exactly one JSON value that matches this JSON Schema, and nothing else. {}\n```json\n{}\n```",
        tool_rule(spec.tools),
        spec.output_schema.0
    );
    let deadline = Instant::now() + Duration::from_millis(spec.timeout_ms);
    let mcp_servers: Vec<_> = if spec.tools.contains(&AgentTool::Other) {
        let servers = engine.mcp().servers(scope.run.project_id);
        agent_servers(spec.mcp_servers, &servers)
            .into_iter()
            .filter_map(McpServerEntry::acp_server)
            .collect()
    } else {
        Vec::new()
    };
    log::info!(
        "[Automation] run {} step {}: agent session gets {} project MCP server(s) ({})",
        scope.run.run.id,
        scope.node_id,
        mcp_servers.len(),
        if spec.mcp_servers.is_some() {
            "scoped"
        } else {
            "all enabled"
        }
    );
    let request = OneShotRequest {
        config,
        cwd: scope.run.cwd.to_string_lossy().into_owned(),
        model: spec.model.map(str::to_string),
        project_id: Some(scope.run.project_id.to_string()),
        tools: allowlist(spec.tools),
        mcp_servers,
        forbid_tools: false,
    };
    let started = tokio::select! {
        started = tokio::time::timeout_at(deadline, OneShotSession::start(&engine.acp, request)) => started,
        _ = scope.run.cancel.cancelled() => return Err(NodeError::Cancelled),
    };
    let mut session = match started {
        Ok(Ok(session)) => session,
        Ok(Err(error)) => return Err(NodeError::failed(format!("agent_failed: {error}"))),
        Err(_) => return Err(NodeError::failed("agent_timeout")),
    };
    let label = format!("run {} step {}", scope.run.run.id, scope.node_id);
    let result = converse(
        &label,
        scope.run.cancel,
        &mut session,
        first,
        &schema,
        spec.max_attempts,
        deadline,
    )
    .await;
    session.dispose().await;
    result
}

fn allowlist(tools: &[AgentTool]) -> ToolAllowlist {
    let allowlist = ToolAllowlist::new(tools.iter().flat_map(|tool| {
        match tool {
            AgentTool::Read => &[ToolKind::Read][..],
            AgentTool::Search => &[ToolKind::Search],
            AgentTool::Edit => &[ToolKind::Edit, ToolKind::Delete, ToolKind::Move],
            AgentTool::Execute => &[ToolKind::Execute],
            AgentTool::Fetch => &[ToolKind::Fetch],
            AgentTool::Other => &[ToolKind::Other, ToolKind::Think],
            AgentTool::Agents => &[],
        }
        .iter()
        .copied()
    }));
    if tools.contains(&AgentTool::Agents) {
        allowlist.with_subagents()
    } else {
        allowlist
    }
}

pub(super) fn tool_rule(tools: &[AgentTool]) -> String {
    if tools.is_empty() {
        return "Do not use tools.".to_string();
    }
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| match tool {
            AgentTool::Read => "reading files",
            AgentTool::Search => "searching",
            AgentTool::Edit => "editing files",
            AgentTool::Execute => "running commands",
            AgentTool::Fetch => "fetching from the network",
            AgentTool::Other => "other tools such as MCP tools",
            AgentTool::Agents => "starting sub-agents",
        })
        .collect();
    let rule = format!(
        "You may use only these kinds of tools: {}. Any other tool is refused.",
        names.join(", ")
    );
    if !tools.contains(&AgentTool::Agents) {
        return rule;
    }
    // The host refuses an isolated or `fork` sub-agent, and defines `reviewer`
    // only when the node can read (`gates::with_headless_options`).
    let reviewer = if tools.contains(&AgentTool::Read) || tools.contains(&AgentTool::Search) {
        " For an independent review start the `reviewer` sub-agent."
    } else {
        ""
    };
    format!(
        "{rule} Sub-agents get only these tools.{reviewer} Never start a `fork` sub-agent and do not set isolation. Wait for every sub-agent to finish before you answer."
    )
}

/// Asks until a reply matches `schema`. `label` names the caller in the log.
pub(super) async fn converse(
    label: &str,
    cancel: &CancellationToken,
    session: &mut OneShotSession,
    first: String,
    schema: &Schema,
    max_attempts: u8,
    deadline: Instant,
) -> Result<Value, NodeError> {
    let mut text = first;
    let mut problems = Vec::new();
    for attempt in 1..=max_attempts {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(NodeError::failed("agent_timeout"));
        }
        let reply = tokio::select! {
            reply = session.prompt(&text, remaining) => reply,
            _ = cancel.cancelled() => return Err(NodeError::Cancelled),
        };
        let reply = match reply {
            Ok(reply) => reply.text,
            Err(OneShotError::Timeout(_)) => return Err(NodeError::failed("agent_timeout")),
            Err(error) => return Err(NodeError::failed(format!("agent_failed: {error}"))),
        };
        problems = match extract_json(&reply) {
            None => vec!["the reply contains no JSON value".to_string()],
            Some(value) => {
                let errors = schema::validate(schema, &value);
                if errors.is_empty() {
                    return Ok(value);
                }
                errors.iter().map(ToString::to_string).collect()
            }
        };
        log::info!(
            "[Automation] {label} attempt {attempt}/{max_attempts}: reply did not match the schema ({} problem(s))",
            problems.len()
        );
        text = format!(
            "Your answer did not match the JSON Schema:\n- {}\nAnswer again with only the corrected JSON value.",
            problems.join("\n- ")
        );
    }
    Err(NodeError::failed(format!(
        "agent_output_invalid: {}",
        problems.join("; ")
    )))
}

/// The JSON value in an agent reply: the whole reply, else the first fenced
/// block that parses, else the first `{` or `[` that starts a value.
pub(super) fn extract_json(reply: &str) -> Option<Value> {
    if let Ok(value) = serde_json::from_str(reply.trim()) {
        return Some(value);
    }
    let fenced = reply.split("```").skip(1).step_by(2).find_map(|block| {
        let body = match block.split_once('\n') {
            Some((tag, rest)) if !tag.trim_start().starts_with(['{', '[']) => rest,
            _ => block,
        };
        serde_json::from_str(body.trim()).ok()
    });
    fenced.or_else(|| {
        reply
            .char_indices()
            .filter(|(_, c)| matches!(c, '{' | '['))
            .find_map(|(i, _)| {
                serde_json::Deserializer::from_str(&reply[i..])
                    .into_iter::<Value>()
                    .next()?
                    .ok()
            })
    })
}
