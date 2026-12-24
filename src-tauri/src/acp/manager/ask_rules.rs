//! Claude Code asks the host only when it decides to prompt. What the user
//! allowed in Claude's own settings files, such as `Bash(git push:*)`, and
//! commands in its sandbox run without a request, so no approval rule, guard
//! or question of the host ever sees them.
//!
//! A chat that has to ask is therefore opened with ask rules in the settings
//! of its session, which win over what the files allow, and without the user's
//! hooks, which could answer the question themselves. They are sent as
//! `_meta.claudeCode.options.settings` on `session/new`, `session/load` and
//! `session/resume`. Everything else in the user's files still counts:
//! instructions, skills, apps and refusals.
//!
//! Claude's own timers start work later that the host can only count for the
//! newest turn of the chat, whoever set them. A member has routines for that,
//! so every chat of a member is opened with the timers switched off.
//!
//! Claude reads the rules when a session starts. When what a chat has to ask
//! about changes, the host reopens its session where it is, right before the
//! next turn ([`AcpManager::hold_ask_rules`]), or that turn does not start.
//!
//! The options are pinned in `ask_rules_options.json`. The CI job "Claude asks
//! first" gives that file to the real adapter.

use std::time::Duration;

use agent_client_protocol::schema::v1::Meta;
use serde_json::{json, Value};

use super::gates::{summarized_thinking_meta, with_headless_options, AgentRuntimeProfile};
use super::*;
use crate::acp::approval_reach::{is_mode_option, mode_reach_on, ASKS, PARTLY};
use crate::acp::session::ToolAllowlist;

/// The tools that change something outside the chat and ask by default. An MCP
/// server the user set up is not known by name, so the rule covers all of them;
/// the host answers its own tools itself.
const ASK: [&str; 9] = [
    "Bash",
    "PowerShell",
    "Monitor",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Artifact",
    "RemoteTrigger",
    "mcp__*",
];
const ASK_ABOUT_EDITS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];
/// A resumed session gets the timers back that were set in it before, also with
/// the tools denied. The variable stops the scheduler itself.
const TIMERS: [&str; 2] = ["CronCreate", "ScheduleWakeup"];
const NO_TIMERS: &str = "CLAUDE_CODE_DISABLE_CRON";

/// How long the agent may take to set one option of a reopened session again.
const OPTION_LIMIT: Duration = Duration::from_secs(10);

/// The start of the error for a session that still does something.
pub(super) const ACP_SESSION_WORKING: &str = "ACP_SESSION_WORKING";

/// What a Claude session is held to whatever Claude's settings files allow.
/// Each level adds to the one before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AskRules {
    /// Nothing: the chat is no member's.
    #[default]
    None,
    /// Claude has no timers, and decides itself what it asks about.
    NoTimers,
    /// It asks about everything but edits of files: for a mode that accepts
    /// those.
    AllButEdits,
    All,
}

impl AskRules {
    /// The rules for a mode that lets the agent act as far as `reach`
    /// (`approval_reach`). A mode where the agent judges its own requests gets
    /// no rule to ask: one for every command would undo it.
    #[must_use]
    pub fn for_reach(reach: u8) -> Self {
        match reach {
            ASKS => Self::All,
            PARTLY => Self::AllButEdits,
            _ => Self::NoTimers,
        }
    }

    /// The same for `mode` of `agent`. One the host does not know asks about
    /// everything.
    #[must_use]
    pub fn for_mode(agent: &str, mode: Option<&str>) -> Self {
        mode.map_or(Self::All, |mode| {
            Self::for_reach(mode_reach_on(agent, mode))
        })
    }

    /// The `settings` option of the session.
    fn settings(self) -> Option<Value> {
        if self == Self::None {
            return None;
        }
        let mut settings = json!({
            "env": { NO_TIMERS: "1" },
            "permissions": { "deny": TIMERS },
        });
        if self >= Self::AllButEdits {
            let edits = ASK_ABOUT_EDITS.iter().filter(|_| self == Self::All);
            let ask: Vec<&&str> = ASK.iter().chain(edits).collect();
            settings["permissions"]["ask"] = json!(ask);
            settings["sandbox"] = json!({ "autoAllowBashIfSandboxed": false });
            // A `PermissionRequest` hook of the user answers before the host.
            settings["disableAllHooks"] = json!(true);
        }
        Some(settings)
    }
}

/// The `_meta` that opens a session, the same for `session/new`,
/// `session/load` and `session/resume`. Only a member's chat gets settings, and
/// only on Claude.
pub(super) fn session_meta(
    profile: &AgentRuntimeProfile,
    rules: AskRules,
    allowlist: Option<&ToolAllowlist>,
) -> Option<Meta> {
    let meta = profile.summarize_thinking.then(summarized_thinking_meta);
    if let Some(allowlist) = allowlist {
        return Some(with_headless_options(meta.unwrap_or_default(), allowlist));
    }
    let Some(settings) = rules.settings().filter(|_| profile.takes_ask_rules) else {
        return meta;
    };
    let mut meta = meta.unwrap_or_default();
    let claude = meta.entry("claudeCode".to_string()).or_insert(Value::Null);
    claude["options"]["settings"] = settings;
    Some(meta)
}

/// Why a session does not have the ask rules it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoAskRules {
    /// It still runs something in the background, which a reopen would stop.
    Working,
    NotReopened(String),
}

impl From<String> for NoAskRules {
    fn from(error: String) -> Self {
        if error.starts_with(ACP_SESSION_WORKING) {
            Self::Working
        } else {
            Self::NotReopened(error)
        }
    }
}

impl AcpManager {
    /// The ask rules the live session of `chat` on `agent` was opened with;
    /// `None` for an agent that takes none.
    pub(crate) async fn ask_rules_of(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<Option<AskRules>, String> {
        // The host keeps no launch of a sub-agent's own agent.
        let claude = match self.agent_launch(agent) {
            Some(launch) => is_claude_agent_acp(&launch.config),
            None => self.agent_config_id(agent).as_deref() == Some("acp-registry:claude-acp"),
        };
        if !claude {
            return Ok(None);
        }
        let tx = self.command_tx(agent)?;
        send_command(&tx, |reply| AcpCommand::AskRulesOf {
            session_id: chat.clone(),
            reply,
        })
        .await
        .map(Some)
    }

    /// Make the live session of `chat` ask about what `wanted` says. A session
    /// with other rules is reopened with them, on the same agent and with the
    /// model and options it had. Call it with the turn claimed, before the
    /// agent gets it. The mode of the chat is the caller's.
    pub(crate) async fn hold_ask_rules(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        wanted: AskRules,
    ) -> Result<(), NoAskRules> {
        let Some(has) = self.ask_rules_of(agent, chat).await? else {
            return Ok(());
        };
        if has != wanted {
            self.note_options(chat).await;
            let reopened = self.reopen_with(agent, chat, wanted).await;
            match reopened.map_err(NoAskRules::from) {
                Ok(()) => log::info!(
                    "[acp] session {} reopened to ask about {wanted:?}, was {has:?}",
                    crate::logging::redact_session_id(&chat.0)
                ),
                Err(NoAskRules::Working) => {
                    self.options_to_restore.lock().remove(chat);
                    // More questions than needed do no harm.
                    return if has > wanted {
                        Ok(())
                    } else {
                        Err(NoAskRules::Working)
                    };
                }
                Err(error) => return Err(error),
            }
        }
        self.restore_options(agent, chat).await;
        Ok(())
    }

    async fn reopen_with(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        ask_rules: AskRules,
    ) -> Result<(), String> {
        // Not behind the chat's reopen gate: an account move holds that until
        // the turn this is for has started.
        let recipe = self
            .launch_recipe(chat)
            .ok_or("the host has no launch recipe for this chat")?;
        let caps = self.capabilities(agent)?;
        gate_resume_session(&caps)?;
        let additional_directories =
            filter_additional_directories(&caps, &recipe.cwd, &recipe.additional_directories);
        let saved = self.mcp_servers_for_chat(&chat.0, Some(agent)).await;
        let tx = self.command_tx(agent)?;
        let (mcp_servers, token) = self
            .prepare_reopen_mcp(agent, &chat.0, &caps, saved.or(recipe.mcp_servers))
            .await?;
        let outcome = send_command(&tx, |reply| AcpCommand::ResumeSession {
            session_id: chat.clone(),
            cwd: recipe.cwd,
            additional_directories,
            mcp_servers,
            ask_rules,
            reopen_held: true,
            reply,
        })
        .await;
        self.settle_reopen_plan_token(&chat.0, token.as_deref(), reached_agent(&outcome));
        outcome.map(|_| ())
    }

    /// Keep the options of `chat`: the reopened session starts with the
    /// agent's own. Kept until they are set again, so a turn that is stopped
    /// halfway does not lose them.
    async fn note_options(&self, chat: &SessionId) {
        let Some(persistence) = self.persistence() else {
            return;
        };
        let controls = persistence.last_controls_async(&chat.0).await;
        let Some(options) = controls.ok().flatten().and_then(|c| c.config_options) else {
            return;
        };
        let options = options.as_array().into_iter().flatten();
        let options = options.filter(|option| !is_mode_option(option));
        let options = options.filter_map(|option| {
            let value = ConfigOptionValue::from_json(&option["currentValue"]).ok()?;
            Some((option["id"].as_str()?.to_string(), value))
        });
        let options: Vec<_> = options.collect();
        let mut kept = self.options_to_restore.lock();
        kept.entry(chat.clone()).or_insert(options);
    }

    async fn restore_options(&self, agent: &AgentId, chat: &SessionId) {
        let kept = self.options_to_restore.lock().get(chat).cloned();
        let Some(options) = kept else {
            return;
        };
        for (id, value) in options {
            let set = self.switch_option(agent, chat.clone(), id.clone(), value);
            if !matches!(tokio::time::timeout(OPTION_LIMIT, set).await, Ok(Ok(_))) {
                log::warn!(
                    "[acp] session {} did not take its option {id:?} after a reopen",
                    crate::logging::redact_session_id(&chat.0)
                );
            }
        }
        self.options_to_restore.lock().remove(chat);
    }
}

#[cfg(test)]
#[path = "ask_rules_tests.rs"]
mod tests;
