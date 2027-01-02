//! The Codex half of forking a chat (`acp::session_fork`): a private agent
//! reads the source's history and makes the fork with `session/fork`.
//!
//! Troupe resumes without a replay, so live cursors are incomplete. The
//! cursor of a turn is looked up when it is needed, in a `_session/read` of
//! the source. The agent refuses that read on the connection that holds the
//! session, so a private agent does the work, as for Claude.

use serde_json::json;

use super::super::fork_launch::NoForkLaunch;
use super::turns::{cut_after, find_saved, is_last_stored, replayed_turns, saved_turns, Cut};
use super::*;
use crate::acp::claude_agent::LaunchChat;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::session_fork::ForkError;
use crate::acp::session_persistence::{PersistedEventRecord, SessionMetadata};

const NO_FORK: &str =
    "This version of Codex cannot fork chats. Update the Codex agent and try again.";
const NO_CURSOR: &str =
    "This version of Codex cannot fork a chat at an earlier message. Update the Codex agent and try again.";

/// The agent that last refused to reopen a chat made on another model
/// provider. A fork of the chat goes on with that agent's provider.
static REFUSED_BY: LazyLock<Mutex<HashMap<String, AgentId>>> = LazyLock::new(Mutex::default);

/// A private agent that makes one fork.
pub(crate) struct CodexFork<'a> {
    acp: &'a AcpManager,
    agent: AgentId,
    /// The Account of the agent the chat last ran on.
    launched: Option<CodexLaunchAuth>,
    /// The agent is Pi, whose adapter serves the same methods.
    pi: bool,
}

impl Drop for CodexFork<'_> {
    fn drop(&mut self) {
        self.acp.kill_detached(&self.agent);
    }
}

impl AcpManager {
    pub(in super::super) fn note_reopen_outcome<T>(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        outcome: &Result<T, String>,
    ) {
        let mut refused = REFUSED_BY.lock();
        match outcome {
            Ok(_) => {
                refused.remove(session_id);
            }
            Err(error) if error.starts_with(troupe_protocol::ws::ACP_MODEL_PROVIDER_MISMATCH) => {
                refused.retain(|_, agent| self.agent_launch(agent).is_some());
                refused.insert(session_id.to_string(), agent_id.clone());
            }
            Err(_) => {}
        }
    }

    /// Start the agent that forks `chat`, when its agent is Codex.
    pub(crate) async fn codex_fork(
        &self,
        chat: &SessionMetadata,
        owner: Option<&AgentId>,
    ) -> Result<Option<CodexFork<'_>>, NoForkLaunch> {
        let id = SessionId(chat.session_id.clone());
        let refused = REFUSED_BY.lock().get(&id.0).cloned();
        let live = |agent: &AgentId| self.agent_launch(agent);
        let launch = owner
            .and_then(live)
            .or_else(|| refused.as_ref().and_then(live))
            .or_else(|| self.launch_recipe(&id).and_then(|r| live(&r.agent_id)));
        let (config, known) = match launch {
            Some(launch) => (launch.config.clone(), Some(launch)),
            None => match self.fork_config(chat, owner) {
                Some((config, known)) => (config, known),
                None => match self.any_sibling(chat) {
                    Some(config) => (config, None),
                    None => return Ok(None),
                },
            },
        };
        let pi = crate::acp::vendor::launches_pi(&config);
        if !pi && !launches_codex(&config) {
            return Ok(None);
        }
        if self.process_shutdown.load(Ordering::Acquire) {
            return Err(NoForkLaunch::Failed(agent_unavailable(
                "Troupe is shutting down",
            )));
        }
        let project_id = match &known {
            Some(launch) => launch.project_id.clone(),
            None => chat.project_id.clone(),
        };
        let launched = known.map(|launch| launch.codex);
        let scope = match &launched {
            Some(CodexLaunchAuth::Account(account_id)) => LaunchChat::New {
                account_id: account_id.clone(),
            },
            _ => LaunchChat::Existing(id),
        };
        let spawned = self
            .spawn_private(
                config,
                project_id.as_deref(),
                &scope,
                Vec::new(),
                SubagentSessions::Withhold,
            )
            .await
            .map_err(NoForkLaunch::Failed)?;
        Ok(Some(CodexFork {
            acp: self,
            agent: spawned.agent_id,
            launched,
            pi,
        }))
    }

    /// The launch of a live agent of the chat's kind, in any project.
    fn any_sibling(&self, chat: &SessionMetadata) -> Option<AgentConfig> {
        let namespace = chat.stable_agent_namespace.as_deref()?;
        self.list_agents().into_iter().find_map(|agent| {
            let config = self.agent_launch(&agent)?.config;
            (stable_agent_namespace(&config).as_deref() == Some(namespace)).then_some(config)
        })
    }
}

impl CodexFork<'_> {
    /// Make the fork of `source`, whole or up to the user message `before`.
    pub(crate) async fn fork(
        &self,
        source: &SessionMetadata,
        records: &[PersistedEventRecord],
        before: Option<&str>,
    ) -> Result<String, ForkError> {
        if !self.acp.offers(&self.agent, "fork") {
            return Err(ForkError::Refused(if self.pi {
                "Troupe could not start Pi to fork this chat. Check that Pi 0.99 or later is installed."
            } else {
                NO_FORK
            }));
        }
        let cut = match before {
            Some(message) => self.find_cut(source, records, message).await?,
            None => Cut::Whole,
        };
        let mut params =
            json!({ "sessionId": source.session_id, "cwd": source.cwd, "mcpServers": [] });
        if let Cut::At(cursor) = &cut {
            params["cursorId"] = json!(cursor);
        }
        self.acp
            .on_driver(
                &self.agent,
                |_| Ok(()),
                |driver, ()| Box::pin(async move { driver.fork_and_release(params).await }),
            )
            .await
            .map_err(ForkError::Agent)
    }

    async fn find_cut(
        &self,
        source: &SessionMetadata,
        records: &[PersistedEventRecord],
        before: &str,
    ) -> Result<Cut, ForkError> {
        let mut saved = saved_turns(records);
        if self.pi {
            super::turns::as_pi(&mut saved);
        }
        let at = find_saved(&saved, before)
            .and_then(|at| at.checked_sub(1))
            .ok_or(ForkError::Refused(
                "There is nothing before the first message. Start a new chat to change it.",
            ))?;
        if !self.acp.offers(&self.agent, "forkAtTurn") {
            return Err(ForkError::Refused(NO_CURSOR));
        }
        // Nothing Codex stored comes later: no look at its history is needed.
        if is_last_stored(&saved, at) {
            return Ok(Cut::Whole);
        }
        let updates = self
            .acp
            .collect_history(&self.agent, &source.session_id, &source.cwd)
            .await
            .map_err(ForkError::Agent)?;
        cut_after(&saved, at, &replayed_turns(&updates)).map_err(ForkError::Refused)
    }

    pub(crate) fn keep_account(&self, source: &SessionMetadata, fork: &str) -> Result<(), String> {
        if self.pi {
            return Ok(());
        }
        self.acp
            .codex_agent
            .inherit_chat_account(
                source.project_id.as_deref(),
                &source.session_id,
                fork,
                self.launched.as_ref(),
            )
            .map(|_| ())
    }

    pub(crate) async fn discard(&self, fork: &str) {
        if !self.pi {
            self.acp.codex_agent.forget_chat_account(fork);
        }
        if let Err(error) = self
            .acp
            .delete_agent_session(&self.agent, SessionId(fork.to_string()))
            .await
        {
            log::warn!("[acp-fork] the unused fork stays on the agent: {error}");
        }
    }
}

impl Driver {
    /// Make the fork and let go of it, so that the import can read it.
    async fn fork_and_release(&self, params: Value) -> Result<String, String> {
        let made = self
            .ask("session/fork", params, session_new_timeout())
            .await?;
        let id = made["sessionId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("the agent answered the fork without a session")?
            .to_string();
        let request = CloseSessionRequest::new(id.clone());
        let closed = answer_in_time("session/close", self.cx.send_request(request).block_task())
            .await
            .and_then(|answer| answer.map_err(reopen_error));
        if let Err(error) = closed {
            if self.caps().delete {
                let request = DeleteSessionRequest::new(id);
                let _ =
                    answer_in_time("session/delete", self.cx.send_request(request).block_task())
                        .await;
            }
            return Err(error);
        }
        Ok(id)
    }
}
