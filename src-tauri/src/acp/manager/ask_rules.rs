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
//! next turn ([`AcpManager::hold_ask_rules`]), or that turn does not start. It
//! does the same when the member has other folders than the session was opened
//! with, but a turn does not wait for those.
//!
//! `agy acp` takes no such rules. While its saved settings let it act unasked,
//! a turn that must ask does not start (`antigravity_guard`).
//!
//! The options are pinned in `ask_rules_options.json`. The CI job "Claude asks
//! first" gives that file to the real adapter.

use std::time::Duration;

use agent_client_protocol::v1::schema::Meta;
use serde_json::{json, Value};

use super::gates::{summarized_thinking_meta, with_headless_options, AgentRuntimeProfile};
use super::reopen_gate::{Picks, ACP_CHAT_MOVING};
use super::*;
use crate::acp::antigravity_guard::Refusal;
use crate::acp::approval_reach::{is_mode_id, is_mode_option, mode_reach_on, PARTLY, SELF_REVIEW};
use crate::acp::session::ToolAllowlist;
use crate::acp::session_payload::SessionControls;

/// The tools that change something outside the chat, send something out of it
/// or remove work. An MCP server the user set up is not known by name, so the
/// rule covers all of them; the host answers its own tools itself. The CI job
/// fails when Claude offers a tool that nobody has judged.
const ASK: [&str; 16] = [
    "Bash",
    "PowerShell",
    "Monitor",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Artifact",
    "RemoteTrigger",
    "Projects",
    "ClaudeDesign",
    "SendMessage",
    "SendUserFile",
    "SendFeedback",
    "ShareOnboardingGuide",
    "ExitWorktree",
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
pub(crate) const ACP_SESSION_WORKING: &str = "ACP_SESSION_WORKING";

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
    /// (`approval_reach`). Where the agent judges its own requests, an ask rule
    /// still wins; only edits of files stay its own decision there.
    #[must_use]
    pub fn for_reach(reach: u8) -> Self {
        match reach {
            PARTLY | SELF_REVIEW => Self::AllButEdits,
            _ => Self::All,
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

    /// Whether the user's hooks do not run.
    #[must_use]
    pub fn stop_hooks(self) -> bool {
        self >= Self::AllButEdits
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
        if self.stop_hooks() {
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

/// What the host opened a session with that no event of the agent tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenedWith {
    pub rules: AskRules,
    /// The folders beside its own.
    pub directories: Vec<PathBuf>,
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

/// What the agent of a session does that ends with the session. Its names are
/// for the user; the log gets their number.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct BackgroundWork {
    /// What the agent calls the commands it left running.
    pub commands: Vec<String>,
    /// A sub-agent inside the agent runs.
    pub sub_agent: bool,
    /// It works outside a turn.
    pub unprompted: bool,
}

impl BackgroundWork {
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.commands.is_empty() && !self.sub_agent && !self.unprompted
    }
}

impl std::fmt::Debug for BackgroundWork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackgroundWork")
            .field("commands", &self.commands.len())
            .field("sub_agent", &self.sub_agent)
            .field("unprompted", &self.unprompted)
            .finish()
    }
}

/// Why a session does not have the ask rules it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoAskRules {
    /// It still does this in the background, and a reopen would stop it.
    Working(BackgroundWork),
    /// It is being closed, another agent takes its chat, or another reopen of it,
    /// which a stopped turn began, ends after this one.
    Reopening,
    NotReopened(String),
    /// The agent's saved settings let it act unasked, and it takes no rules.
    ActsUnasked(Refusal),
}

impl From<String> for NoAskRules {
    fn from(error: String) -> Self {
        // No reopen of a session that is closing, busy or goes to another agent.
        let is = |code: &str| error.starts_with(code);
        if is("ACP_SESSION_CLOSING") || is("ACP_REOPEN_TURN_ACTIVE") || is(ACP_CHAT_MOVING) {
            Self::Reopening
        } else {
            Self::NotReopened(error)
        }
    }
}

/// What a reopened session has to get back, because it starts with the agent's
/// own. Kept until it is set, so a turn that is stopped halfway loses nothing.
#[derive(Debug, Clone, Default)]
pub(super) struct Lost {
    mode: Option<String>,
    options: Vec<LostOption>,
}

#[derive(Debug, Clone)]
struct LostOption {
    id: String,
    is_model: bool,
    value: ConfigOptionValue,
}

impl Lost {
    /// Someone set `value` for the option `id`, which the reopen may undo.
    fn replace(&mut self, id: &str, value: &ConfigOptionValue) {
        let kept = self.options.iter_mut().filter(|option| option.id == id);
        kept.for_each(|option| option.value = value.clone());
    }

    fn replace_picked(&mut self, picks: &Picks) {
        for (id, value) in picks.all() {
            if let Ok(value) = ConfigOptionValue::from_json(&value) {
                self.replace(&id, &value);
            }
        }
    }
}

impl AcpManager {
    /// `Err` when the saved settings of `agent` let it act without asking.
    /// `work` names what is refused in the log.
    pub(crate) async fn check_saved_permissions(
        &self,
        agent: &AgentId,
        work: &'static str,
    ) -> Result<(), Refusal> {
        let guard = {
            let agents = self.agents.lock();
            agents
                .get(agent)
                .and_then(|entry| entry.stamp.cli_guard.clone())
        };
        match guard {
            Some(guard) => guard.check_async(work).await,
            None => Ok(()),
        }
    }

    /// The ask rules the live session of `chat` on `agent` was opened with;
    /// `None` for an agent that takes none.
    pub(crate) async fn ask_rules_of(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<Option<AskRules>, String> {
        let opened = self.opened_with(agent, chat).await?;
        Ok(opened.map(|opened| opened.rules))
    }

    /// The same with its folders.
    async fn opened_with(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<Option<OpenedWith>, String> {
        if !self.is_claude(agent) {
            return Ok(None);
        }
        let tx = self.command_tx(agent)?;
        send_command(&tx, |reply| AcpCommand::OpenedWithOf {
            session_id: chat.clone(),
            reply,
        })
        .await
        .map(Some)
    }

    /// Whether a session of `chat` that was opened with `directories` has the
    /// folders its member has now. One nobody wrote in counts as that: no agent
    /// can open it again.
    async fn has_folders_now(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        rules: AskRules,
        directories: &[PathBuf],
    ) -> bool {
        let now = self.member_directories(agent, &chat.0, Some(rules)).await;
        let (Some(now), Some(recipe)) = (now, self.launch_recipe(chat)) else {
            return true;
        };
        let Ok(caps) = self.capabilities(agent) else {
            return true;
        };
        let now = filter_additional_directories(&caps, &recipe.cwd, &now);
        let is_same =
            now.len() == directories.len() && now.iter().all(|folder| directories.contains(folder));
        is_same || !crate::crew::picks::is_used(self, &chat.0)
    }

    /// Whether `agent` is Claude, which takes ask rules and a new session in
    /// place of a live one.
    pub(crate) fn is_claude(&self, agent: &AgentId) -> bool {
        // The host keeps no launch of a sub-agent's own agent.
        match self.agent_launch(agent) {
            Some(launch) => is_claude_agent_acp(&launch.config),
            None => self.agent_config_id(agent).as_deref() == Some("acp-registry:claude-acp"),
        }
    }

    /// What the agent of `chat` does in the background.
    pub(super) async fn background_work_of(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> BackgroundWork {
        let Ok(tx) = self.command_tx(agent) else {
            return BackgroundWork::default();
        };
        let work = send_command(&tx, |reply| AcpCommand::BackgroundWorkOf {
            session_id: chat.clone(),
            reply,
        });
        work.await.unwrap_or_default()
    }

    /// Hold the live session of `chat` to `wanted`. A session with other rules
    /// is reopened with them, on the same agent and with the model and options
    /// it had. One that asks more than wanted and still does something keeps
    /// its rules. Answers the rules the session has. Call it with the turn
    /// claimed, before the agent gets it, and then set [`Self::lost_mode`].
    ///
    /// The same reopen gives a session the folders its member has now. When only
    /// those differ and it can't be reopened, it goes on with the ones it has,
    /// and the next turn tries again.
    pub(crate) async fn hold_ask_rules(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        wanted: AskRules,
    ) -> Result<AskRules, NoAskRules> {
        if wanted.stop_hooks() {
            let checked = self.check_saved_permissions(agent, "a turn that must ask");
            checked.await.map_err(NoAskRules::ActsUnasked)?;
        }
        let Some(OpenedWith {
            rules: has,
            directories,
        }) = self.opened_with(agent, chat).await?
        else {
            return Ok(AskRules::None);
        };
        let mut rules = has;
        let mut starts_with = None;
        let is_held = has == wanted;
        if !is_held
            || !self
                .has_folders_now(agent, chat, wanted, &directories)
                .await
        {
            let started = std::time::Instant::now();
            match self.reopen_in_place(agent, chat, wanted).await {
                Ok(options) => {
                    log::info!(
                        "[acp] session {} reopened in {} ms to ask about {wanted:?}, was {has:?}",
                        crate::logging::redact_session_id(&chat.0),
                        started.elapsed().as_millis()
                    );
                    if self.ask_rules_of(agent, chat).await? != Some(wanted) {
                        return Err(NoAskRules::Reopening);
                    }
                    rules = wanted;
                    starts_with = options;
                }
                Err(error) => {
                    // A reopen that began leaves nobody sure of the rules.
                    if is_held && self.ask_rules_of(agent, chat).await? == Some(wanted) {
                        log::info!(
                            "[acp] session {} goes on with the folders it has",
                            crate::logging::redact_session_id(&chat.0)
                        );
                    } else if !error.starts_with(ACP_SESSION_WORKING) {
                        return Err(error.into());
                    } else if has < wanted {
                        let work = self.background_work_of(agent, chat).await;
                        return Err(NoAskRules::Working(work));
                    }
                }
            }
        }
        self.set_lost_options(agent, chat, starts_with).await;
        Ok(rules)
    }

    /// The mode `chat` had before a reopen, until one is set: a reopened session
    /// starts in one of the agent's choice.
    pub(crate) fn lost_mode(&self, chat: &SessionId) -> Option<String> {
        let lost = self.lost_in_reopen.lock();
        lost.get(chat).and_then(|lost| lost.mode.clone())
    }

    /// Reopen the live session of `chat` on the agent that has it, with the ask
    /// rules `rules` and what its record says now. The mode and options it had
    /// are kept for [`Self::lost_mode`] and [`Self::set_lost_options`]. Answers
    /// the options it starts with.
    pub(super) async fn reopen_in_place(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        rules: AskRules,
    ) -> Result<Option<Vec<SessionConfigOption>>, String> {
        let mark = self.begin_in_place(agent, chat)?;
        let picks = mark.picks.clone();
        let kept = self.lost_in_reopen.lock().get(chat).cloned();
        let had_apps = self.opened_apps_of(agent, chat).unwrap_or_default();
        self.note_lost(chat, &picks).await?;
        match self.reopen_with(agent, chat, rules, mark).await {
            Ok(outcome) => {
                self.change_lost(chat, |lost| lost.replace_picked(&picks));
                // Another reopen, which a stopped turn began, is not over yet.
                if self.ask_rules_of(agent, chat).await? != Some(rules) {
                    self.doubt_opened_apps(agent, chat, had_apps);
                }
                Ok(outcome.config_options)
            }
            Err(error) => {
                // The record still has what the session had.
                let kept = kept.map(|mut lost| {
                    lost.replace_picked(&picks);
                    lost
                });
                self.put_lost(chat, kept);
                Err(error)
            }
        }
    }

    async fn reopen_with(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        ask_rules: AskRules,
        mark: ReopenMark,
    ) -> Result<SessionReopenOutcome, String> {
        let recipe = self
            .launch_recipe(chat)
            .ok_or("the host has no launch recipe for this chat")?;
        let caps = self.capabilities(agent)?;
        gate_resume_session(&caps)?;
        let directories = self
            .member_directories(agent, &chat.0, Some(ask_rules))
            .await;
        let directories = directories.unwrap_or(recipe.additional_directories);
        let additional_directories =
            filter_additional_directories(&caps, &recipe.cwd, &directories);
        let apps = self.member_apps(&chat.0);
        let saved = match &apps {
            Some(apps) => Some(self.servers_of_apps(&chat.0, apps, Some(agent)).await),
            None => self.mcp_servers_for_chat(&chat.0, Some(agent)).await,
        };
        let tx = self.command_tx(agent)?;
        let (mcp_servers, token) = self
            .prepare_reopen_mcp(
                agent,
                &chat.0,
                &recipe.cwd,
                &caps,
                saved.or(recipe.mcp_servers),
            )
            .await?;
        let opening = self.begin_opening(agent, chat, apps);
        let outcome = send_command(&tx, |reply| AcpCommand::ResumeSession {
            session_id: chat.clone(),
            cwd: recipe.cwd,
            additional_directories,
            mcp_servers,
            ask_rules,
            mark: Arc::new(mark),
            reply,
        })
        .await;
        self.settle_reopen_plan_token(&chat.0, token.as_deref(), reached_agent(&outcome));
        self.end_opening(agent, chat, opening, &outcome);
        outcome
    }

    /// What `chat` is recorded with. An option an earlier reopen lost and
    /// nobody set since counts more than the record of the session after it: it
    /// comes back before the next turn.
    pub(crate) async fn controls_of(
        &self,
        chat: &SessionId,
    ) -> Result<Option<SessionControls>, String> {
        let Some(persistence) = self.persistence() else {
            return Ok(None);
        };
        let controls = persistence.last_controls_async(&chat.0).await;
        let mut controls = controls.map_err(|_| "the options of the chat could not be read")?;
        let options = controls
            .as_mut()
            .and_then(|all| all.config_options.as_mut());
        let options = options.and_then(Value::as_array_mut);
        if let Some(lost) = self.lost_in_reopen.lock().get(chat) {
            for option in options.into_iter().flatten() {
                if let Some(was) = lost.options.iter().find(|was| option["id"] == *was.id) {
                    option["currentValue"] = was.value.to_json();
                }
            }
        }
        Ok(controls)
    }

    /// Keep the mode and options `chat` has now. The record may be older than the
    /// latest of the `picks`.
    async fn note_lost(&self, chat: &SessionId, picks: &Picks) -> Result<(), String> {
        let Some(controls) = self.controls_of(chat).await? else {
            return Ok(());
        };
        let mode = controls.modes.as_ref();
        let mode = mode.and_then(|modes| Some(modes["currentModeId"].as_str()?.to_string()));
        let options = controls.config_options.as_ref();
        let options = options.and_then(Value::as_array).into_iter().flatten();
        let options = options.filter(|option| !is_mode_option(option));
        let options = options.filter_map(|option| {
            Some(LostOption {
                id: option["id"].as_str()?.to_string(),
                is_model: option["category"] == "model" || option["id"] == "model",
                value: ConfigOptionValue::from_json(&option["currentValue"]).ok()?,
            })
        });
        let mut options: Vec<LostOption> = options.collect();
        // A switch of the model resets the values that belong to it.
        options.sort_by_key(|option| !option.is_model);
        let mut all = self.lost_in_reopen.lock();
        let lost = all.entry(chat.clone()).or_default();
        lost.options = options;
        lost.replace_picked(picks);
        lost.mode = lost.mode.take().or(mode);
        Ok(())
    }

    fn put_lost(&self, chat: &SessionId, lost: Option<Lost>) {
        let mut all = self.lost_in_reopen.lock();
        match lost {
            Some(lost) => all.insert(chat.clone(), lost),
            None => all.remove(chat),
        };
    }

    fn change_lost(&self, chat: &SessionId, change: impl FnOnce(&mut Lost)) {
        let mut all = self.lost_in_reopen.lock();
        let Some(lost) = all.get_mut(chat) else {
            return;
        };
        change(lost);
        if lost.mode.is_none() && lost.options.is_empty() {
            all.remove(chat);
        }
    }

    pub(super) fn mode_was_set(&self, chat: &SessionId) {
        self.change_lost(chat, |lost| lost.mode = None);
    }

    /// The option `id` of `chat` was set, so a reopen no longer brings back what
    /// it was before. It brings back `undone`, a value that was set while the
    /// host reopens the chat.
    pub(super) fn option_was_set(
        &self,
        chat: &SessionId,
        id: &str,
        undone: Option<&ConfigOptionValue>,
    ) {
        if is_mode_id(id) {
            self.mode_was_set(chat);
        }
        self.change_lost(chat, |lost| match undone {
            Some(value) => lost.replace(id, value),
            None => lost.options.retain(|option| option.id != id),
        });
    }

    /// The same for the model.
    pub(super) fn model_was_set(&self, chat: &SessionId, undone: Option<&str>) {
        self.change_lost(chat, |lost| match undone {
            Some(model) => {
                let kept = lost.options.iter_mut().filter(|option| option.is_model);
                kept.for_each(|option| option.value = ConfigOptionValue::Text(model.to_string()));
            }
            None => lost.options.retain(|option| !option.is_model),
        });
    }

    /// Another agent process has `chat` and gets its options from
    /// `option_restore`, which knows the lost ones ([`Self::controls_of`]).
    pub(super) fn options_moved(&self, chat: &SessionId) {
        self.change_lost(chat, |lost| lost.options.clear());
    }

    /// Set the options a reopen in place lost. `now` is what the session starts
    /// with, where that is known.
    pub(super) async fn set_lost_options(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        now: Option<Vec<SessionConfigOption>>,
    ) {
        let mut now = now.map(|options| json!(options));
        loop {
            let next = self.lost_in_reopen.lock().get(chat).cloned();
            let Some(LostOption { id, value, .. }) =
                next.and_then(|lost| lost.options.into_iter().next())
            else {
                return;
            };
            let options = now.as_ref().and_then(Value::as_array);
            let has = options.and_then(|all| all.iter().find(|option| option["id"] == *id));
            if has.is_none_or(|option| option["currentValue"] != value.to_json()) {
                let set = self.switch_option(agent, chat.clone(), id.clone(), value);
                match tokio::time::timeout(OPTION_LIMIT, set).await {
                    Ok(Ok(set)) => now = set.options.map(|options| json!(options)).or(now),
                    _ => log::warn!(
                        "[acp] session {} did not take its option {id:?} after a reopen",
                        crate::logging::redact_session_id(&chat.0)
                    ),
                }
            }
            self.option_was_set(chat, &id, None);
        }
    }
}

#[cfg(test)]
#[path = "ask_rules_tests.rs"]
mod tests;
