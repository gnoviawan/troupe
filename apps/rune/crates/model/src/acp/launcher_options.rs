//! `applyPendingLauncherOptions` (`slices/launch.ts`): the mode, model and
//! option values a launcher or an armed agent switch picked, set on the
//! session that now exists. One set command at a time, each failure logged
//! and skipped, so one bad pick never fails the launch or the switch.
//!
//! The run shares `Book::runs`' ids, so the set commands' outcomes come back
//! through [`State::on_run_command`]. Not here: the `restore` form, which the
//! reopened chat's own model restore uses.

use std::collections::VecDeque;

use serde_json::{Map, Value, json};

use super::controls::{MODEL_CATEGORY, category, config_options, flatten};
use super::import::RequestId;
use super::picks::MODE_CATEGORY;
use super::restore::{READVERTISE_WAIT_MS, RunId, options_key, wire_value};
use super::picks::PickOptions;
use super::switch::LauncherPicks;
use super::types::{Session, SessionStatus};
use super::{Effect, State};

const SOURCE: &str = "acp.applyPendingLauncherOptions";

/// The launcher saved its picks as the agent's when they were made. Saved again once the agent
/// took them, they would undo a pick made meanwhile.
const UNSAVED: Option<PickOptions> = Some(PickOptions { persist: Some(false) });

impl LauncherRun {
    pub(super) fn session_id(&self) -> &str {
        &self.session_id
    }

    /// It puts a reopened chat back on its own values, and is nobody's pick.
    pub(super) fn restores(&self) -> bool {
        matches!(self.by, LauncherCaller::Reopen(_))
    }
}

/// Who waits for the options to be applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LauncherCaller {
    /// The app's `applyPendingLauncherOptions`, answered `actionResolved`.
    Action(RequestId),
    /// The switch whose new session takes the armed picks.
    Switch(super::switch_run::SwitchId),
    /// The open whose chat goes back to its own model and values.
    Reopen(super::history::OpenId),
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Mode,
    /// `setModel` is out; `before` is what a re-advertise compares to.
    NativeModel {
        before: Option<String>,
    },
    Readvertising {
        before: String,
    },
    /// The model went out through the model config option.
    ConfigModel {
        option: String,
    },
    /// The option value `sent` is out; `rest` waits.
    Values {
        sent: Option<String>,
        rest: VecDeque<(String, Value)>,
    },
    /// A reopened chat's stricter saved mode is out, after all else.
    KeptMode,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LauncherRun {
    session_id: String,
    picks: LauncherPicks,
    by: LauncherCaller,
    step: Step,
    /// The model config option once the mode was set.
    model_option: Option<Value>,
    /// The option the model pick already set.
    handled: Option<String>,
    /// The picked model was not applied: its scoped values are skipped.
    missed: bool,
}

fn open(session: Option<&Session>) -> bool {
    session.is_some_and(|session| session.status != SessionStatus::Closed)
}

fn option_id(option: &Value) -> String {
    super::js::string_of(option.get("id"))
}

/// The picks a launched chat starts with (`restoredLauncherOptions`, then
/// `mergeRestoredPending`): the launcher's own picks over the agent's saved
/// record. The saved model and mode go only where the new session lists
/// them; the apply skips values it does not list.
#[must_use]
pub fn launch_picks(
    pending: Option<LauncherPicks>,
    saved: Option<&Value>,
    models: Option<&Value>,
    modes: Option<&Value>,
    options: &[Value],
) -> Option<LauncherPicks> {
    let Some(saved) = saved.filter(|saved| super::js::truthy(saved)) else {
        return pending;
    };
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let model_id =
        text(saved, "modelId").filter(|id| super::restore::lists_model(options, models, id));
    let shown = options
        .iter()
        .find(|option| category(option) == Some(MODEL_CATEGORY))
        .and_then(|option| text(option, "currentValue"))
        .or_else(|| models.and_then(|models| text(models, "currentModelId")));
    let mode_id = text(saved, "modeId").filter(|id| {
        modes
            .and_then(|modes| modes.get("availableModes"))
            .and_then(Value::as_array)
            .is_some_and(|listed| {
                listed
                    .iter()
                    .any(|mode| text(mode, "id").as_ref() == Some(id))
            })
    });
    let agent_wide = super::restore::saved_agent_wide_values(saved, options);
    let prev = pending.unwrap_or_default();
    // A model picked in the launcher keeps its own values: only the agent-wide ones join it.
    let mut config_values = if prev.model_id.is_some() && prev.model_id != model_id {
        agent_wide
    } else {
        let scoped = super::restore::saved_model_values(
            saved,
            model_id.as_deref().or(shown.as_deref()),
            options,
        );
        agent_wide.into_iter().chain(scoped).collect()
    };
    config_values.extend(prev.config_values.unwrap_or_default());
    let picks = LauncherPicks {
        model_id: prev.model_id.or(model_id),
        mode_id: prev.mode_id.or(mode_id),
        config_values: (!config_values.is_empty()).then_some(config_values),
    };
    (picks != LauncherPicks::default()).then_some(picks)
}

impl State {
    /// `applyPendingLauncherOptions`.
    pub(crate) fn apply_pending_launcher_options(
        &mut self,
        session_id: String,
        picks: Option<LauncherPicks>,
        by: LauncherCaller,
        fx: &mut Vec<Effect>,
    ) {
        let picks = picks.map(|picks| self.opencode_picks(&session_id, picks));
        if let Some(picks) = &picks {
            let mut patch = json!({ "modelId": picks.model_id, "modeId": picks.mode_id, "configValues": picks.config_values });
            // Effort and the like also belong to the model, whose own saved values would win.
            let model = picks.model_id.clone().filter(|id| !id.is_empty()).or_else(|| self.current_model(&session_id));
            let options = self.sessions.get(&session_id).map(config_options).unwrap_or_default();
            let scoped = super::switch::scoped_values(&picks.config_values.clone().unwrap_or_default(), options);
            if let Some(model) = model
                && !scoped.is_empty()
            {
                patch["modelValues"] = json!({ model: scoped });
            }
            self.book.own_options.picked(&session_id, &patch);
        }
        if self.healing(&session_id) {
            self.heal_again(&session_id);
            // Its command is on the way: the chat's model isn't the one shown until it settles.
            self.book.launcher_waiting.push((session_id, picks, by));
            return;
        }
        let Some(picks) = picks.filter(|_| open(self.sessions.get(&session_id))) else {
            return self.launcher_done(by, fx);
        };
        self.start_launcher(session_id, picks, by, fx);
    }

    /// Sets `picks` on an open chat, one command at a time.
    pub(super) fn start_launcher(&mut self, session_id: String, picks: LauncherPicks, by: LauncherCaller, fx: &mut Vec<Effect>) {
        let run = self.book.next_run();
        let mode = picks.mode_id.clone().filter(|mode| !mode.is_empty());
        self.book.launchers.insert(
            run,
            LauncherRun {
                session_id: session_id.clone(),
                picks,
                by,
                step: Step::Mode,
                model_option: None,
                handled: None,
                missed: false,
            },
        );
        let current = self.sessions[&session_id]
            .rest
            .get("modes")
            .and_then(|modes| modes.get("currentModeId"))
            .and_then(Value::as_str);
        match mode {
            Some(mode) if current != Some(mode.as_str()) => {
                self.set_mode(session_id, mode, Some(run), fx);
            }
            _ => self.launcher_model(run, fx),
        }
    }

    pub(crate) fn abandon_launcher_picks(&mut self, request: RequestId, fx: &mut Vec<Effect>) {
        let by = LauncherCaller::Action(request);
        let waiting = self.book.launcher_waiting.iter().find(|(.., caller)| *caller == by).map(|(session, ..)| session);
        let running = self.book.launchers.values().find(|run| run.by == by).map(|run| &run.session_id);
        let Some(session_id) = waiting.or(running).cloned() else { return };
        self.book.launcher_waiting.retain(|(.., caller)| *caller != by);
        self.book.launchers.retain(|_, run| run.by != by);
        // The message went to the chat as it is. No heal may change it now, so the chat has
        // nothing to be put back to until the user picks something in it.
        self.book.own_options.starts_with(&session_id, &Value::Null);
        self.stop_heal(&session_id, fx);
    }

    /// A set command the run sent settled; `failure` is its error message.
    pub(crate) fn on_launcher_command(
        &mut self,
        run: RunId,
        failure: Option<String>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(entry) = self.book.launchers.get(&run).cloned() else {
            return;
        };
        let warn = |label: &str, message: &str, fx: &mut Vec<Effect>| {
            fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Skipping option '{label}' on session {} after apply failure: {message}",
                    entry.session_id
                ),
            ));
        };
        match entry.step {
            Step::Mode => {
                if let Some(message) = &failure {
                    warn("mode", message, fx);
                }
                self.launcher_model(run, fx);
            }
            Step::NativeModel { before } => {
                if failure.is_some() {
                    return self.launcher_model_by_option(run, fx);
                }
                let handled = entry.model_option.as_ref().map(option_id);
                let follow = entry
                    .picks
                    .config_values
                    .iter()
                    .flatten()
                    .any(|(id, _)| Some(id) != handled.as_ref());
                let waits = before.filter(|_| follow).filter(|before| {
                    let session = self.sessions.get(&entry.session_id);
                    session.is_some_and(|s| s.status == SessionStatus::Active)
                        && options_key(session) == *before
                });
                let launcher = self.book.launchers.get_mut(&run).expect("read above");
                launcher.handled = handled;
                match waits {
                    Some(before) => {
                        launcher.step = Step::Readvertising { before };
                        fx.push(Effect::WaitForReadvertisedOptions {
                            session_id: entry.session_id,
                            delay_ms: READVERTISE_WAIT_MS,
                            run,
                        });
                    }
                    None => self.launcher_values(run, fx),
                }
            }
            Step::ConfigModel { option } => {
                match &failure {
                    Some(message) => {
                        warn(&option, message, fx);
                        self.launcher_missed(run, fx);
                    }
                    None => {
                        let launcher = self.book.launchers.get_mut(&run).expect("read above");
                        launcher.handled = Some(option);
                    }
                }
                self.launcher_values(run, fx);
            }
            Step::Values { sent: Some(id), .. } => {
                if let Some(message) = &failure {
                    warn(&id, message, fx);
                }
                self.launcher_next_value(run, fx);
            }
            Step::KeptMode => {
                if let Some(message) = &failure {
                    warn("mode", message, fx);
                }
                self.finish_launcher(run, fx);
            }
            Step::Values { sent: None, .. } | Step::Readvertising { .. } => {}
        }
    }

    /// The re-advertise wait of `run` is over.
    pub(crate) fn poll_launcher_readvertise(
        &mut self,
        expired: Option<RunId>,
        fx: &mut Vec<Effect>,
    ) {
        let ready: Vec<RunId> = self
            .book
            .launchers
            .iter()
            .filter(|(id, launcher)| match &launcher.step {
                Step::Readvertising { before } => {
                    let session = self.sessions.get(&launcher.session_id);
                    expired == Some(**id)
                        || !session.is_some_and(|s| s.status == SessionStatus::Active)
                        || options_key(session) != *before
                }
                _ => false,
            })
            .map(|(id, _)| *id)
            .collect();
        for run in ready {
            self.launcher_values(run, fx);
        }
    }

    /// After the mode: the model, unless the session already shows it.
    fn launcher_model(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        let Some(entry) = self.book.launchers.get(&run).cloned() else {
            return;
        };
        let session = self.sessions.get(&entry.session_id);
        let model_option = session
            .map(config_options)
            .unwrap_or_default()
            .iter()
            .find(|option| category(option) == Some(MODEL_CATEGORY))
            .cloned();
        let launcher = self.book.launchers.get_mut(&run).expect("read above");
        launcher.model_option.clone_from(&model_option);
        let Some(model_id) = entry.picks.model_id.clone().filter(|m| !m.is_empty()) else {
            return self.launcher_values(run, fx);
        };
        let shown = match &model_option {
            Some(option) => option.get("currentValue").cloned(),
            None => session
                .and_then(|s| s.rest.get("models"))
                .and_then(|models| models.get("currentModelId"))
                .cloned(),
        };
        if shown.as_ref().and_then(Value::as_str) == Some(model_id.as_str()) {
            launcher.handled = model_option.as_ref().map(option_id);
            return self.launcher_values(run, fx);
        }
        if !open(session) {
            self.launcher_missed(run, fx);
            return self.launcher_values(run, fx);
        }
        let native = session
            .and_then(|s| s.rest.get("models"))
            .is_some_and(super::js::truthy);
        if native {
            let before = Some(options_key(session));
            launcher.step = Step::NativeModel { before };
            let session_id = entry.session_id.clone();
            return self.set_model(session_id, model_id, UNSAVED, Some(run), fx);
        }
        self.launcher_model_by_option(run, fx);
    }

    /// The model through the model config option, when there is one.
    fn launcher_model_by_option(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        let Some(entry) = self.book.launchers.get_mut(&run) else {
            return;
        };
        let (Some(option), Some(model_id)) =
            (entry.model_option.clone(), entry.picks.model_id.clone())
        else {
            self.launcher_missed(run, fx);
            return self.launcher_values(run, fx);
        };
        let id = option_id(&option);
        entry.step = Step::ConfigModel { option: id.clone() };
        let session_id = entry.session_id.clone();
        self.set_config_option(session_id, id, json!(model_id), UNSAVED, Some(run), fx);
    }

    /// The picked model is not there: the agent's default stays.
    fn launcher_missed(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        if let Some(entry) = self.book.launchers.get_mut(&run) {
            entry.missed = true;
            if entry.restores() {
                return;
            }
            fx.push(Effect::Toast {
                level: "error".into(),
                message: "Selected model is not available in this session".into(),
                detail: None,
            });
        }
    }

    fn launcher_values(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        let Some(entry) = self.book.launchers.get_mut(&run) else {
            return;
        };
        // A restored chat's values belong to its model.
        let none = entry.restores() && entry.missed;
        let rest = entry
            .picks
            .config_values
            .clone()
            .filter(|_| !none)
            .unwrap_or_else(Map::new)
            .into_iter()
            .collect();
        entry.step = Step::Values { sent: None, rest };
        self.launcher_next_value(run, fx);
    }

    /// Up to the next set command. Skips the option the model set and a value
    /// already current; logs and skips an option or value the session does
    /// not advertise, and a scoped option after a missed model.
    fn launcher_next_value(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        loop {
            let Some(entry) = self.book.launchers.get_mut(&run) else {
                return;
            };
            let Step::Values { sent, rest } = &mut entry.step else {
                return;
            };
            *sent = None;
            let Some((id, value)) = rest.pop_front() else {
                return self.launcher_kept_mode(run, fx);
            };
            if entry.handled.as_deref() == Some(id.as_str()) {
                continue;
            }
            let session_id = entry.session_id.clone();
            let missed = entry.missed;
            let restores = entry.restores();
            let model = entry.picks.model_id.clone().filter(|_| restores);
            let session = self.sessions.get(&session_id);
            if !open(session) {
                return self.finish_launcher(run, fx);
            }
            if model.is_some() && self.current_model(&session_id) != model {
                return self.launcher_kept_mode(run, fx);
            }
            let skip = |what: &str, fx: &mut Vec<Effect>| {
                fx.push(Effect::warn(
                    SOURCE,
                    format!(
                        "Skipped option '{id}' on session {session_id}: the {what} is not advertised by this session"
                    ),
                ));
            };
            let Some(option) = session
                .map(config_options)
                .unwrap_or_default()
                .iter()
                .find(|option| option.get("id").and_then(Value::as_str) == Some(id.as_str()))
                .cloned()
            else {
                skip("option", fx);
                continue;
            };
            if restores && self.book.reopened.user_picked(&session_id, &id) {
                continue;
            }
            if missed && !matches!(category(&option), Some(MODEL_CATEGORY | MODE_CATEGORY)) {
                skip("model", fx);
                continue;
            }
            let wire = wire_value(&option, &value);
            let boolean = option.get("type").and_then(Value::as_str) == Some("boolean");
            if !boolean
                && !flatten(&option)
                    .iter()
                    .any(|entry| value.as_str() == Some(entry.value))
            {
                skip("value", fx);
                continue;
            }
            let Some(wire) = wire.filter(|wire| option.get("currentValue") != Some(wire)) else {
                continue;
            };
            if let Some(Step::Values { sent, .. }) = self
                .book
                .launchers
                .get_mut(&run)
                .map(|entry| &mut entry.step)
            {
                *sent = Some(id.clone());
            }
            return self.set_config_option(session_id, id, wire, UNSAVED, Some(run), fx);
        }
    }

    /// The last step of a reopened chat's restore: its saved mode, where that is stricter.
    fn launcher_kept_mode(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        let kept = self.book.launchers.get(&run).filter(|entry| entry.restores()).and_then(|entry| {
            let (mode, option) = self.stricter_kept_mode(&entry.session_id)?;
            Some((entry.session_id.clone(), mode, option))
        });
        let Some((session_id, mode, option)) = kept else {
            return self.finish_launcher(run, fx);
        };
        if let Some(entry) = self.book.launchers.get_mut(&run) {
            entry.step = Step::KeptMode;
        }
        self.keeping_mode(&session_id, fx);
        match option {
            Some(option) => self.set_config_option(session_id, option, json!(mode), UNSAVED, Some(run), fx),
            None => self.set_mode(session_id, mode, Some(run), fx),
        }
    }

    fn finish_launcher(&mut self, run: RunId, fx: &mut Vec<Effect>) {
        if let Some(entry) = self.book.launchers.remove(&run) {
            if entry.restores() {
                self.reopened_restored(&entry.session_id, &entry.picks, fx);
                return self.launcher_done(entry.by, fx);
            }
            let agent = self.sessions.get(&entry.session_id).map(|session| session.agent_id.clone());
            let config = agent.and_then(|agent| self.config_id_for_agent(&agent));
            if self.book.heal_rerun.remove(&entry.session_id)
                && let Some(config_id) = config
            {
                self.heal_composer_options(&entry.session_id, config_id, fx);
            }
            self.launcher_done(entry.by, fx);
        }
    }

    fn launcher_done(&mut self, by: LauncherCaller, fx: &mut Vec<Effect>) {
        match by {
            LauncherCaller::Action(request) => fx.push(Effect::ActionResolved {
                request,
                value: Value::Null,
            }),
            LauncherCaller::Switch(id) => self.record_switch_marker(id, fx),
            LauncherCaller::Reopen(id) => self.finish_open(id, None, fx),
        }
    }
}

#[cfg(test)]
#[path = "launcher_options_props_tests.rs"]
mod props_tests;
