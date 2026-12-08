//! A chat's own controls between the model and the host: the set commands the model's picks
//! send (`set_mode`, `set_model`, `set_config_option`), the saved picks a model pick reads
//! first, and the wait for the agent to advertise its options again after a model switch.

use model::acp::{Effect, Event, RunId};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use ui::composer::controls::{ControlAct, ModeRow, ModeView, UsageView};

use crate::State;
use crate::composer::Host;
use crate::sync::{Pending, stored_value};

/// `PersistenceKeys.lastComposerOptions`.
fn composer_options_key(config_id: &str) -> String {
    format!("agents/composer-options/{config_id}")
}

/// One config's saved picks: patches waiting for the record's first read, then the record.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SavedPicks {
    Reading(Vec<Value>),
    /// The read failed: the patches wait, and the next pick reads again before any write, so a
    /// failed read never overwrites the saved record with a partial one.
    Unread(Vec<Value>),
    Read(Value),
}

/// `persistComposerOptions`' merge: a patch field replaces the saved one, except that
/// `configValues` merge by key and `modelValues` merge per model.
pub(crate) fn merge_picks(saved: &Value, patch: &Value) -> Value {
    let mut merged = saved.as_object().cloned().unwrap_or_default();
    let Some(patch) = patch.as_object() else {
        return Value::Object(merged);
    };
    for (k, v) in patch {
        if v.is_null() {
            continue;
        }
        let deep = match (
            k.as_str(),
            merged.get(k).and_then(Value::as_object),
            v.as_object(),
        ) {
            ("configValues", Some(old), Some(new)) => {
                let mut values = old.clone();
                values.extend(new.clone());
                Some(Value::Object(values))
            }
            ("modelValues", Some(old), Some(new)) => {
                let mut models = old.clone();
                for (model, values) in new {
                    let mut entry = models
                        .get(model)
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    entry.extend(values.as_object().cloned().unwrap_or_default());
                    models.insert(model.clone(), Value::Object(entry));
                }
                Some(Value::Object(models))
            }
            _ => None,
        };
        merged.insert(k.clone(), deep.unwrap_or_else(|| v.clone()));
    }
    Value::Object(merged)
}

impl State {
    /// `persistComposerOptions`: merge `patch` into the config's saved picks and write them,
    /// reading the record first the first time.
    pub(crate) fn save_picks(&mut self, config_id: String, patch: Value) {
        match self.chat.saved_picks.get_mut(&config_id) {
            Some(SavedPicks::Reading(queued)) => queued.push(patch),
            Some(SavedPicks::Read(saved)) => {
                let merged = merge_picks(saved, &patch);
                *saved = merged.clone();
                log::info!("[chat] saving the composer picks of {config_id}");
                self.write(
                    &composer_options_key(&config_id),
                    merged,
                    Pending::Write(composer_options_key(&config_id)),
                );
            }
            Some(SavedPicks::Unread(_)) | None => {
                let mut queued = match self.chat.saved_picks.remove(&config_id) {
                    Some(SavedPicks::Unread(queued)) => queued,
                    _ => Vec::new(),
                };
                queued.push(patch);
                self.chat
                    .saved_picks
                    .insert(config_id.clone(), SavedPicks::Reading(queued));
                let key = self.device_key(&composer_options_key(&config_id));
                self.call(
                    WsRequestType::StoreRead,
                    json!({ "key": key }),
                    Pending::SavedPicks(config_id),
                );
            }
        }
    }

    /// Reads a config's saved picks once, without writing (the launcher's restore).
    pub(crate) fn read_saved_picks(&mut self, config_id: String) {
        let queued = match self.chat.saved_picks.remove(&config_id) {
            Some(SavedPicks::Unread(queued)) => queued,
            Some(other) => {
                self.chat.saved_picks.insert(config_id, other);
                return;
            }
            None => Vec::new(),
        };
        self.chat
            .saved_picks
            .insert(config_id.clone(), SavedPicks::Reading(queued));
        let key = self.device_key(&composer_options_key(&config_id));
        self.call(
            WsRequestType::StoreRead,
            json!({ "key": key }),
            Pending::SavedPicks(config_id),
        );
    }

    /// The saved picks' first read: merge the waiting patches into it and write once.
    pub(crate) fn saved_picks_read(
        &mut self,
        config_id: String,
        result: Result<Option<Value>, WsError>,
    ) {
        let Some(SavedPicks::Reading(queued)) = self.chat.saved_picks.remove(&config_id) else {
            return;
        };
        let saved = match result {
            Ok(reply) => stored_value(reply)
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({})),
            Err(e) => {
                log::warn!(
                    "[chat] reading the saved composer picks of {config_id} failed, not saving yet: {}",
                    e.code
                );
                self.chat
                    .saved_picks
                    .insert(config_id, SavedPicks::Unread(queued));
                return;
            }
        };
        let merged = queued
            .iter()
            .fold(saved, |acc, patch| merge_picks(&acc, patch));
        self.chat
            .saved_picks
            .insert(config_id.clone(), SavedPicks::Read(merged.clone()));
        if !queued.is_empty() {
            log::info!("[chat] saving the composer picks of {config_id}");
            self.write(
                &composer_options_key(&config_id),
                merged,
                Pending::Write(composer_options_key(&config_id)),
            );
        }
        self.launch_isolation_read(&config_id);
    }

    /// Runs a control effect; any other effect comes back.
    pub(crate) fn run_control(&mut self, effect: Effect) -> Option<Effect> {
        let (kind, payload) = match &effect {
            Effect::SetMode {
                agent_id,
                session_id,
                mode_id,
                ..
            } => (
                WsRequestType::SetMode,
                json!({ "agentId": agent_id, "sessionId": session_id, "modeId": mode_id }),
            ),
            Effect::SetModel {
                agent_id,
                session_id,
                model_id,
                ..
            } => (
                WsRequestType::SetModel,
                json!({ "agentId": agent_id, "sessionId": session_id, "modelId": model_id }),
            ),
            Effect::SetConfigOption {
                agent_id,
                session_id,
                config_id,
                value,
                ..
            } => (
                WsRequestType::SetConfigOption,
                json!({ "agentId": agent_id, "sessionId": session_id, "configId": config_id, "valueId": value }),
            ),
            Effect::ReadComposerOptions { config_id, .. } => {
                let key = self.device_key(&composer_options_key(config_id));
                self.call(
                    WsRequestType::StoreRead,
                    json!({ "key": key }),
                    Pending::ComposerOptions(Box::new(effect)),
                );
                return None;
            }
            Effect::WaitForReadvertisedOptions { delay_ms, run, .. } => {
                self.chat
                    .readvertise
                    .push((self.now + delay_ms / 1000.0, *run));
                return None;
            }
            _ => return Some(effect),
        };
        log::info!("[chat] {kind:?}");
        self.call(kind, payload, Pending::Control(Box::new(effect)));
        None
    }

    /// The host's answer to a set command.
    pub(crate) fn control_settled(
        &mut self,
        effect: Effect,
        result: Result<Option<Value>, WsError>,
    ) {
        match result {
            Ok(reply) => {
                let options = reply.and_then(|r| r.as_array().cloned());
                self.acp_step(Event::ControlSet(effect, options));
            }
            Err(e) => {
                log::warn!(
                    "[chat] a control change was refused: {}: {}",
                    e.code,
                    e.message
                );
                self.acp_step(Event::ControlFailed(effect, e.message, Some(e.code)));
            }
        }
    }

    /// The saved picks a model pick asked for; an unreadable record reads as none.
    pub(crate) fn composer_options_read(
        &mut self,
        effect: Effect,
        result: Result<Option<Value>, WsError>,
    ) {
        let saved = match result {
            Ok(reply) => stored_value(reply).unwrap_or(Value::Null),
            Err(e) => {
                log::warn!("[chat] reading the saved composer picks failed: {}", e.code);
                Value::Null
            }
        };
        self.acp_step(Event::ComposerOptionsRead(effect, saved));
    }

    /// Ends the re-advertise waits that came due; returns when the next one is due.
    pub(crate) fn fire_readvertise_waits(&mut self, now: f64) -> (bool, Option<f64>) {
        let (due, waiting): (Vec<(f64, RunId)>, Vec<_>) =
            std::mem::take(&mut self.chat.readvertise)
                .into_iter()
                .partition(|w| w.0 <= now);
        self.chat.readvertise = waiting;
        let fired = !due.is_empty();
        for (_, run) in due {
            self.acp_step(Event::ReadvertiseWaitOver(run));
        }
        (
            fired,
            self.chat.readvertise.iter().map(|w| w.0).reduce(f64::min),
        )
    }
}

/// A chat's model choice: the `model`-category option (or the older `models` list), its
/// current value and the choices.
pub(crate) struct ChatModels {
    current: Option<String>,
    choices: Vec<(String, String)>,
}

impl ChatModels {
    pub(crate) fn current_name(&self) -> Option<String> {
        let current = self.current.as_deref()?;
        self.choices
            .iter()
            .find(|(id, _)| id == current)
            .map(|(_, name)| name.clone())
    }

    pub(crate) fn choices(&self) -> Vec<ui::composer::view::AgentChoice> {
        self.choices
            .iter()
            .map(|(id, name)| ui::composer::view::AgentChoice {
                id: id.clone(),
                name: name.clone(),
                picked: self.current.as_deref() == Some(id.as_str()),
                visual: None,
            })
            .collect()
    }
}

impl State {
    /// The models a chat's agent offers, when it offers a choice.
    pub(crate) fn chat_models(&self, session_id: &str) -> Option<ChatModels> {
        models_of(&self.chat.acp.sessions.get(session_id)?.rest)
    }

    /// A composer's modes for the mode chip: a chat's own, or the launcher agent's.
    pub(crate) fn mode_view(&self, host: &Host) -> Option<ModeView> {
        let modes = &match host {
            Host::Chat(id) => self.chat_modes(id)?,
            Host::Launcher(_) => self.launcher_modes(host)?,
        };
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let rows: Vec<ModeRow> = modes
            .get("availableModes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| {
                Some(ModeRow {
                    id: text(m, "id")?,
                    name: text(m, "name").unwrap_or_default(),
                    description: text(m, "description"),
                })
            })
            .collect();
        Some(ModeView {
            current: text(modes, "currentModeId").unwrap_or_default(),
            modes: rows,
            agent_name: self.shown_agent_name(host),
            open: self.draft(host).is_some_and(|d| d.mode_open),
        })
    }

    fn chat_modes(&self, id: &str) -> Option<Value> {
        let own = self.chat.acp.sessions.get(id)?;
        let not_null =
            |s: &model::acp::types::Session| s.rest.get("modes").filter(|m| !m.is_null()).cloned();
        // An armed switch shows its target's modes, current at the pick it holds
        // (`armedOptions ? armedOptions.modes : session.modes`).
        let armed = self
            .chat
            .acp
            .switch_target_session(id)
            .and_then(not_null)
            .map(|mut modes| {
                if let Some(pick) = own
                    .rest
                    .get("switching")
                    .and_then(|sw| sw.pointer("/pendingOptions/modeId"))
                    .filter(|m| m.is_string())
                {
                    modes["currentModeId"] = pick.clone();
                }
                modes
            });
        armed.or_else(|| not_null(own))
    }

    /// A chat's context window for the ring (`sessionUsage`), shown once the user wrote.
    pub(crate) fn usage_view(&self, host: &Host) -> Option<UsageView> {
        let Host::Chat(id) = host else { return None };
        let usage = self.chat.acp.session_usage.get(id)?;
        // `messages.some((m) => m.role === 'user' && !m.subagentUpdate)`: a host wake is not the user writing.
        let wrote = self
            .chat
            .acp
            .messages
            .get(id)
            .is_some_and(|m| m.iter().any(model::acp::subagent_update::is_user_turn));
        wrote.then(|| UsageView {
            used: usage.used,
            size: usage.size,
            baseline: usage.baseline_used,
            open: self.draft(host).is_some_and(|d| d.usage_open),
            compact: self.ring_compact_view(id),
            cost: model::reported_cost::reported(usage.cost.as_ref()),
        })
    }

    /// The context card's Compact button, when the chat's agent lists `/compact`.
    fn ring_compact_view(
        &self,
        session: &str,
    ) -> Option<ui::composer::selector::sheet::CompactView> {
        let listed = self.chat.acp.commands.get(session).is_some_and(|list| {
            list.iter()
                .any(|c| c.get("name").and_then(Value::as_str) == Some("compact"))
        });
        if !listed {
            return None;
        }
        let signals = self.sheet_compact_signals(session);
        let phase = self.composer.compacts.get(session).map_or(
            model::compact::CompactPhase::Idle,
            model::compact::CompactRequest::phase,
        );
        Some(ui::composer::selector::sheet::CompactView {
            phase,
            blocked: signals.active_turn || !signals.connected,
        })
    }

    /// The context card's Compact (`onSend('/compact')`): sends the command as a prompt, once
    /// while the request is pending.
    fn ring_compact(&mut self, session: &str) {
        if self.ring_compact_view(session).is_none_or(|k| k.blocked) {
            return;
        }
        let signals = self.sheet_compact_signals(session);
        let now = self.now;
        if !self
            .composer
            .compacts
            .entry(session.to_owned())
            .or_default()
            .request(now, signals)
        {
            return;
        }
        log::info!("[composer] compact requested from the context card");
        self.acp_step(Event::SendPrompt(session.to_owned(), "/compact".to_owned()));
    }

    /// Runs each chat's Compact request on its signals and clock; a settled one is dropped.
    /// Returns when a clock wants a look again.
    pub(crate) fn compact_tick(&mut self, now: f64) -> Option<f64> {
        let sessions: Vec<String> = self.composer.compacts.keys().cloned().collect();
        let mut wake: Option<f64> = None;
        for session in sessions {
            let signals = self.sheet_compact_signals(&session);
            let Some(request) = self.composer.compacts.get_mut(&session) else {
                continue;
            };
            if let Some(due) = request.tick(now, signals) {
                wake = Some(wake.map_or(due, |w: f64| w.min(due)));
            }
            if request.phase() == model::compact::CompactPhase::Idle {
                self.composer.compacts.remove(&session);
            }
        }
        wake
    }

    /// A press on the mode chip, a mode, or the ring.
    pub(crate) fn composer_control(&mut self, host: &Host, act: ControlAct) {
        match act {
            ControlAct::ModeMenu(open) => self.draft_mut(host).mode_open = open,
            ControlAct::Usage(open) => self.draft_mut(host).usage_open = open,
            ControlAct::Compact => {
                if let Host::Chat(session) = host {
                    self.ring_compact(&session.clone());
                }
            }
            ControlAct::Mode(mode_id) => {
                self.draft_mut(host).mode_open = false;
                let Host::Chat(session) = host else {
                    return self.launcher_mode_pick(host, mode_id);
                };
                // An armed switch takes the pick for its target (`handleSetMode`).
                if self.armed_config(session).is_some() {
                    log::info!("[composer] chat {session} picks mode {mode_id} for its switch");
                    match serde_json::from_value(serde_json::json!({ "modeId": mode_id })) {
                        Ok(picks) => {
                            self.acp_step(Event::SetSwitchPendingOption(session.clone(), picks))
                        }
                        Err(e) => log::warn!("[composer] unreadable switch pick: {e}"),
                    }
                    return;
                }
                log::info!("[composer] chat {session} mode: {mode_id}");
                self.acp_step(Event::SetMode(session.clone(), mode_id));
            }
        }
    }
}

/// The models a session's options offer, when they offer a choice.
pub(crate) fn models_of(rest: &model::acp::types::Object) -> Option<ChatModels> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let option = rest
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| {
            options
                .iter()
                .find(|o| text(o, "category").as_deref() == Some("model"))
        });
    let models = match option {
        Some(option) => ChatModels {
            current: text(option, "currentValue"),
            choices: option
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|o| Some((text(o, "value")?, text(o, "name").unwrap_or_default())))
                .collect(),
        },
        None => {
            let models = rest.get("models").filter(|m| !m.is_null())?;
            ChatModels {
                current: text(models, "currentModelId"),
                choices: models
                    .get("availableModels")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        Some((text(m, "modelId")?, text(m, "name").unwrap_or_default()))
                    })
                    .collect(),
            }
        }
    };
    (!models.choices.is_empty()).then_some(models)
}
