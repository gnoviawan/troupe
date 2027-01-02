//! The exchange with a short-lived Claude adapter: read the stored history
//! with its cursors, fork, and let go of the fork.

use std::time::Duration;

use serde_json::{json, Value};

use super::cursors::{Replay, ReplayedTurn};
use super::{opencode, ForkError};
use crate::acp::agent_process::{SideError, SideProcess};
use crate::acp::manager::stderr_ring::redact_line;
use crate::acp::manager::{agent_unavailable, ForkLaunch, ACP_AUTH_REQUIRED_PREFIX};

const NOT_FOUND: i64 = -32002;
const INVALID_PARAMS: i64 = -32602;
const AUTH_REQUIRED: i64 = -32000;
const CLOSE_WAIT: Duration = Duration::from_secs(15);

/// What an adapter offers for forking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ForkSupport {
    pub(crate) fork: bool,
    /// It can show a stored history without opening the session. Adapters
    /// that can do that also announce cursors; no capability says so.
    pub(crate) at_message: bool,
}

impl ForkSupport {
    pub(crate) fn of(initialized: &Value) -> Self {
        if let Some(support) = opencode::support(initialized) {
            return support;
        }
        let name = initialized
            .pointer("/agentInfo/name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let fork = name.contains("claude-agent-acp")
            && initialized
                .pointer("/agentCapabilities/sessionCapabilities/fork")
                .is_some_and(Value::is_object);
        let reads = initialized.pointer("/_meta/sessionRead/supported") == Some(&json!(true));
        Self {
            fork,
            at_message: fork && reads,
        }
    }
}

pub(super) struct Adapter {
    process: SideProcess,
    pub(super) support: ForkSupport,
    wait: Duration,
    deletes: bool,
    opencode: bool,
}

impl Adapter {
    pub(super) async fn start(launch: &ForkLaunch) -> Result<Self, ForkError> {
        let mut config = launch.config.clone();
        let opencode = launch.is_opencode();
        if opencode {
            opencode::isolate(&mut config);
        } else {
            config
                .env
                .insert("CLAUDE_AGENT_ACP_PROTOCOL".into(), "v1".into());
        }
        let process = SideProcess::spawn(&config.to_mcp_server(None)).map_err(|error| {
            log::warn!(
                "[acp-fork] the adapter did not start: {}",
                redact_line(&error)
            );
            if opencode {
                return opencode::not_started();
            }
            ForkError::Agent(agent_unavailable("Claude could not be started"))
        })?;
        let mut adapter = Self {
            process,
            support: ForkSupport {
                fork: false,
                at_message: false,
            },
            wait: launch.init_timeout,
            deletes: false,
            opencode,
        };
        let hello = json!({
            "protocolVersion": 1,
            // `compaction` keeps a compaction summary from reading as a user message.
            "clientCapabilities": { "session": { "cursors": {}, "compaction": {} } },
            "clientInfo": { "name": "troupe", "title": "Troupe", "version": env!("CARGO_PKG_VERSION") },
        });
        let hello = if opencode {
            opencode::initialize()
        } else {
            hello
        };
        let initialized = adapter.ask("initialize", hello, |_| {}).await?;
        adapter.support = ForkSupport::of(&initialized);
        adapter.deletes = initialized
            .pointer("/agentCapabilities/sessionCapabilities/delete")
            .is_some_and(Value::is_object);
        adapter.wait = launch.open_timeout;
        Ok(adapter)
    }

    async fn ask(
        &mut self,
        method: &str,
        params: Value,
        mut update: impl FnMut(Value),
    ) -> Result<Value, ForkError> {
        let request = self.process.request(method, params, |name, mut params| {
            if name == "session/update" {
                update(params.take());
            }
        });
        let failure = match tokio::time::timeout(self.wait, request).await {
            Ok(Ok(result)) => return Ok(result),
            Ok(Err(error)) => error,
            Err(_) => {
                log::warn!("[acp-fork] {method} took longer than {:?}", self.wait);
                if self.opencode {
                    return Err(opencode::slow());
                }
                return Err(ForkError::Failed(
                    "Claude took too long to answer. Try again.",
                ));
            }
        };
        if self.opencode {
            let why = match &failure {
                SideError::Refused { code, message } => format!("{code}: {}", redact_line(message)),
                SideError::Gone(why) => redact_line(why),
            };
            log::warn!("[acp-opencode] {method} of the fork failed: {why}");
            return Err(opencode::refusal(&failure));
        }
        Err(match failure {
            SideError::Refused { code, message } => {
                log::warn!(
                    "[acp-fork] {method} refused ({code}): {}",
                    redact_line(&message)
                );
                match code {
                    NOT_FOUND => ForkError::Refused(
                        "Claude no longer has this chat's conversation, so it cannot be forked.",
                    ),
                    INVALID_PARAMS if method == "session/fork" => {
                        ForkError::Refused("Claude cannot fork this chat at that point.")
                    }
                    AUTH_REQUIRED => ForkError::Agent(format!(
                        "{ACP_AUTH_REQUIRED_PREFIX}: Claude needs you to sign in."
                    )),
                    _ => ForkError::Failed("Claude could not fork this chat."),
                }
            }
            SideError::Gone(why) => {
                log::warn!("[acp-fork] {method} got no answer: {}", redact_line(&why));
                ForkError::Failed("Claude stopped before the fork was made. Try again.")
            }
        })
    }

    /// The user messages of the stored history, each with its cursor.
    pub(super) async fn read(
        &mut self,
        session: &str,
        cwd: &str,
    ) -> Result<Vec<ReplayedTurn>, ForkError> {
        let mut replay = Replay::default();
        self.ask(
            "_session/read",
            json!({ "sessionId": session, "cwd": cwd }),
            |params| {
                if params.get("sessionId").and_then(Value::as_str) == Some(session) {
                    replay.push(&params["update"]);
                }
            },
        )
        .await?;
        Ok(replay.finish())
    }

    /// Copy the history and return the new session's id. The adapter starts
    /// the copy; it is closed at once, so that it opens later like any saved
    /// chat. Until then it runs no hooks, timers or MCP servers.
    pub(super) async fn fork(
        &mut self,
        session: &str,
        cwd: &str,
        cursor: Option<&str>,
    ) -> Result<String, ForkError> {
        let mut params = json!({
            "sessionId": session,
            "cwd": cwd,
            "mcpServers": [],
            "_meta": { "claudeCode": { "options": {
                "strictMcpConfig": true,
                "settings": { "disableAllHooks": true, "env": { "CLAUDE_CODE_DISABLE_CRON": "1" } },
            } } },
        });
        if let Some(cursor) = cursor {
            params["cursorId"] = json!(cursor);
        }
        let failed = if self.opencode {
            params = opencode::fork_params(session, cwd);
            opencode::failed()
        } else {
            ForkError::Failed("Claude could not fork this chat.")
        };
        let forked = self.ask("session/fork", params, |_| {}).await?;
        let id = forked
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && *id != session)
            .ok_or(failed)?
            .to_string();
        self.wait = self.wait.min(CLOSE_WAIT);
        // Stopping the process ends it too.
        let _ = self
            .ask("session/close", json!({ "sessionId": id }), |_| {})
            .await;
        Ok(id)
    }

    /// Remove a fork that Troupe could not keep.
    pub(super) async fn discard(&mut self, fork: &str) {
        if self.deletes {
            let _ = self
                .ask("session/delete", json!({ "sessionId": fork }), |_| {})
                .await;
        }
    }

    pub(super) async fn stop(self) {
        self.process.stop().await;
    }
}
