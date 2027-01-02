//! OpenCode 2 in a short-lived side process: it forks a whole chat, or
//! deletes the session of a stopped chat. The process loads nothing of the
//! project, so no plugin or MCP server of the folder runs for it.

use std::time::Duration;

use serde_json::{json, Value};

use super::adapter::ForkSupport;
use super::ForkError;
use crate::acp::agent_process::{SideError, SideProcess};
use crate::acp::config::AgentConfig;
use crate::acp::manager::stderr_ring::redact_line;
use crate::acp::manager::{agent_unavailable, AcpManager, NoForkLaunch};
use crate::acp::vendor::opencode::{self, relink};
use crate::acp::SessionId;
use crate::logging::redact_session_id;

pub(super) const NO_FORK: &str =
    "This version of OpenCode cannot fork chats. Update OpenCode and try again.";
pub(super) const NO_CURSOR: &str = "OpenCode can only fork a whole chat.";
const FAILED: &str = "OpenCode could not fork this chat.";
const SLOW: &str = "OpenCode took too long to answer. Try again.";
const NOT_DELETED: &str = "OpenCode could not delete this chat.";
/// Both names of the switch that keeps project config and plugins off.
const NO_PROJECT: [&str; 2] = [
    "OPENCODE_CONFIG_PROJECT_DISABLE",
    "OPENCODE_DISABLE_PROJECT_CONFIG",
];

/// Whether a raw `initialize` result is that of an OpenCode 2 or later.
fn is_opencode_2(initialized: &Value) -> bool {
    let info = |key: &str| {
        initialized
            .pointer("/agentInfo")
            .and_then(|info| info.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    info("name").eq_ignore_ascii_case("opencode")
        && crate::acp::opencode_version::parse_opencode_major(info("version"))
            .is_some_and(|major| major >= 2)
}

fn offers(initialized: &Value, what: &str) -> bool {
    initialized
        .pointer("/agentCapabilities/sessionCapabilities")
        .and_then(|caps| caps.get(what))
        .is_some_and(Value::is_object)
}

/// What an OpenCode offers for forking. `None` for another agent.
pub(super) fn support(initialized: &Value) -> Option<ForkSupport> {
    is_opencode_2(initialized).then(|| ForkSupport {
        fork: offers(initialized, "fork"),
        at_message: false,
    })
}

/// `config` for a side process.
pub(super) fn isolate(config: &mut AgentConfig) {
    for name in NO_PROJECT {
        config.env.insert(name.to_string(), "1".to_string());
    }
}

pub(super) fn initialize() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {},
        "clientInfo": { "name": "troupe", "title": "Troupe", "version": env!("CARGO_PKG_VERSION") },
    })
}

pub(super) fn fork_params(session: &str, cwd: &str) -> Value {
    json!({ "sessionId": session, "cwd": cwd, "mcpServers": [] })
}

pub(super) fn not_started() -> ForkError {
    ForkError::Agent(agent_unavailable("OpenCode could not be started"))
}

pub(super) fn slow() -> ForkError {
    ForkError::Failed(SLOW)
}

pub(super) fn failed() -> ForkError {
    ForkError::Failed(FAILED)
}

pub(super) fn refusal(failure: &SideError) -> ForkError {
    match failure {
        SideError::Refused { code, message } if opencode::is_missing(*code, message) => {
            ForkError::Refused(
                "OpenCode no longer has this chat's conversation, so it cannot be forked.",
            )
        }
        SideError::Refused { message, .. } if message.contains("Cannot fork empty session") => {
            ForkError::Refused("OpenCode has no messages of this chat to fork yet.")
        }
        SideError::Refused { message, .. } if message.contains("does not belong to cwd") => {
            ForkError::Refused(
                "OpenCode keeps this chat in another folder, so it cannot be forked.",
            )
        }
        SideError::Refused { .. } => failed(),
        SideError::Gone(_) => {
            ForkError::Failed("OpenCode stopped before the fork was made. Try again.")
        }
    }
}

async fn ask(
    process: &mut SideProcess,
    wait: Duration,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let answer = tokio::time::timeout(wait, process.request(method, params, |_, _| {})).await;
    let why = match answer {
        Ok(Ok(result)) => return Ok(result),
        Ok(Err(SideError::Refused { code, message })) => {
            format!("{code}: {}", redact_line(&message))
        }
        Ok(Err(SideError::Gone(why))) => redact_line(&why),
        Err(_) => format!("no answer in {wait:?}"),
    };
    log::warn!("[acp-opencode] {method} of the side process failed: {why}");
    Err(NOT_DELETED.to_string())
}

/// Delete the OpenCode session of the saved chat `chat`, whether its agent
/// runs or not. Only for a user who chose that.
pub async fn delete_stored_session(acp: &AcpManager, chat: &str) -> Result<(), String> {
    let name = redact_session_id(chat);
    let result = delete(acp, chat).await;
    match &result {
        Ok(()) => log::info!("[acp-opencode] deleted the session of chat {name} in OpenCode"),
        Err(why) => log::warn!(
            "[acp-opencode] the session of chat {name} stays in OpenCode: {}",
            redact_line(why)
        ),
    }
    result
}

async fn delete(acp: &AcpManager, chat: &str) -> Result<(), String> {
    let store = acp
        .persistence()
        .ok_or("The chat history is not available.")?;
    let metadata = store
        .metadata(chat)
        .map_err(|_| "This chat is no longer in the chat history.")?;
    let id = SessionId(chat.to_string());
    let owner = acp.fork_owner(&id).await;
    if let Some(owner) = owner.as_ref().filter(|o| opencode::live(&o.0).is_some()) {
        return acp.delete_agent_session(owner, id).await;
    }
    let mut launch = acp
        .fork_launch(&metadata, owner.as_ref())
        .await
        .map_err(|no| match no {
            NoForkLaunch::Unknown => "Open this chat once, then delete it.".to_string(),
            NoForkLaunch::NotClaude => "This is not an OpenCode chat.".to_string(),
            NoForkLaunch::Failed(error) => error,
        })?;
    if !opencode::is_opencode(&launch.config) {
        return Err("This is not an OpenCode chat.".to_string());
    }
    isolate(&mut launch.config);
    let mut process = SideProcess::spawn(&launch.config.to_mcp_server(None)).map_err(|error| {
        log::warn!(
            "[acp-opencode] the side process did not start: {}",
            redact_line(&error)
        );
        "OpenCode could not be started.".to_string()
    })?;
    let session = relink::session_of(&store, chat);
    let done = async {
        let initialized = ask(
            &mut process,
            launch.init_timeout,
            "initialize",
            initialize(),
        )
        .await?;
        if !is_opencode_2(&initialized) || !offers(&initialized, "delete") {
            return Err("This version of OpenCode cannot delete chats.".to_string());
        }
        let params = json!({ "sessionId": session });
        ask(&mut process, launch.open_timeout, "session/delete", params)
            .await
            .map(|_| ())
    }
    .await;
    process.stop().await;
    done
}
