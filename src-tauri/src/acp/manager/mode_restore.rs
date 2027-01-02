//! What a reopen brings back: the saved options (`option_restore`), sent with
//! the request where the agent takes them so (`initial_options`), and then
//! the saved mode of a chat a client opens, where that mode is stricter than
//! the one the agent opened it in. A looser saved mode never comes back.

use serde_json::{json, Value};

use super::initial_options::InitialOptions;
use super::reopen_gate::Restoring;
use super::*;
use crate::acp::approval_reach::{
    is_mode_option, mode_option_value, mode_spans, mode_surely_stricter,
};
use crate::acp::session_payload::SessionControls;

/// How long the agent may take to switch the mode.
const MODE_WAIT: Duration = Duration::from_secs(10);

/// The key in `_meta` of the modes a reopen answers with. It tells the client
/// which saved mode the chat keeps where that is stricter, and how strict each
/// mode is, so that a model switch of the client's own does not loosen it.
const KEEP_MODE_KEY: &str = "troupe/keepMode";

fn tell_client(outcome: &mut SessionReopenOutcome, agent: &str, saved: &str) {
    if let (Some(modes), Some(reach)) = (outcome.modes.as_mut(), mode_spans(agent)) {
        let keep = json!({ "mode": saved, "reach": reach });
        modes
            .meta
            .get_or_insert_with(Meta::new)
            .insert(KEEP_MODE_KEY.to_string(), keep);
    }
}

/// Who reopens a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reopener {
    Client,
    /// The host moves the chat, or reopens it for a message of its own.
    Host,
    /// An import only reads the history.
    Import,
}

impl Reopener {
    pub(super) fn of(moving: Option<&HostMove>, import: bool) -> Self {
        match (import, moving) {
            (true, _) => Self::Import,
            (false, Some(_)) => Self::Host,
            (false, None) => Self::Client,
        }
    }
}

/// What a chat ran with before its reopen.
pub(super) struct Saved {
    options: Vec<Value>,
    mode: Option<String>,
    initial: InitialOptions,
    restoring: Option<Restoring>,
}

/// The mode `controls` name. A switch of the mode is recorded as a mode, and
/// the mode option beside it may be older.
fn saved_mode(controls: &SessionControls) -> Option<String> {
    let by_mode = controls
        .modes
        .as_ref()
        .and_then(|modes| modes["currentModeId"].as_str())
        .filter(|mode| !mode.is_empty());
    by_mode
        .or_else(|| controls.config_options.as_ref().and_then(mode_option_value))
        .map(str::to_string)
}

/// The modes `outcome` reports.
fn reported_modes(outcome: &SessionReopenOutcome) -> Vec<String> {
    let by_mode = outcome
        .modes
        .as_ref()
        .map(|modes| modes.current_mode_id.0.to_string());
    let options = json!(outcome.config_options);
    let by_option = mode_option_value(&options).map(str::to_string);
    let mut modes: Vec<String> = by_mode.into_iter().chain(by_option).collect();
    modes.dedup();
    modes
}

/// How `outcome`'s agent takes a mode.
#[derive(Debug, PartialEq, Eq)]
enum Switch {
    Mode,
    Option(String),
}

/// How to put the session in `saved`, when the agent offers that mode and it
/// is stricter than every mode the agent reports.
fn stricter_switch(agent: &str, saved: &str, outcome: &SessionReopenOutcome) -> Option<Switch> {
    let now = reported_modes(outcome);
    if now.is_empty()
        || !now
            .iter()
            .all(|now| mode_surely_stricter(agent, saved, now))
    {
        return None;
    }
    let listed = outcome
        .modes
        .as_ref()
        .map(|modes| modes.available_modes.as_slice())
        .filter(|modes| !modes.is_empty());
    if let Some(modes) = listed {
        return modes
            .iter()
            .any(|mode| mode.id.0.as_ref() == saved)
            .then_some(Switch::Mode);
    }
    let options = json!(outcome.config_options);
    let option = options.as_array()?.iter().find(|o| is_mode_option(o))?;
    let id = option["id"].as_str()?;
    super::option_restore::offers(option, &json!(saved)).then(|| Switch::Option(id.to_string()))
}

/// `outcome` with the session in `mode`.
fn show_mode(outcome: &mut SessionReopenOutcome, mode: &str) {
    if let Some(modes) = outcome.modes.as_mut() {
        modes.current_mode_id = mode.to_string().into();
    }
    let Some(options) = outcome.config_options.as_ref() else {
        return;
    };
    let mut options = json!(options);
    for option in options.as_array_mut().into_iter().flatten() {
        if is_mode_option(option) {
            option["currentValue"] = json!(mode);
        }
    }
    if let Ok(options) = serde_json::from_value(options) {
        outcome.config_options = Some(options);
    }
}

impl AcpManager {
    /// The registry id to judge the modes of `agent_id` by.
    fn mode_agent(&self, agent_id: &AgentId) -> String {
        if let Some(launch) = self.agent_launch(agent_id) {
            if is_claude_agent_acp(&launch.config) {
                return "claude-acp".to_string();
            }
            if crate::acp::vendor::launches_pi(&launch.config) {
                return "pi-acp".to_string();
            }
        }
        if let Some(kind) = self.opencode_kind(agent_id) {
            return kind.to_string();
        }
        self.agent_config_id(agent_id).unwrap_or_default()
    }

    /// Read what `chat` ran with, before `agent_id` reopens it under `mark`.
    /// Prompts wait from here until [`Self::restore_saved`] is through.
    pub(super) async fn saved_for_reopen(
        &self,
        agent_id: &AgentId,
        chat: &SessionId,
        mark: &ReopenMark,
        capabilities: &AgentCapabilities,
        by: Reopener,
    ) -> Saved {
        let controls = self.controls_of(chat).await.ok().flatten();
        // The crew puts a member's chat in its mode before each turn.
        // Pi keeps no mode of its own and opens every chat without approvals.
        let keeps = by == Reopener::Client
            || (by == Reopener::Host && self.mode_agent(agent_id) == "pi-acp");
        let own_mode = keeps && crate::crew::asking::ask_rules_of(&chat.0) == AskRules::None;
        let mode = controls.as_ref().filter(|_| own_mode).and_then(saved_mode);
        let options = match controls.and_then(|controls| controls.config_options) {
            Some(Value::Array(options)) => options,
            _ => Vec::new(),
        };
        let initial = match by {
            Reopener::Import => InitialOptions::none(),
            _ => InitialOptions::of_saved(&options).for_agent(capabilities),
        };
        mark.set_initial(initial.clone());
        let any = !options.is_empty() || mode.is_some();
        Saved {
            restoring: any.then(|| self.begin_restoring(agent_id, chat)),
            options,
            mode,
            initial,
        }
    }

    /// The agent opened `chat`: put back what `saved` holds.
    pub(super) async fn restore_saved(
        &self,
        agent_id: &AgentId,
        chat: &SessionId,
        saved: Saved,
        outcome: &mut SessionReopenOutcome,
    ) {
        self.settle_fresh_session(agent_id, chat, outcome).await;
        let Some(restoring) = saved.restoring else {
            return;
        };
        restoring.opened();
        if outcome.answered_by_host {
            return;
        }
        if !saved.initial.is_empty() {
            log::info!(
                "[acp] chat {} reopened with {} of {} initial option(s)",
                crate::logging::redact_session_id(&chat.0),
                saved.initial.applied(outcome.config_options.as_deref()),
                saved.initial.len()
            );
        }
        if !saved.options.is_empty() {
            let option_mode = |outcome: &SessionReopenOutcome| {
                mode_option_value(&json!(outcome.config_options)).map(str::to_string)
            };
            let before = option_mode(outcome);
            self.restore_options(agent_id, chat, &saved.options, outcome)
                .await;
            // A model switch may have moved the mode.
            let after = option_mode(outcome);
            if after != before {
                if let (Some(after), Some(modes)) = (after, outcome.modes.as_mut()) {
                    modes.current_mode_id = after.into();
                }
            }
        }
        // After the model, which decides the modes there are.
        if let Some(mode) = saved.mode {
            self.restore_mode(agent_id, chat, &mode, outcome).await;
            tell_client(outcome, &self.mode_agent(agent_id), &mode);
        }
    }

    /// Give the fresh session `to` what `from` ran with. False when `from`
    /// saved no options.
    pub(super) async fn carry_saved(
        &self,
        agent_id: &AgentId,
        from: &SessionId,
        to: &SessionId,
        outcome: &mut SessionReopenOutcome,
    ) -> bool {
        let Some(controls) = self.controls_of(from).await.ok().flatten() else {
            return false;
        };
        let mode = saved_mode(&controls);
        let options = match controls.config_options {
            Some(Value::Array(options)) => options,
            _ => Vec::new(),
        };
        let any = !options.is_empty();
        let saved = Saved {
            restoring: Some(self.begin_restoring(agent_id, to)),
            options,
            mode,
            initial: InitialOptions::none(),
        };
        self.restore_saved(agent_id, to, saved, outcome).await;
        any
    }

    async fn restore_mode(
        &self,
        agent_id: &AgentId,
        chat: &SessionId,
        saved: &str,
        outcome: &mut SessionReopenOutcome,
    ) {
        let agent = self.mode_agent(agent_id);
        let Some(switch) = stricter_switch(&agent, saved, outcome) else {
            return;
        };
        let name = crate::logging::redact_session_id(&chat.0);
        let switching = async {
            match switch {
                Switch::Mode => {
                    let reported = self
                        .switch_mode(agent_id, chat.clone(), saved.to_string())
                        .await?;
                    Ok((reported, None))
                }
                Switch::Option(id) => {
                    let value = ConfigOptionValue::Text(saved.to_string());
                    let set = self
                        .switch_option(agent_id, chat.clone(), id, value)
                        .await?;
                    Ok::<_, String>((set.reported, set.options))
                }
            }
        };
        let (reported, options) = match tokio::time::timeout(MODE_WAIT, switching).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(error)) => {
                log::warn!("[acp] agent {agent_id} refused the saved mode of chat {name}: {error}");
                return;
            }
            Err(_) => {
                log::warn!(
                    "[acp] agent {agent_id} did not take the saved mode of chat {name} in time"
                );
                return;
            }
        };
        if let Some(options) = options {
            outcome.config_options = Some(options);
            if let Some(mode) = mode_option_value(&json!(outcome.config_options)) {
                let mode = mode.to_string();
                show_mode(outcome, &mode);
            }
        } else {
            // An agent may take the switch and name another mode.
            let other = reported
                .first()
                .filter(|_| !reported.iter().any(|m| m == saved));
            show_mode(outcome, other.map_or(saved, String::as_str));
        }
        if reported_modes(outcome).iter().all(|now| now == saved) {
            log::info!("[acp] chat {name} reopened on agent {agent_id} in its stricter saved mode");
        } else {
            log::warn!(
                "[acp] agent {agent_id} kept another mode than the saved one of chat {name}"
            );
        }
    }
}

#[cfg(test)]
#[path = "mode_restore_tests.rs"]
mod tests;
