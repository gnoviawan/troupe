//! A new agent process starts on the agent's own defaults, whatever the chat
//! ran with. A reopen puts the chat's saved model and option values (such as
//! its effort) back before anyone prompts it, so a host move with no client
//! watching keeps them too (#3503).
//!
//! What decides when the agent asks is not loosened here. Its mode is left
//! alone, and an approval option comes back only where the chat asked more.
//! What the agent has instead is recorded, for the checks that rely on it.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::{timeout, timeout_at, Instant};

use super::*;
use crate::acp::approval_reach::{
    is_approval_option, is_mode_id, is_mode_option, surely_asks_more,
};

/// One option's switch.
const SET_WAIT: Duration = Duration::from_secs(10);
/// All of them together. The chat is open already, so a wedged agent must not
/// hold the reopen's answer for longer.
const RESTORE_WAIT: Duration = Duration::from_secs(30);
/// An agent that leaves this many in a row unanswered takes none of them.
const MAX_UNANSWERED: usize = 2;
/// How long a reopen waits for a slow disk before it goes on without the record.
const RECORD_WAIT: Duration = Duration::from_secs(5);

impl AcpManager {
    /// The options the chat ran with, from its history. Read before a reopen:
    /// the new agent's first report replaces them there.
    pub(super) async fn saved_options(&self, session_id: &str) -> Vec<Value> {
        let controls = self.controls_of(&SessionId(session_id.to_string())).await;
        match controls
            .ok()
            .flatten()
            .and_then(|controls| controls.config_options)
        {
            Some(Value::Array(options)) => options,
            _ => Vec::new(),
        }
    }

    /// Set every value of `saved` the agent did not report in `outcome`, which
    /// then carries what the agent runs with. A value it no longer offers or
    /// refuses stays as the agent reports it.
    pub(super) async fn restore_options(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
        saved: &[Value],
        outcome: &mut SessionReopenOutcome,
    ) {
        // An agent that already held the chat still runs its values.
        if outcome.answered_by_host {
            return;
        }
        let Some(mut reported) = outcome.config_options.as_ref().map(|now| json!(now)) else {
            return;
        };
        self.options_moved(session_id);
        let chat = crate::logging::redact_session_id(&session_id.0);
        let mut restored = 0;
        let deadline = Instant::now() + RESTORE_WAIT;
        let mut unanswered = 0;
        // First what makes the agent ask, whatever becomes of the others. Then
        // the model: a switch resets the values that belong to it.
        let mut in_order: Vec<&Value> = saved.iter().collect();
        in_order.sort_by_key(|option| (!decides_approval(option), !is_model(option)));
        for option in in_order {
            let Some((id, value)) = value_to_set(option, &reported) else {
                if is_model(option) && !runs_with(option, &reported) {
                    log::info!(
                        "[acp] chat {chat} reopened without its last model; its option values stay the agent's"
                    );
                    break;
                }
                continue;
            };
            let Ok(wire) = ConfigOptionValue::from_json(&value) else {
                continue;
            };
            // Even a switch whose time is up would still reach the agent.
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let set = self.set_config_option(agent_id, session_id.clone(), id.clone(), wire);
            let until = deadline.min(now + SET_WAIT);
            let set = timeout_at(until, set).await;
            unanswered = if set.is_err() { unanswered + 1 } else { 0 };
            match set {
                Ok(Ok(Some(options))) => reported = json!(options),
                Ok(Ok(None)) => set_current(&mut reported, &id, value),
                Ok(Err(error)) => {
                    log::warn!(
                        "[acp] agent {agent_id} refused the saved '{id}' of chat {chat}: {error}"
                    );
                    if is_model(option) {
                        break;
                    }
                    continue;
                }
                Err(_) => {
                    log::warn!(
                        "[acp] agent {agent_id} did not take the saved '{id}' of chat {chat} in time"
                    );
                    if is_model(option) || unanswered == MAX_UNANSWERED {
                        break;
                    }
                    continue;
                }
            }
            restored += 1;
            if is_model(option) && !runs_with(option, &reported) {
                log::info!("[acp] agent {agent_id} kept another model than the saved one of chat {chat}; its option values stay the agent's");
                break;
            }
        }
        if restored == 0 {
            return;
        }
        log::info!("[acp] chat {chat} reopened on agent {agent_id}: restored {restored} option(s)");
        if let Ok(options) = serde_json::from_value::<Vec<SessionConfigOption>>(reported) {
            if let Some(models) = events::models_from_config_options(Some(&options)) {
                outcome.models = Some(models);
            }
            outcome.config_options = Some(options);
        }
    }
}

/// The options a session is recorded with.
#[derive(Debug, PartialEq)]
pub(super) enum Recorded {
    /// `None` for a session without options or without a record.
    Options(Option<Value>),
    /// There may be some.
    Unread,
}

/// The options `session_id` is recorded with. While the disk is too slow to
/// write out the newest ones, those it has.
pub(super) async fn recorded_options(
    persistence: Option<&Arc<SessionPersistence>>,
    session_id: &str,
) -> Recorded {
    let Some(persistence) = persistence else {
        return Recorded::Options(None);
    };
    let _ = timeout(RECORD_WAIT, persistence.flush_session(session_id)).await;
    let read = persistence.last_controls_async(session_id);
    match timeout(RECORD_WAIT, read).await {
        Ok(Ok(controls)) => Recorded::Options(controls.and_then(|all| all.config_options)),
        Ok(Err(SessionPersistenceError::SessionNotFound)) => Recorded::Options(None),
        _ => {
            let chat = crate::logging::redact_session_id(session_id);
            log::warn!("[acp] chat {chat} reopens although its options could not be read");
            Recorded::Unread
        }
    }
}

/// The agent answered a reopen. Where it has other approval options than
/// `recorded` before, publish them, so that nobody goes by the old ones. The
/// other options stay as recorded, or as set during the reopen (`picks`): they
/// come back ([`AcpManager::restore_options`]).
pub(super) fn publish_approval_options(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session_id: &SessionId,
    recorded: Recorded,
    picks: &[(String, Value)],
    reported: Option<&[SessionConfigOption]>,
) {
    let Some(reported) = reported else {
        return;
    };
    let Some(options) = with_approval_of(&json!(reported), recorded, picks) else {
        return;
    };
    let options = serde_json::from_value(options);
    let event = ConfigOptionsUpdateEvent {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        config_options: options.unwrap_or_else(|_| reported.to_vec()),
    };
    events::fan_out(
        sinks,
        Some(session_id.0.as_str()),
        events::EVENT_CONFIG_OPTIONS_UPDATE,
        &event,
    );
}

/// `recorded` with the `picks` and the approval options of `reported`; `None`
/// when it has those. Of an unread record only the approval options are known:
/// the others are the agent's own and would replace the user's.
fn with_approval_of(
    reported: &Value,
    recorded: Recorded,
    picks: &[(String, Value)],
) -> Option<Value> {
    let approval = reported.as_array()?.iter();
    let approval: Vec<&Value> = approval.filter(|now| decides_approval(now)).collect();
    let mut recorded = match recorded {
        Recorded::Options(Some(options)) => options,
        Recorded::Options(None) => return (!approval.is_empty()).then(|| reported.clone()),
        Recorded::Unread => return (!approval.is_empty()).then(|| json!(approval)),
    };
    for (id, value) in picks {
        set_current(&mut recorded, id, value.clone());
    }
    let Value::Array(mut options) = recorded else {
        return None;
    };
    let mut differs = false;
    for now in approval {
        let was = options.iter_mut().find(|was| was["id"] == now["id"]);
        match was {
            Some(was) if was["currentValue"] == now["currentValue"] => continue,
            Some(was) => *was = now.clone(),
            None => options.push(now.clone()),
        }
        differs = true;
    }
    differs.then_some(Value::Array(options))
}

/// Whether `option` decides when the agent asks, and is not its mode.
fn decides_approval(option: &Value) -> bool {
    let id = text(option, "id").unwrap_or_default();
    is_approval_option(id) && !is_mode_id(id) && !is_mode_option(option)
}

fn text<'a>(option: &'a Value, key: &str) -> Option<&'a str> {
    option.get(key).and_then(Value::as_str)
}

fn is_model(option: &Value) -> bool {
    text(option, "category") == Some("model")
}

fn find<'a>(options: &'a Value, id: &str) -> Option<&'a Value> {
    options
        .as_array()?
        .iter()
        .find(|option| text(option, "id") == Some(id))
}

fn runs_with(saved: &Value, reported: &Value) -> bool {
    text(saved, "id")
        .and_then(|id| find(reported, id))
        .is_some_and(|now| now.get("currentValue") == saved.get("currentValue"))
}

/// Whether `option` offers `value`; a select may group its values.
fn offers(option: &Value, value: &Value) -> bool {
    if value.is_boolean() {
        return option.get("currentValue").is_some_and(Value::is_boolean);
    }
    let entries = option.get("options").and_then(Value::as_array);
    entries.into_iter().flatten().any(|entry| {
        entry.get("value") == Some(value)
            || entry
                .get("options")
                .and_then(Value::as_array)
                .is_some_and(|group| group.iter().any(|entry| entry.get("value") == Some(value)))
    })
}

/// The id and value of `saved` when the agent offers it and runs another. One
/// that decides when the agent asks only where it asks more than now.
fn value_to_set(saved: &Value, reported: &Value) -> Option<(String, Value)> {
    let id = text(saved, "id")?;
    let value = saved.get("currentValue")?;
    let now = find(reported, id)?;
    let is_mode = is_mode_option(saved) || is_mode_option(now) || is_mode_id(id);
    let loosens = is_approval_option(id) && !surely_asks_more(id, value, &now["currentValue"]);
    (!is_mode && !loosens && now.get("currentValue") != Some(value) && offers(now, value))
        .then(|| (id.to_string(), value.clone()))
}

fn set_current(options: &mut Value, id: &str, value: Value) {
    let options = options.as_array_mut().into_iter().flatten();
    for option in options {
        if text(option, "id") == Some(id) {
            option["currentValue"] = value.clone();
        }
    }
}

#[cfg(test)]
#[path = "option_restore_tests.rs"]
mod tests;
