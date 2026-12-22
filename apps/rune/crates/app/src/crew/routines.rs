//! Routines in the app: the lazy `routines` watch, the run lists, and every host command the
//! tab, the dialog, the panel and Today send. The host owns the routines; a command's reply or
//! the next watch frame is what changes the list.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

use model::crew::CrewPage;
use model::crew_routines::{self as routines, CrewRoutine, Missed, RoutineRun, Routines, Status};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};

use super::about_state::{AboutTab, MemoryStatus, memory_failure};
use super::members::Call;
use super::routine_draft::{Draft, Field};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How long a retry of an unanswered command counts as the same action.
const RETRY_MS: f64 = 10.0 * 60_000.0;
const CANNOT_CHANGE: &str = "This device can't change routines";
const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
const CONFLICT: &str = "This routine changed while you were editing. Your edit is still here. Check it, then try again.";
const CHANGED: &str = "This routine just changed. This is the newest version. Check it, then try again.";
const TIME_PASSED: &str = "The time for this routine has passed. Pick a new time.";

/// Which list of runs a read fills.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RunsOf {
    Member(String),
    Routine(String),
    Today,
}

impl RunsOf {
    fn payload(&self) -> Value {
        match self {
            RunsOf::Member(id) => json!({"memberId": id, "limit": 10}),
            RunsOf::Routine(id) => json!({"routineId": id, "limit": 10}),
            RunsOf::Today => json!({"limit": 50}),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Runs {
    pub rows: Vec<RoutineRun>,
    pub loaded: bool,
    pub failed: bool,
    /// The read on the wire.
    call: Option<u64>,
    /// Something changed since the last read began.
    stale: bool,
}

/// What follows a save or an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    /// Turn it on, or save the edit: the dialog closes.
    Close,
    /// Try it now: the routine runs once and the dialog stays.
    Try,
    /// A setting saved from the panel.
    Stay,
}

/// A routine request on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    List,
    Runs(RunsOf),
    Save(Then),
    Approve(Then),
    Enable(String),
    Seen(String),
    RunNow,
    Stop,
    Delete(String),
    Ask(String),
}

/// What the sentence box says under itself after a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AskNote {
    Sending,
    Sent,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct RoutinesUi {
    pub list: Routines,
    /// The watch was asked for on this link.
    watched: bool,
    runs: BTreeMap<RunsOf, Runs>,
    /// The sentence box's text, and the member it belongs to.
    pub ask: TextEdit,
    ask_member: Option<String>,
    pub ask_note: Option<AskNote>,
    /// The sentence each member was last sent, to quote over the routine they make of it.
    asked: BTreeMap<String, String>,
    pub dialog: Option<Draft>,
    /// The routine whose panel is open.
    pub panel: Option<String>,
    /// The routine row whose menu is open.
    pub menu: Option<String>,
    pub delete: Option<String>,
    /// Takes a key press that lands after its dialog closed.
    pub scratch: TextEdit,
    /// Today's "Show N more" was pressed.
    pub done_all: bool,
    /// Switches on their way to the host.
    switching: BTreeMap<String, bool>,
    /// The last run each routine's failures were marked seen at, so one look sends one request.
    seen: BTreeMap<String, String>,
    /// Commands on the wire, by fingerprint.
    busy: BTreeSet<u64>,
    /// The id each unanswered command was sent under, and when.
    commands: BTreeMap<u64, (String, f64)>,
    /// The host refused a change from this device.
    view_only: bool,
}

impl RoutinesUi {
    /// The link was replaced: watch and read again. Commands in flight settle as `closed`.
    pub fn relink(&mut self) {
        self.watched = false;
        self.view_only = false;
        for runs in self.runs.values_mut() {
            runs.call = None;
            runs.stale = true;
        }
        if self.list.status != Status::Ready {
            self.list.status = Status::Loading;
        }
    }

    pub fn runs(&self, of: &RunsOf) -> Option<&Runs> {
        self.runs.get(of)
    }

    /// The switch as the user left it, before the host has answered. A one-time routine whose
    /// moment is gone reads as off: nothing will start it.
    pub fn switch_on(&self, routine: &CrewRoutine) -> bool {
        self.switching.get(&routine.id).copied().unwrap_or(routine.enabled && !routine.spent())
    }

    pub fn switching(&self, id: &str) -> bool {
        self.switching.contains_key(id)
    }

    /// Runs as the host lists them, for a scene.
    pub fn fill(&mut self, of: RunsOf, value: &Value) {
        let runs = Runs { rows: routines::parse_runs(value), loaded: true, ..Runs::default() };
        self.runs.insert(of, runs);
    }

    /// A run started, reached its chat or ended. A list that is on screen is read again; the
    /// others wait until they are.
    fn runs_changed(&mut self) {
        for runs in self.runs.values_mut() {
            runs.stale = true;
            runs.failed = false;
        }
    }
}

/// The host does not know this request type. An older host also takes an unknown type for a
/// write, so a view-only connection hears `forbidden` for a read.
fn unknown_read(error: &WsError) -> bool {
    error.code == "unsupported"
        || error.code == "forbidden"
        || matches!(memory_failure(error), MemoryStatus::Unsupported)
}

fn words(error: &WsError) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "forbidden" => CANNOT_CHANGE.to_owned(),
        "not_found" => "It isn't there any more. Someone may have removed it.".to_owned(),
        "CREW_ROUTINE_NOT_APPROVED" => "Check this routine and turn it on first.".to_owned(),
        "CREW_CHAT_FAILED" => "The chat didn't open. Try again in a minute.".to_owned(),
        _ if past(error) => TIME_PASSED.to_owned(),
        "CREW_ROUTINES_UNAVAILABLE" => "Routines aren't running on this computer right now.".to_owned(),
        code if error.message.is_empty() => code.to_owned(),
        _ => error.message.clone(),
    }
}

/// The host will not turn on a one-time routine whose moment is gone.
fn past(error: &WsError) -> bool {
    error.code == "VALIDATION_ERROR" && routines::time_has_passed(&error.message)
}

fn fingerprint(kind: &str, payload: &Value) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    kind.hash(&mut hasher);
    payload.to_string().hash(&mut hasher);
    hasher.finish()
}

fn reply_routine(value: Option<Value>) -> Option<CrewRoutine> {
    serde_json::from_value(value?.get("routine")?.clone()).ok()
}

impl State {
    /// Whether this device may only look at routines.
    pub(crate) fn routines_locked(&self) -> bool {
        self.crew.read_only
            || self.crew_ui.routines.view_only
            || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }

    /// Today, About and the panel read routines while they are on screen. Never at boot.
    pub(crate) fn crew_routines_tick(&mut self) -> bool {
        if self.session.status != client::link::Status::Live || !self.in_crew() || !self.crew.loaded {
            return false;
        }
        let about = self.about_member_id();
        let today = self.crew.crew_page == CrewPage::Today;
        let panel = self.crew_ui.routines.panel.clone();
        if about.is_none() && !today && panel.is_none() {
            return false;
        }
        let mut changed = self.watch_routines();
        if self.crew_ui.routines.list.status != Status::Ready {
            return changed;
        }
        if today {
            changed |= self.read_runs(RunsOf::Today);
        }
        if let Some(id) = about.filter(|_| self.crew_ui.about_tab == AboutTab::Routines) {
            changed |= self.read_runs(RunsOf::Member(id));
        }
        if let Some(id) = panel {
            changed |= self.read_runs(RunsOf::Routine(id.clone()));
            changed |= self.see_failures(&id);
        }
        changed
    }

    /// The open panel lists how the last runs went, so the failures in it are seen.
    fn see_failures(&mut self, id: &str) -> bool {
        let ui = &self.crew_ui.routines;
        let listed = ui
            .runs(&RunsOf::Routine(id.to_owned()))
            .is_some_and(|runs| runs.loaded && runs.call.is_none() && !runs.stale);
        let last = ui.list.get(id).filter(|r| listed && r.unseen_failures > 0).and_then(|r| r.last_run.as_ref());
        let Some(last) = last.map(|run| run.run_id.clone()) else { return false };
        if ui.seen.get(id) == Some(&last) || self.routines_locked() {
            return false;
        }
        self.crew_ui.routines.seen.insert(id.to_owned(), last);
        self.mark_failures_seen(id);
        true
    }

    /// Clear a routine's failure mark, from its menu or by looking at its panel.
    pub(crate) fn mark_failures_seen(&mut self, id: &str) {
        self.crew_ui.routines.menu = None;
        if !self.routines_locked() {
            self.routine_command("crew_routine_seen", json!({"routineId": id}), Act::Seen(id.to_owned()));
        }
    }

    /// Subscribe once per link.
    fn watch_routines(&mut self) -> bool {
        if self.crew_ui.routines.watched {
            return false;
        }
        self.crew_ui.routines.watched = true;
        log::info!("[crew.routines] watching routines");
        self.send(client::ws::Command::Watch {
            watch: WsWatchName::Crew,
            scope: routines::SCOPE.to_owned(),
        });
        true
    }

    fn read_runs(&mut self, of: RunsOf) -> bool {
        let runs = self.crew_ui.routines.runs.entry(of.clone()).or_default();
        if runs.call.is_some() || runs.failed || (runs.loaded && !runs.stale) {
            return false;
        }
        runs.stale = false;
        let payload = of.payload();
        let call = self.raw_call_with("crew_routine_runs", payload, |call| {
            Pending::Crew(Call::Routine(Act::Runs(of.clone()), call))
        });
        if let Some(runs) = self.crew_ui.routines.runs.get_mut(&of) {
            runs.call = Some(call);
        }
        true
    }

    fn read_routines(&mut self) {
        self.raw_call_with("crew_routines", json!({}), |call| Pending::Crew(Call::Routine(Act::List, call)));
    }

    /// Try again after an error, from the tab's button.
    pub(crate) fn retry_routines(&mut self) {
        let ui = &mut self.crew_ui.routines;
        ui.list.status = Status::Loading;
        ui.watched = false;
        ui.runs.clear();
        self.crew_routines_tick();
    }

    pub(crate) fn crew_routines_watched(&mut self, value: &Value) {
        match self.crew_ui.routines.list.replace(value) {
            Ok(proposals) => self.routines_changed(proposals),
            Err(e) => {
                log::warn!("[crew.routines] unreadable routines: {e}");
                self.crew_ui.routines.list.status =
                    Status::Error("The host sent routines this app cannot read.".to_owned());
            }
        }
    }

    /// The host refused the watch. The plain read says why: an older host does not know it.
    pub(crate) fn crew_routines_refused(&mut self, error: &WsError) {
        log::warn!("[crew.routines] watch refused: {}", error.code);
        // The link asks a refused watch again a few times; one answer is enough.
        if error.code != "rate_limited" && self.crew_ui.routines.list.status != Status::Unsupported {
            self.read_routines();
        }
    }

    fn routines_changed(&mut self, proposals: Vec<(String, String)>) {
        let ui = &mut self.crew_ui.routines;
        ui.runs_changed();
        if ui.panel.as_ref().is_some_and(|id| ui.list.get(id).is_none()) {
            ui.panel = None;
            ui.delete = None;
        }
        if let Some(draft) = &mut ui.dialog
            && let Some(routine) = draft.routine.as_ref().and_then(|id| ui.list.get(id))
        {
            draft.follow(routine);
        }
        let Some(open) = self.about_member_id() else { return };
        if self.crew_ui.about_tab != AboutTab::Routines || self.crew_ui.routines.dialog.is_some() {
            return;
        }
        if let Some((_, id)) = proposals.into_iter().find(|(member, _)| *member == open) {
            log::info!("[crew.routines] a proposal arrived; opening it");
            self.crew_ui.routines.ask_note = None;
            self.edit_routine(&id);
        }
    }

    /// Open the dialog for a routine that exists: a proposal to check, or an edit.
    pub(crate) fn edit_routine(&mut self, id: &str) {
        let ui = &mut self.crew_ui.routines;
        ui.menu = None;
        let Some(routine) = ui.list.get(id) else { return };
        let sentence = ui.asked.get(&routine.member_id).filter(|_| routine.proposed).cloned();
        ui.dialog = Some(Draft::of(routine, sentence, now_ms() as i64));
    }

    /// "Set it up yourself": the dialog with nothing in it.
    pub(crate) fn new_routine(&mut self, member: &str) {
        self.crew_ui.routines.dialog = Some(Draft::new(member, now_ms() as i64));
    }

    /// A one-time routine whose moment is gone starts again only at a new time: open it there.
    pub(crate) fn pick_new_time(&mut self, id: &str) -> bool {
        if self.crew_ui.routines.dialog.is_some() {
            return false;
        }
        self.edit_routine(id);
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return false };
        draft.turns_on = true;
        draft.when_open = true;
        draft.error = Some((Field::When, TIME_PASSED.to_owned()));
        true
    }

    pub(crate) fn open_routine(&mut self, id: &str) {
        let ui = &mut self.crew_ui.routines;
        match ui.list.get(id) {
            Some(routine) if routine.proposed => self.edit_routine(id),
            Some(_) => {
                ui.panel = Some(id.to_owned());
                self.crew_routines_tick();
            }
            None => {}
        }
    }

    /// The sentence box belongs to one member: another member starts with an empty one.
    pub(crate) fn hold_ask_for(&mut self, member: &str) {
        let ui = &mut self.crew_ui.routines;
        if ui.ask_member.as_deref() != Some(member) {
            ui.ask_member = Some(member.to_owned());
            ui.ask = TextEdit::default();
            ui.ask_note = None;
        }
    }

    pub(crate) fn ask_for_routine(&mut self, member: &str) {
        let text = self.crew_ui.routines.ask.text.trim().to_owned();
        if text.is_empty() || self.routines_locked() || self.crew_ui.routines.ask_note == Some(AskNote::Sending) {
            return;
        }
        self.crew.last_member = Some(member.to_owned());
        self.persist_crew();
        self.crew_ui.routines.ask_note = Some(AskNote::Sending);
        self.routine_command(
            "crew_routine_ask",
            json!({"memberId": member, "text": text}),
            Act::Ask(member.to_owned()),
        );
    }

    /// Send the dialog. An untouched proposal is approved as it stands; anything else is saved.
    pub(crate) fn submit_routine(&mut self, then: Then) {
        if self.routines_locked() {
            return;
        }
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return };
        if draft.saving.is_some() {
            return;
        }
        draft.error = None;
        if let Some(id) = draft.routine.clone().filter(|_| draft.untouched()) {
            match (draft.proposed, then) {
                (true, _) => {
                    draft.saving = Some(then);
                    let payload = json!({
                        "routineId": id,
                        "revision": draft.revision,
                        "enabled": then == Then::Close,
                    });
                    self.routine_command("crew_routine_approve", payload, Act::Approve(then));
                }
                (false, Then::Try) => {
                    draft.tried = true;
                    self.run_routine(&id);
                }
                (false, _) => {
                    let turn_on = draft.turns_on;
                    self.crew_ui.routines.dialog = None;
                    if turn_on {
                        self.set_routine_enabled(&id, true);
                    }
                }
            }
            return;
        }
        match draft.payload(then, &crate::chat_strips::user_timezone(), now_ms() as i64) {
            Ok(payload) => {
                draft.saving = Some(then);
                self.routine_command("crew_routine_save", payload, Act::Save(then));
            }
            Err(error) => draft.error = Some(error),
        }
    }

    pub(crate) fn set_routine_enabled(&mut self, id: &str, enabled: bool) {
        if self.routines_locked() || self.crew_ui.routines.switching(id) {
            return;
        }
        self.crew_ui.routines.switching.insert(id.to_owned(), enabled);
        self.routine_command(
            "crew_routine_set_enabled",
            json!({"routineId": id, "enabled": enabled}),
            Act::Enable(id.to_owned()),
        );
    }

    /// The panel's "If this computer is asleep", saved with the rest of the routine as it is.
    pub(crate) fn set_routine_missed(&mut self, id: &str, missed: Missed) {
        let Some(routine) = self.crew_ui.routines.list.get(id) else { return };
        if self.routines_locked() || routine.missed == missed {
            return;
        }
        let payload = json!({
            "memberId": routine.member_id,
            "routineId": routine.id,
            "baseRevision": routine.revision,
            "name": routine.name,
            "message": routine.message,
            "when": routine.when,
            "missed": missed.wire(),
            "enabled": routine.enabled,
        });
        self.routine_command("crew_routine_save", payload, Act::Save(Then::Stay));
    }

    pub(crate) fn run_routine(&mut self, id: &str) {
        self.crew_ui.routines.menu = None;
        if !self.routines_locked() {
            self.routine_command("crew_routine_run_now", json!({"routineId": id}), Act::RunNow);
        }
    }

    pub(crate) fn stop_routine_run(&mut self, run: &str) {
        if !self.routines_locked() {
            self.routine_command("crew_routine_cancel_run", json!({"runId": run}), Act::Stop);
        }
    }

    pub(crate) fn delete_routine(&mut self) {
        let Some(id) = self.crew_ui.routines.delete.take() else { return };
        if !self.routines_locked() {
            self.routine_command("crew_routine_delete", json!({"routineId": id}), Act::Delete(id));
        }
    }

    /// Whether this exact command is still unanswered.
    pub(crate) fn routine_busy(&self, kind: &str, payload: &Value) -> bool {
        self.crew_ui.routines.busy.contains(&fingerprint(kind, payload))
    }

    /// Send one change. The same change again while it is unanswered does nothing, and a retry
    /// after a dropped link reuses its command id, so the host runs it once.
    fn routine_command(&mut self, kind: &'static str, payload: Value, act: Act) {
        let print = fingerprint(kind, &payload);
        let now = now_ms();
        let ui = &mut self.crew_ui.routines;
        if !ui.busy.insert(print) {
            return;
        }
        let id = match ui.commands.get(&print) {
            Some((id, at)) if now - at < RETRY_MS => id.clone(),
            _ => crate::ids::uuid(),
        };
        ui.commands.insert(print, (id.clone(), now));
        log::info!("[crew.routines] {kind}");
        self.raw_call_with_command_id(kind, payload, id, |_| Pending::Crew(Call::Routine(act, print)));
    }

    /// Settle a routine request. `tag` is the call id of a read, or a command's fingerprint.
    pub(crate) fn crew_routine_reply(&mut self, act: Act, tag: u64, result: Result<Option<Value>, WsError>) {
        match act {
            Act::List => return self.routines_read(result),
            Act::Runs(of) => return self.runs_read(&of, tag, result),
            _ => {}
        }
        let ui = &mut self.crew_ui.routines;
        ui.busy.remove(&tag);
        // An unanswered command may have reached the host: its next try is the same command.
        if !matches!(&result, Err(e) if e.code == CLOSED) {
            ui.commands.remove(&tag);
        }
        if let Err(error) = &result {
            log::warn!("[crew.routines] change refused: {}", error.code);
            if error.code == "forbidden" {
                ui.view_only = true;
            }
        }
        match act {
            Act::Save(then) | Act::Approve(then) => self.routine_saved(then, result),
            Act::Enable(id) => {
                self.crew_ui.routines.switching.remove(&id);
                if !(matches!(&result, Err(e) if past(e)) && self.pick_new_time(&id)) {
                    self.routine_settled("Could not change the routine", result);
                }
            }
            Act::Seen(id) => {
                if matches!(&result, Err(e) if e.code == CLOSED) {
                    // The next look, on the new link, asks again.
                    self.crew_ui.routines.seen.remove(&id);
                } else {
                    self.routine_settled("Could not clear the failure", result);
                }
            }
            Act::RunNow => match result {
                Ok(_) => self.crew_ui.routines.runs_changed(),
                Err(e) => self.toast_error("Could not run it now", &words(&e)),
            },
            Act::Stop => {
                // A run that had already ended sends no frame of its own.
                self.crew_ui.routines.runs_changed();
                self.routine_settled("Could not stop it", result);
            }
            Act::Delete(id) => match result {
                Ok(_) => {
                    let ui = &mut self.crew_ui.routines;
                    ui.list.remove(&id);
                    if ui.panel.as_deref() == Some(id.as_str()) {
                        ui.panel = None;
                    }
                }
                Err(e) => self.toast_error("Could not delete the routine", &words(&e)),
            },
            Act::Ask(member) => self.asked(&member, result),
            Act::List | Act::Runs(_) => {}
        }
    }

    fn routines_read(&mut self, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => self.crew_routines_watched(&value.unwrap_or(Value::Null)),
            // The next link watches again.
            Err(e) if e.code == CLOSED => {}
            Err(e) => {
                log::warn!("[crew.routines] read refused: {}", e.code);
                self.crew_ui.routines.list.status =
                    if unknown_read(&e) { Status::Unsupported } else { Status::Error(words(&e)) };
            }
        }
    }

    fn runs_read(&mut self, of: &RunsOf, call: u64, result: Result<Option<Value>, WsError>) {
        let Some(runs) = self.crew_ui.routines.runs.get_mut(of).filter(|runs| runs.call == Some(call)) else {
            return;
        };
        runs.call = None;
        match result {
            Ok(value) => {
                runs.rows = routines::parse_runs(&value.unwrap_or(Value::Null));
                runs.loaded = true;
            }
            Err(e) if e.code == CLOSED => runs.stale = true,
            Err(e) => {
                log::warn!("[crew.routines] reading runs refused: {}", e.code);
                runs.failed = true;
            }
        }
    }

    /// A change with nothing of its own on screen: take the routine it answers with, or say why.
    fn routine_settled(&mut self, title: &str, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => {
                if let Some(routine) = reply_routine(value) {
                    self.crew_ui.routines.list.upsert(routine);
                }
            }
            Err(e) => self.toast_error(title, &words(&e)),
        }
    }

    fn routine_saved(&mut self, then: Then, result: Result<Option<Value>, WsError>) {
        if then == Then::Stay {
            return self.routine_settled("Could not change the routine", result);
        }
        match result {
            Ok(value) => {
                let routine = reply_routine(value);
                let ui = &mut self.crew_ui.routines;
                if let Some(routine) = &routine {
                    ui.asked.remove(&routine.member_id);
                    ui.list.upsert(routine.clone());
                }
                // The dialog may be closed, or open on another routine, by the time this lands.
                let mine = ui.dialog.as_ref().is_some_and(|d| d.saving == Some(then));
                if then == Then::Close {
                    if mine {
                        ui.dialog = None;
                    }
                    return;
                }
                if let Some(routine) = routine {
                    if let Some(draft) = ui.dialog.as_mut().filter(|_| mine) {
                        draft.saved(&routine);
                    }
                    self.run_routine(&routine.id);
                } else if let Some(draft) = ui.dialog.as_mut().filter(|_| mine) {
                    draft.saving = None;
                }
            }
            Err(e) => {
                let conflict = e.code == "REVISION_CONFLICT";
                let ui = &mut self.crew_ui.routines;
                let Some(draft) = ui.dialog.as_mut().filter(|d| d.saving == Some(then)) else {
                    return self.toast_error("Could not save the routine", &words(&e));
                };
                draft.saving = None;
                draft.error = Some(if conflict {
                    draft.conflict = true;
                    (Field::Form, if draft.untouched() { CHANGED } else { CONFLICT }.to_owned())
                } else if past(&e) {
                    draft.when_open = true;
                    (Field::When, words(&e))
                } else if e.code == "VALIDATION_ERROR" {
                    (Field::of_issue(&e.message), e.message.clone())
                } else {
                    (Field::Form, words(&e))
                });
                if conflict {
                    self.read_routines();
                }
            }
        }
    }

    fn asked(&mut self, member: &str, result: Result<Option<Value>, WsError>) {
        let name = self.crew.members.iter().find(|m| m.id == member).map_or(member, |m| m.name.as_str());
        let note = match &result {
            Ok(_) => AskNote::Sent,
            Err(e) if e.code == "CREW_MEMBER_BUSY" => {
                AskNote::Failed(format!("{name} is busy. Try again in a minute."))
            }
            Err(e) => AskNote::Failed(words(e)),
        };
        let ui = &mut self.crew_ui.routines;
        if ui.ask_member.as_deref() != Some(member) {
            return;
        }
        if result.is_ok() {
            let sentence = std::mem::take(&mut ui.ask).text.trim().to_owned();
            ui.asked.insert(member.to_owned(), sentence);
        }
        ui.ask_note = Some(note);
    }
}
