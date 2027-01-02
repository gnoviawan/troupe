//! The model, effort and mode of an OpenCode chat.
//!
//! OpenCode reports what it runs with and never echoes a stale value. So its replies and its
//! own changes are taken as they are, and a change it makes in a chat in use stays. Its legacy
//! `modes` and its `mode` option are one setting: here the mode path owns it.

use serde_json::{Map, Value, json};

use super::controls::{ConfigOptionsUpdateEvent, ModeUpdateEvent, align_model_projection, config_options};
use super::switch::LauncherPicks;
use super::types::Session;
use super::{Effect, Env, State};

/// The id of OpenCode's mode option.
pub const MODE: &str = "mode";
const SOURCE: &str = "acp.opencode";

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// A saved record with one place for the mode. Older `/` menu picks saved `configValues.mode`,
/// which overrode every later pick of the mode chip. `modeId` wins where both are saved.
#[must_use]
pub fn migrate(saved: &Value) -> Value {
    let mut record = saved.clone();
    let old = record.get_mut("configValues").and_then(Value::as_object_mut).and_then(|values| values.shift_remove(MODE));
    if let Some(models) = record.get_mut("modelValues").and_then(Value::as_object_mut) {
        for values in models.values_mut().filter_map(Value::as_object_mut) {
            values.shift_remove(MODE);
        }
    }
    if let Some(old) = old.filter(|old| old.as_str().is_some_and(|m| !m.is_empty()))
        && text(&record, "modeId").is_none()
    {
        record["modeId"] = old;
    }
    record
}

/// Whether `saved` holds a mode under the old key.
#[must_use]
pub fn needs_migration(saved: &Value) -> bool {
    saved.get("configValues").and_then(|values| values.get(MODE)).is_some()
        || saved.get("modelValues").and_then(Value::as_object).is_some_and(|models| models.values().any(|v| v.get(MODE).is_some()))
}

fn listed_modes(session: &Session) -> Option<&Vec<Value>> {
    session.rest.get("modes")?.get("availableModes")?.as_array().filter(|modes| !modes.is_empty())
}

fn lists(modes: &[Value], mode: &str) -> bool {
    modes.iter().any(|m| text(m, "id") == Some(mode))
}

fn mode_option(options: &[Value]) -> Option<&Value> {
    options.iter().find(|o| text(o, "id") == Some(MODE))
}

/// Show `mode` in the option too.
fn option_follows(session: &mut Session, mode: &str) {
    let options = session.rest.get_mut("configOptions").and_then(Value::as_array_mut);
    if let Some(option) = options.and_then(|o| o.iter_mut().find(|o| text(o, "id") == Some(MODE))) {
        option["currentValue"] = json!(mode);
    }
}

/// Show the option's mode and list in the legacy view too. Agents added while the chat is open
/// reach the option alone.
fn modes_follow(session: &mut Session) {
    let Some(option) = mode_option(config_options(session)) else { return };
    let Some(mode) = text(option, "currentValue").map(str::to_owned) else { return };
    let listed: Vec<Value> = option
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|choice| {
            let id = text(choice, "value")?;
            let mut entry = json!({ "id": id, "name": text(choice, "name").unwrap_or(id) });
            if let Some(about) = text(choice, "description") {
                entry["description"] = json!(about);
            }
            Some(entry)
        })
        .collect();
    if listed.is_empty() {
        return;
    }
    session.rest.insert("modes".into(), json!({ "currentModeId": mode, "availableModes": listed }));
}

fn values(options: &[Value]) -> Map<String, Value> {
    options.iter().filter(|o| text(o, "id") != Some(MODE)).filter_map(|o| Some((text(o, "id")?.to_owned(), o.get("currentValue")?.clone()))).collect()
}

impl State {
    /// Whether `config_id` runs OpenCode behind the host's adapter. With no agent of it running,
    /// the config tells.
    #[must_use]
    pub fn opencode_runs(&self, config_id: &str) -> bool {
        let mut live = self
            .config_to_live_agent
            .iter()
            .filter(|(key, _)| key.split('\0').next() == Some(config_id))
            .filter_map(|(_, agent)| self.agents.get(agent.as_str()?)?.get("capabilities"))
            .peekable();
        if live.peek().is_some() {
            return live.any(|caps| super::opencode::capability(caps).is_some());
        }
        self.opencode_config(config_id)
    }

    /// [`Self::is_opencode`], or for a chat whose agent does not run, [`Self::opencode_runs`].
    #[must_use]
    pub fn opencode_chat(&self, session_id: &str, config_id: Option<&str>) -> bool {
        let agent = self.sessions.get(session_id).and_then(|s| self.agents.get(&s.agent_id)).and_then(|a| a.get("capabilities"));
        match agent {
            Some(caps) => super::opencode::capability(caps).is_some(),
            None => config_id.is_some_and(|id| self.opencode_runs(id)),
        }
    }

    /// OpenCode 2.6 lists its modes in the option alone. The host adds the legacy view; a chat
    /// recorded before that gets it here.
    pub(super) fn opencode_fill_modes(&mut self, session_id: &str) {
        if self.is_opencode(session_id)
            && let Some(session) = self.sessions.get_mut(session_id)
            && listed_modes(session).is_none()
        {
            modes_follow(session);
        }
    }

    fn opencode_has_modes(&mut self, session_id: &str) -> bool {
        self.opencode_fill_modes(session_id);
        self.is_opencode(session_id) && self.sessions.get(session_id).and_then(listed_modes).is_some()
    }

    /// Whether a set of `option` on this chat goes through the mode path.
    pub(super) fn opencode_mode_set(&mut self, session_id: &str, option: &str) -> bool {
        option == MODE && self.opencode_has_modes(session_id)
    }

    /// The mode was set: the option shows it too.
    pub(super) fn opencode_mode_taken(&mut self, session_id: &str, mode: &str) {
        if self.is_opencode(session_id)
            && let Some(session) = self.sessions.get_mut(session_id)
        {
            option_follows(session, mode);
        }
    }

    /// A reply to a set was taken: the legacy modes follow it.
    pub(super) fn opencode_options_taken(&mut self, session_id: &str) {
        if self.is_opencode(session_id)
            && let Some(session) = self.sessions.get_mut(session_id)
        {
            modes_follow(session);
        }
    }

    pub(super) fn on_opencode_mode(&mut self, event: ModeUpdateEvent, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let session_id = event.session_id.as_str();
        if let (Some(session), Some(mode)) = (self.sessions.get_mut(session_id), event.current_mode_id.as_str()) {
            let available = event.available_modes.filter(|m| !m.is_empty()).or_else(|| listed_modes(session).cloned()).unwrap_or_default();
            session.rest.insert("modes".into(), json!({ "currentModeId": mode, "availableModes": available }));
            option_follows(session, mode);
        }
        self.cache_options_from_session(session_id, env, fx);
    }

    pub(super) fn on_opencode_options(&mut self, event: ConfigOptionsUpdateEvent, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let session_id = event.session_id.as_str();
        let own_change = self.opencode_settled(session_id);
        if let Some(session) = self.sessions.get_mut(session_id) {
            let before = config_options(session);
            let moved = !before.is_empty() && values(before) != values(&event.config_options);
            session.rest.insert("configOptions".into(), Value::Array(event.config_options));
            modes_follow(session);
            align_model_projection(session);
            self.set_index_model(session_id);
            if moved && own_change && !self.book.reopened.contains(session_id) {
                // A command of OpenCode chose this. No heal puts the saved pick back.
                self.book.reopened.keep(session_id);
                fx.push(Effect::info(SOURCE, format!("[acp-opencode] kept the options OpenCode chose on session {session_id}")));
            }
        }
        self.cache_options_from_session(session_id, env, fx);
    }

    /// The chat is in use and nothing of this client is setting its options: a change now is
    /// OpenCode's own.
    fn opencode_settled(&self, session_id: &str) -> bool {
        let Some(session) = self.sessions.get(session_id) else { return false };
        let used = session.active_turn
            || session.rest.get("latestPromptTurnId").is_some_and(Value::is_string)
            || self.messages.get(session_id).is_some_and(|m| m.iter().any(super::subagent_update::is_user_turn));
        let busy = self.healing(session_id)
            || self.book.latest_model_pick.contains_key(session_id)
            || self.book.picks_on_the_way.any(session_id)
            || self.book.launchers.values().any(|run| run.session_id() == session_id)
            || self.book.launcher_waiting.iter().any(|(id, ..)| id == session_id);
        used && !busy
    }

    /// The record a heal of `session_id` reads.
    pub(super) fn opencode_heal_record(&mut self, session_id: &str, config_id: &str, saved: Value, fx: &mut Vec<Effect>) -> Value {
        if !self.opencode_has_modes(session_id) || !needs_migration(&saved) {
            return saved;
        }
        let record = migrate(&saved);
        fx.push(Effect::info(SOURCE, format!("[acp-opencode] moved the saved mode of {config_id} to modeId")));
        // The app drops the old key when it writes the record.
        fx.push(Effect::PersistComposerOptions { config_id: config_id.to_owned(), patch: json!({}) });
        record
    }

    /// Launcher picks with the mode on the mode path alone.
    pub(super) fn opencode_picks(&mut self, session_id: &str, mut picks: LauncherPicks) -> LauncherPicks {
        if !self.opencode_has_modes(session_id) {
            return picks;
        }
        let Some(values) = picks.config_values.as_mut() else { return picks };
        let old = values.shift_remove(MODE);
        if values.is_empty() {
            picks.config_values = None;
        }
        if picks.mode_id.as_deref().is_none_or(str::is_empty) {
            let modes = self.sessions.get(session_id).and_then(listed_modes);
            picks.mode_id = old.as_ref().and_then(Value::as_str).filter(|m| modes.is_some_and(|modes| lists(modes, m))).map(str::to_owned);
        }
        picks
    }
}

#[cfg(test)]
#[path = "opencode_controls_tests.rs"]
mod tests;
