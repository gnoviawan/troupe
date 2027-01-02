//! A chat that is opened again goes back to the model and values it last ran on
//! (`restoreReopenedChatSelection` in `session-controls.ts`): the agent may open it on its
//! defaults, and its saved record holds the pick made last in any of its chats.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::controls::{config_options, model_snapshot};
use super::history::OpenId;
use super::launcher_options::LauncherCaller;
use super::restore::lists_model;
use super::switch::{LauncherPicks, scoped_values};
use super::types::SessionStatus;
use super::{Effect, State};
use crate::selector;

const SOURCE: &str = "acp.reopenSelection";

/// The chats that were opened again, whose model and values no heal changes (`reopenRestores`).
/// While the restore runs: the options the user set meanwhile, which it leaves alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reopened {
    chats: BTreeMap<String, Option<BTreeSet<String>>>,
    /// The saved mode each keeps where it is stricter (`reopen_mode`).
    pub(super) modes: BTreeMap<String, super::reopen_mode::KeptMode>,
}

impl Reopened {
    pub(crate) fn contains(&self, session_id: &str) -> bool {
        self.chats.contains_key(session_id)
    }

    /// The chat stays on what it runs on.
    pub(crate) fn keep(&mut self, session_id: &str) {
        self.chats.insert(session_id.to_owned(), None);
    }

    /// The user set an option (`noteUserPick`).
    pub(crate) fn picked(&mut self, session_id: &str, option: &str) {
        if let Some(Some(picks)) = self.chats.get_mut(session_id) {
            picks.insert(option.to_owned());
        }
    }

    pub(crate) fn user_picked(&self, session_id: &str, option: &str) -> bool {
        matches!(self.chats.get(session_id), Some(Some(picks)) if picks.contains(option))
    }

    pub(crate) fn forget(&mut self, session_id: &str) {
        self.chats.remove(session_id);
        self.modes.remove(session_id);
    }
}

/// `optionsToPending`: the displayed model, mode and option values.
#[must_use]
pub fn shown_picks(models: Option<&Value>, modes: Option<&Value>, options: &[Value]) -> LauncherPicks {
    let usable: Vec<Value> = options.iter().filter(|option| selector::is_usable_config_option(option)).cloned().collect();
    let part = selector::partition_config_options(&usable);
    let modes = modes.filter(|modes| modes.get("availableModes").and_then(Value::as_array).is_some_and(|list| !list.is_empty()));
    let mut shown: Vec<Value> = part.model.iter().chain(&part.thought_level).cloned().collect();
    shown.extend(selector::filter_duplicate_mode_config_options(part.rest, modes));
    let mut values = Map::new();
    for option in &shown {
        if let (Some(id), Some(stored)) = (option.get("id").and_then(Value::as_str), selector::stored_config_value(option)) {
            values.insert(id.to_owned(), Value::String(stored));
        }
    }
    let text = |value: Option<&Value>| value.and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_owned);
    let (model, _) = selector::resolve_model_option(part.model, models);
    LauncherPicks {
        model_id: text(model.as_ref().and_then(|option| option.get("currentValue"))),
        mode_id: text(modes.and_then(|modes| modes.get("currentModeId"))),
        config_values: (!values.is_empty()).then_some(values),
    }
}

impl State {
    /// `reopenedChatSelection`: the model and scoped values the chat last ran on, or `None` when
    /// it stored none. The mode is the agent's, unless the saved one is stricter (`reopen_mode`).
    pub(super) fn reopened_selection(&self, session_id: &str) -> Option<LauncherPicks> {
        let session = self.sessions.get(session_id)?;
        let control = |key: &str| session.rest.get(key).filter(|value| !value.is_null());
        let options = config_options(session);
        let shown = shown_picks(control("models"), control("modes"), options);
        let scoped = scoped_values(&shown.config_values.unwrap_or_default(), options);
        (shown.model_id.is_some() || !scoped.is_empty()).then_some(LauncherPicks {
            model_id: shown.model_id,
            mode_id: None,
            config_values: Some(scoped),
        })
    }

    /// The agent opened the chat: put it back on its own model, then its values. The open ends
    /// after that, so a prompt typed meanwhile runs on them. A model the agent no longer offers
    /// is skipped together with its values.
    pub(super) fn restore_reopened(&mut self, id: OpenId, session_id: String, picks: LauncherPicks, fx: &mut Vec<Effect>) {
        let Some(session) = self.sessions.get(&session_id).filter(|session| session.status == SessionStatus::Active) else {
            return self.finish_open(id, None, fx);
        };
        if let Some(model) = &picks.model_id
            && !lists_model(config_options(session), session.rest.get("models"), model)
        {
            fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Session {session_id} reopened without its last model: the agent no longer offers it; kept the agent's model and values"
                ),
            ));
            if self.stricter_kept_mode(&session_id).is_some() {
                self.book.reopened.chats.insert(session_id.clone(), Some(BTreeSet::new()));
                return self.start_launcher(session_id, LauncherPicks::default(), LauncherCaller::Reopen(id), fx);
            }
            self.book.reopened.keep(&session_id);
            return self.finish_open(id, None, fx);
        }
        self.book.reopened.chats.insert(session_id.clone(), Some(BTreeSet::new()));
        self.start_launcher(session_id, picks, LauncherCaller::Reopen(id), fx);
    }

    /// The restore is through. Whatever came of it, the chat's model is its own now.
    pub(super) fn reopened_restored(&mut self, session_id: &str, picks: &LauncherPicks, fx: &mut Vec<Effect>) {
        if !self.book.reopened.contains(session_id) {
            return;
        }
        self.book.reopened.keep(session_id);
        let model = self.sessions.get(session_id).and_then(model_snapshot).map(|(model, _)| model);
        if picks.model_id.is_none() || picks.model_id == model {
            let count = picks.config_values.as_ref().map_or(0, Map::len);
            fx.push(Effect::info(
                SOURCE,
                format!("Restored the last model and {count} option value(s) on reopened session {session_id}"),
            ));
        }
    }
}

#[cfg(test)]
#[path = "reopen_selection_props_tests.rs"]
mod props_tests;
