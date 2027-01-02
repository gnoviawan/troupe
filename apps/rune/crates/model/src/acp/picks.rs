//! The user's own control picks: `setMode`, `setModel` and
//! `setConfigOption` in `slices/prompt.ts`, with the composer record each
//! pick saves (`persistComposerOptions` and `modelValuesPatch` in
//! `composer-options.ts`).
//!
//! A pick is two steps, as sending is. The action returns the set command
//! (`Effect::SetMode`, `SetModel`, `SetConfigOption`); the app sends it and,
//! once the agent acknowledged it, hands the same effect back as
//! [`Event::ControlSet`](super::Event::ControlSet) with the agent's reply. No
//! event is sure to echo the applied value, so the acknowledgement applies it.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::controls::{
    MODEL_CATEGORY, align_model_projection, category, config_options, mark_echo_logged,
    merge_config_options, model_catalog, model_snapshot,
};
use super::picks_on_the_way::Sent;
use super::restore::RunId;
use super::session::creation_values_for;
use super::{Effect, Env, State};

/// A mode-category option (Claude's permission mode) stays agent-wide.
pub(super) const MODE_CATEGORY: &str = "mode";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickOptions {
    /// `false` applies the pick without saving it as the user's choice.
    #[serde(default)]
    pub persist: Option<bool>,
}

impl PickOptions {
    fn saves(options: Option<&Self>) -> bool {
        options.and_then(|options| options.persist) != Some(false)
    }
}

pub(super) fn unknown_session(session_id: &str) -> Effect {
    Effect::rejected(format!("unknown session {session_id}"))
}

/// `String(value)` for a boolean pick, the value itself otherwise.
fn stored(value: &Value) -> Value {
    match value {
        Value::Bool(flag) => json!(flag.to_string()),
        other => other.clone(),
    }
}

fn single(key: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(key.to_owned(), value);
    Value::Object(map)
}

/// What a pick of a model saves; `option` is the id of the chat's model option.
pub(super) fn model_patch(option: Option<&Value>, model: &Value) -> Value {
    let mut patch = single("modelId", model.clone());
    if let Some(option) = option {
        patch["configValues"] = single(&super::js::string_of(Some(option)), model.clone());
    }
    patch
}

/// What a pick of another option saves. A value that follows the model is saved for `model` too,
/// when it is known.
pub(super) fn value_patch(id: &str, stored: Value, model: Option<&str>, options: &[Value]) -> Value {
    let values = single(id, stored);
    let mut patch = single("configValues", values.clone());
    let scoped = options.iter().any(|option| {
        option.get("id").and_then(Value::as_str) == Some(id)
            && !matches!(category(option), Some(MODEL_CATEGORY | MODE_CATEGORY))
    });
    if let Some(model) = model.filter(|model| scoped && !model.is_empty()) {
        patch["modelValues"] = single(model, values);
    }
    patch
}

impl State {
    pub(super) fn current_model(&self, session_id: &str) -> Option<String> {
        self.sessions
            .get(session_id)
            .and_then(model_snapshot)
            .map(|(model_id, _)| model_id)
    }

    pub(crate) fn set_mode(
        &mut self,
        session_id: String,
        mode_id: String,
        run: Option<RunId>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(session) = self.sessions.get(&session_id) else {
            fx.push(unknown_session(&session_id));
            return;
        };
        let agent_id = session.agent_id.clone();
        let pick = run.is_none().then(|| self.book.picks_on_the_way.send(&session_id, Sent::default()));
        if pick.is_some() {
            self.kept_mode_picked(&session_id, None);
        }
        fx.push(Effect::SetMode {
            agent_id,
            session_id,
            mode_id,
            pick,
            run,
            retried: false,
        });
    }

    pub(crate) fn set_model(
        &mut self,
        session_id: String,
        model_id: String,
        options: Option<PickOptions>,
        run: Option<RunId>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(session) = self.sessions.get(&session_id) else {
            fx.push(unknown_session(&session_id));
            return;
        };
        let model_option = config_options(session)
            .iter()
            .find(|option| category(option) == Some(MODEL_CATEGORY))
            .map(|option| option.get("id").cloned().unwrap_or(Value::Null));
        let agent_id = session.agent_id.clone();
        let own = !PickOptions::saves(options.as_ref());
        let sent = Sent { model: Some(model_id.clone()), option: None, own };
        let pick = Some(self.book.picks_on_the_way.send(&session_id, sent)).filter(|_| !own);
        fx.push(Effect::SetModel {
            agent_id,
            session_id,
            model_id,
            pick,
            model_option,
            run,
            retried: false,
        });
    }

    pub(crate) fn set_config_option(
        &mut self,
        session_id: String,
        config_id: String,
        value: Value,
        options: Option<PickOptions>,
        run: Option<RunId>,
        fx: &mut Vec<Effect>,
    ) {
        if let Some(mode) = value.as_str().filter(|_| run.is_none() && self.opencode_mode_set(&session_id, &config_id)) {
            return self.set_mode(session_id, mode.to_owned(), None, fx);
        }
        let Some(session) = self.sessions.get(&session_id) else {
            fx.push(unknown_session(&session_id));
            return;
        };
        let is_model = config_options(session).iter().any(|option| {
            option.get("id").and_then(Value::as_str) == Some(config_id.as_str())
                && category(option) == Some(MODEL_CATEGORY)
        });
        let agent_id = session.agent_id.clone();
        let models_at_request = self.models_to_be(&session_id);
        let own = !PickOptions::saves(options.as_ref());
        let model = value.as_str().filter(|_| is_model).map(str::to_owned);
        let pick = (!own || model.is_some()).then(|| {
            let sent = Sent { model, option: Some(config_id.clone()), own };
            self.book.picks_on_the_way.send(&session_id, sent)
        });
        let pick = pick.filter(|_| !own);
        if pick.is_some() {
            // Before the agent answers: a restore's next value may go out meanwhile.
            self.book.reopened.picked(&session_id, &config_id);
            self.kept_mode_picked(&session_id, Some(&config_id));
            self.keep_from_model_pick(&session_id, &config_id);
        }
        fx.push(Effect::SetConfigOption {
            agent_id,
            models_at_request,
            session_id,
            config_id,
            value,
            pick,
            is_model,
            run,
            retried: false,
        });
    }

    /// The agent acknowledged a set command; `reply` is its option snapshot
    /// for `SetConfigOption` (`None` when it sent none).
    pub(crate) fn on_control_set(
        &mut self,
        command: Effect,
        reply: Option<Vec<Value>>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        match command {
            Effect::SetMode {
                agent_id,
                session_id,
                mode_id,
                pick,
                ..
            } => {
                if let Some(modes) = self
                    .sessions
                    .get_mut(&session_id)
                    .and_then(|session| session.rest.get_mut("modes"))
                    .filter(|modes| modes.is_object())
                {
                    modes["currentModeId"] = json!(mode_id);
                }
                self.opencode_mode_taken(&session_id, &mode_id);
                let patch = json!({ "modeId": mode_id });
                if pick.is_some() {
                    self.book.own_options.picked(&session_id, &patch);
                }
                self.cache_options_from_session(&session_id, env, fx);
                if let Some(config_id) = self.config_id_for_agent(&agent_id)
                    && pick.is_some()
                {
                    fx.push(Effect::PersistComposerOptions { config_id, patch });
                }
            }
            Effect::SetModel {
                agent_id,
                session_id,
                model_id,
                pick,
                model_option,
                ..
            } => {
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    if let Some(models) = session.rest.get_mut("models").filter(|m| m.is_object()) {
                        models["currentModelId"] = json!(model_id);
                    }
                    if let Some(Value::Array(options)) = session.rest.get_mut("configOptions") {
                        for option in options
                            .iter_mut()
                            .filter(|option| category(option) == Some(MODEL_CATEGORY))
                        {
                            option["currentValue"] = json!(model_id);
                        }
                    }
                    align_model_projection(session);
                    self.set_index_model(&session_id);
                }
                let patch = model_patch(model_option.as_ref(), &json!(model_id));
                if pick.is_some() {
                    self.book.own_options.picked(&session_id, &patch);
                }
                if let Some(config_id) = self.config_id_for_agent(&agent_id)
                    && pick.is_some()
                {
                    fx.push(Effect::PersistComposerOptions { config_id, patch });
                }
                self.cache_options_from_session(&session_id, env, fx);
            }
            Effect::SetConfigOption {
                agent_id,
                session_id,
                config_id,
                value,
                pick,
                models_at_request,
                is_model,
                ..
            } => {
                self.on_config_option_set(
                ConfigOptionSet {
                    agent_id,
                    session_id,
                    config_id,
                    value,
                    persist: pick.is_some(),
                    models_at_request,
                    is_model,
                },
                reply,
                env,
                fx,
            )
            }
            _ => {}
        }
    }

    fn on_config_option_set(
        &mut self,
        set: ConfigOptionSet,
        reply: Option<Vec<Value>>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let prior = self.sessions.get(&set.session_id);
        let previous = prior.map(config_options).unwrap_or_default();
        let next = reply.unwrap_or_else(|| {
            previous
                .iter()
                .map(|option| {
                    let mut option = option.clone();
                    if option.get("id").and_then(Value::as_str) == Some(set.config_id.as_str()) {
                        option["currentValue"] = set.value.clone();
                    }
                    option
                })
                .collect()
        });
        let creation = prior.and_then(|session| creation_values_for(session, &set.agent_id));
        let mut echoed = Vec::new();
        let updated = if self.opencode_agent(&set.agent_id).is_some() {
            next
        } else {
            merge_config_options(previous, next, creation, Some(&set.config_id), &mut echoed)
        };
        let logged = prior.and_then(|session| session.rest.get("creationEchoLogged"));
        echoed.retain(|id| {
            !logged
                .and_then(|logged| logged.get(id))
                .is_some_and(super::js::truthy)
        });
        if let Some(session) = self.sessions.get_mut(&set.session_id) {
            session
                .rest
                .insert("configOptions".into(), Value::Array(updated.clone()));
            for id in &echoed {
                mark_echo_logged(session, id);
            }
            align_model_projection(session);
            self.set_index_model(&set.session_id);
        }
        for id in echoed {
            fx.push(Effect::warn(
                "acp.configOptionEchoPreserved",
                format!(
                    "set_config_option response for session {} re-asserted the creation default on '{id}'; kept the session's current value",
                    set.session_id
                ),
            ));
        }
        self.opencode_options_taken(&set.session_id);
        let value = stored(&set.value);
        let Some(config_id) = self.config_id_for_agent(&set.agent_id) else {
            return;
        };
        self.write_options_cache(&config_id, &updated, env, fx);
        let patch = if set.is_model {
            model_patch(Some(&json!(set.config_id)), &value)
        } else {
            // The picks before this one are answered, so the agent set it on the chat's model of
            // now. Another one than was picked or shown then came from the agent itself.
            let model = self.current_model(&set.session_id).filter(|model| set.models_at_request.contains(model));
            value_patch(&set.config_id, value, model.as_deref(), &updated)
        };
        if set.persist {
            self.note_newer_values(&set.session_id, &patch["modelValues"]);
            self.book.own_options.picked(&set.session_id, &patch);
            fx.push(Effect::PersistComposerOptions { config_id, patch });
        }
    }

    /// `writeAgentOptionsCache` with only the options patched: the cached
    /// models and modes stay.
    fn write_options_cache(
        &mut self,
        config_id: &str,
        options: &[Value],
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let prev = self.agent_options_cache.get(config_id);
        let kept = |key: &str| {
            prev.and_then(|prev| prev.get(key))
                .filter(|value| !value.is_null())
                .cloned()
                .unwrap_or(Value::Null)
        };
        let entry = json!({
            "models": kept("models"),
            "modes": kept("modes"),
            "configOptions": options,
            "updatedAt": env.now,
        });
        if entry["models"].is_null() && entry["modes"].is_null() && options.is_empty() {
            self.agent_options_cache.remove(config_id);
            return;
        }
        if let Some(catalog) = model_catalog(&entry, env.now) {
            fx.push(Effect::PersistModelCatalog {
                config_id: config_id.to_owned(),
                catalog,
            });
        }
        self.agent_options_cache.insert(config_id.to_owned(), entry);
    }
}

/// What a `SetConfigOption` command carried, back with its acknowledgement.
struct ConfigOptionSet {
    agent_id: String,
    session_id: String,
    config_id: String,
    value: Value,
    persist: bool,
    models_at_request: Vec<String>,
    is_model: bool,
}
