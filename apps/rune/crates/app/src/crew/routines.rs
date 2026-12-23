//! Routines in the app: the lazy `routines` watch, the run lists, and every host command the
//! tab, the dialog, the panel and Today send. The host owns the routines; a command's reply or
//! the next watch frame is what changes the list.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

use model::crew::{CrewMemberView, CrewPage};
use model::crew_routines::{self as routines, CrewRoutine, Missed, RoutineRun, Routines, Status};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};
use ui::overlay::ToastKind;

use super::about_state::{AboutTab, MemoryStatus, memory_failure};
use super::members::Call;
use super::routine_ask::AskNote;
use super::routine_draft::{CHANGED, Draft, Field};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How long a retry of an unanswered command counts as the same action.
pub(super) const RETRY_MS: f64 = 10.0 * 60_000.0;
/// How long after a sentence a member's proposal still counts as the answer to it.
const ANSWER_MS: f64 = 30.0 * 60_000.0;
const CANNOT_CHANGE: &str = "This device can't change routines";
const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
const TIME_PASSED: &str = "The time for this routine has passed. Pick a new time.";

/// Which list of runs a read fills.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RunsOf {
    Member(String),
    Routine(String),
    Today,
    /// Everyone's, for Schedule and Activity.
    Week,
}

impl RunsOf {
    fn payload(&self) -> Value {
        match self {
            RunsOf::Member(id) => json!({"memberId": id, "limit": RUNS_READ}),
            RunsOf::Routine(id) => json!({"routineId": id, "limit": RUNS_READ}),
            RunsOf::Today => json!({"limit": routines::RUNS_LISTED}),
            RunsOf::Week => json!({"limit": routines::RUNS_LISTED}),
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
}

/// How many runs a member's or a routine's list reads.
pub(super) const RUNS_READ: usize = 10;

/// A routine request on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    List,
    /// The list again, for its next runs. A refusal leaves what is on screen.
    Refresh,
    Runs(RunsOf),
    Save(Then),
    /// A save for another member, in place of this proposal.
    Move(Then, String),
    Approve(Then),
    Enable(String),
    /// The panel's asleep setting.
    Missed(String),
    Seen(String),
    RunNow,
    Stop,
    Delete(String),
    Ask(String),
}

#[derive(Default)]
pub(crate) struct RoutinesUi {
    pub list: Routines,
    /// The watch was asked for on this link.
    watched: bool,
    runs: BTreeMap<RunsOf, Runs>,
    /// The sentence box's text, and the member it belongs to.
    pub ask: TextEdit,
    pub(super) ask_member: Option<String>,
    pub ask_note: Option<AskNote>,
    /// The request the box waits for. Leaving the member gives it up, so a late answer does not
    /// take words typed since.
    pub(super) asking: Option<u64>,
    /// The sentence each member was last sent and when, until a proposal answers it.
    pub(super) asked: BTreeMap<String, (String, f64)>,
    /// The sentence each proposed routine answers, to quote over it.
    sentences: BTreeMap<String, String>,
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
    /// Routines whose asleep setting is on its way to the host.
    setting: BTreeSet<String>,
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
    /// moment is gone reads as off whatever the host says: nothing will start it.
    pub fn switch_on(&self, routine: &CrewRoutine) -> bool {
        self.switching.get(&routine.id).copied().unwrap_or(routine.enabled && !routine.spent(now_ms() as i64))
    }

    pub fn switching(&self, id: &str) -> bool {
        self.switching.contains_key(id)
    }

    /// The asleep setting is being saved.
    pub fn setting(&self, id: &str) -> bool {
        self.setting.contains(id)
    }

    /// A read of these runs was refused, for a scene.
    pub fn fail(&mut self, of: RunsOf) {
        self.runs.insert(of, Runs { failed: true, ..Runs::default() });
    }

    /// Runs as the host lists them, for a scene.
    pub fn fill(&mut self, of: RunsOf, value: &Value) {
        let runs = Runs { rows: routines::parse_runs(value), loaded: true, ..Runs::default() };
        self.runs.insert(of, runs);
    }

    /// The dialog's routine as the list has it now.
    fn follow_dialog(&mut self) {
        let Some(draft) = &mut self.dialog else { return };
        match draft.routine.as_ref().and_then(|id| self.list.get(id)) {
            Some(routine) => draft.follow(routine),
            None if draft.deleted() => draft.start_over(),
            None => {}
        }
    }

    /// The open dialog, when the request `tag` answers is its own.
    fn dialog_of(&mut self, tag: u64) -> Option<&mut Draft> {
        self.dialog.as_mut().filter(|draft| draft.saving.is_some() && draft.sent == tag)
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
pub(super) fn unknown_read(error: &WsError) -> bool {
    error.code == "unsupported"
        || error.code == "forbidden"
        || matches!(memory_failure(error), MemoryStatus::Unsupported)
}

pub(super) fn words(error: &WsError) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "forbidden" => CANNOT_CHANGE.to_owned(),
        "not_found" => "It isn't there any more. Someone may have removed it.".to_owned(),
        "CREW_ROUTINE_NOT_APPROVED" => "Check this routine and turn it on first.".to_owned(),
        "REVISION_CONFLICT" => CHANGED.to_owned(),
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

pub(super) fn fingerprint(kind: &str, payload: &Value) -> u64 {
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

    /// Today, Schedule, Activity, About, Crew's page in Code and the panel read routines while
    /// they are on screen.
    /// Never at boot.
    pub(crate) fn crew_routines_tick(&mut self) -> bool {
        let crew = self.in_crew();
        let home = self.code_page_on().is_some_and(|page| page.kind == super::code_home::Kind::Home);
        if self.session.status != client::link::Status::Live || !(crew || home) || !self.crew.loaded {
            return false;
        }
        let about = self.about_member_id().filter(|_| crew);
        let today = crew && self.crew.crew_page == CrewPage::Today;
        let week = crew && matches!(self.crew.crew_page, CrewPage::Schedule | CrewPage::Activity);
        let panel = self.crew_ui.routines.panel.clone();
        if about.is_none() && !today && !week && !home && panel.is_none() {
            return false;
        }
        let mut changed = self.watch_routines();
        if self.crew_ui.routines.list.status != Status::Ready {
            return changed;
        }
        if today || home {
            changed |= self.read_runs(RunsOf::Today);
        }
        if week {
            changed |= self.read_runs(RunsOf::Week);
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
            .is_some_and(|runs| runs.loaded && !runs.failed && runs.call.is_none() && !runs.stale);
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

    /// Read a list of runs again after a refusal.
    pub(crate) fn retry_runs(&mut self, of: &RunsOf) {
        if let Some(runs) = self.crew_ui.routines.runs.get_mut(of) {
            runs.failed = false;
            runs.stale = true;
        }
        self.crew_routines_tick();
    }

    /// A member left while their routine was open here: close it and say why. `before` is the
    /// crew as it was, for the name.
    pub(crate) fn drop_gone_routines(&mut self, before: &[CrewMemberView]) {
        if !self.crew.loaded {
            return;
        }
        let ui = &self.crew_ui.routines;
        let dialog = ui.dialog.as_ref().map(|draft| draft.member.clone());
        let panel = ui.panel.as_ref().and_then(|id| ui.list.get(id)).map(|r| r.member_id.clone());
        let gone = |id: &String| !self.crew.members.iter().any(|m| m.id == *id);
        let (dialog, panel) = (dialog.filter(gone), panel.filter(gone));
        let Some(id) = dialog.as_ref().or(panel.as_ref()) else { return };
        let name = before.iter().find(|m| m.id == *id).map_or("This teammate", |m| m.name.as_str());
        let words = format!("{name} isn't on the crew any more");
        log::info!("[crew.routines] the open routine's member left; closing it");
        if dialog.is_some() {
            super::routine_dialog::close(self);
        }
        if panel.is_some() {
            super::routine_panel::close(self);
        }
        self.toasts.push(self.now, ToastKind::Info, words, None);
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
        ui.follow_dialog();
        // The first proposal after a sentence is the answer to it. One that came of anything
        // else, such as a mail the member read, is the member's own idea.
        let mut answer = None;
        for (member, id) in &proposals {
            if let Some((sentence, at)) = ui.asked.remove(member)
                && now_ms() - at < ANSWER_MS
            {
                ui.sentences.insert(id.clone(), sentence);
                answer = Some(id.clone());
            }
        }
        if self.crew_ui.routines.dialog.is_some() {
            return;
        }
        let open = match self.about_member_id() {
            Some(open) if self.crew_ui.about_tab == AboutTab::Routines => {
                proposals.into_iter().find(|(member, _)| *member == open).map(|(_, id)| id)
            }
            // Everyone's page opens only what was asked for from here.
            None if self.on_schedule() && self.crew_ui.routines.panel.is_none() => answer,
            _ => None,
        };
        if let Some(id) = open {
            log::info!("[crew.routines] a proposal arrived; opening it");
            self.crew_ui.routines.ask_note = None;
            self.edit_routine(&id);
        }
    }

    pub(crate) fn on_schedule(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Schedule
    }

    /// Open the dialog for a routine that exists: a proposal to check, or an edit.
    pub(crate) fn edit_routine(&mut self, id: &str) {
        let ui = &mut self.crew_ui.routines;
        ui.menu = None;
        let Some(routine) = ui.list.get(id) else { return };
        let sentence = ui.sentences.get(&routine.id).filter(|_| routine.proposed).cloned();
        ui.dialog = Some(Draft::of(routine, sentence, now_ms() as i64));
        // The host sends a frame only when a routine changes, so the slots listed may have passed.
        self.raw_call_with("crew_routines", json!({}), |call| Pending::Crew(Call::Routine(Act::Refresh, call)));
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

    /// A row's switch was refused because the routine changed. The row does not show its
    /// message, so open the panel, unless the user has moved on.
    fn show_changed(&mut self, id: &str) {
        let ui = &self.crew_ui.routines;
        let member = ui.list.get(id).map(|r| r.member_id.clone());
        let listed = member.is_some() && (self.about_member_id() == member || self.on_schedule());
        if ui.dialog.is_none() && ui.panel.is_none() && listed {
            self.open_routine(id);
        }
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

    /// Send the dialog. What the host already has is turned on by approving the revision on
    /// screen; anything else is saved whole, against that revision.
    pub(crate) fn submit_routine(&mut self, then: Then) {
        if self.routines_locked() {
            return;
        }
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return };
        if draft.saving.is_some() {
            return;
        }
        draft.error = None;
        draft.tried = false;
        // A proposal has to be approved before it can run. Trying one saves it without `enabled`:
        // it stays off, unless another device has turned it on meanwhile.
        let tries_proposal = then == Then::Try && draft.proposed;
        if let Some(id) = draft.routine.clone().filter(|_| !tries_proposal && draft.untouched()) {
            let (revision, turns_on) = (draft.revision, draft.turns_on);
            match then {
                Then::Close if turns_on => {
                    let payload = json!({"routineId": id, "revision": revision, "enabled": true});
                    self.send_draft("crew_routine_approve", payload, Act::Approve(then), then);
                }
                Then::Close => self.crew_ui.routines.dialog = None,
                Then::Try => self.try_routine(&id),
            }
            return;
        }
        let act = match draft.replaces() {
            Some(old) => Act::Move(then, old.clone()),
            None => Act::Save(then),
        };
        match draft.payload(then, &crate::chat_strips::user_timezone(), now_ms() as i64) {
            Ok(payload) => self.send_draft("crew_routine_save", payload, act, then),
            Err(error) => draft.error = Some(error),
        }
    }

    /// Send a request of the dialog's. Only its own answer settles the dialog.
    fn send_draft(&mut self, kind: &'static str, payload: Value, act: Act, then: Then) {
        let print = self.routine_command(kind, payload, act);
        if let Some(draft) = &mut self.crew_ui.routines.dialog {
            draft.saving = Some(then);
            draft.sent = print;
        }
    }

    /// Run the dialog's routine once; it says so when the host has started it.
    fn try_routine(&mut self, id: &str) {
        self.send_draft("crew_routine_run_now", json!({"routineId": id}), Act::RunNow, Then::Try);
    }

    /// A row's or the panel's switch. On is an approval of the revision this device lists, so
    /// a version nobody here has seen is never turned on.
    pub(crate) fn set_routine_enabled(&mut self, id: &str, enabled: bool) {
        if self.routines_locked() || self.crew_ui.routines.switching(id) {
            return;
        }
        let Some(revision) = self.crew_ui.routines.list.get(id).map(|r| r.revision) else { return };
        self.crew_ui.routines.switching.insert(id.to_owned(), enabled);
        let act = Act::Enable(id.to_owned());
        if enabled {
            let payload = json!({"routineId": id, "revision": revision, "enabled": true});
            self.routine_command("crew_routine_approve", payload, act);
        } else {
            self.routine_command("crew_routine_set_enabled", json!({"routineId": id, "enabled": false}), act);
        }
    }

    /// The panel's "If this computer is asleep", saved with the rest of the routine as it is.
    /// Whether it is on is left out, so the host keeps it.
    pub(crate) fn set_routine_missed(&mut self, id: &str, missed: Missed) {
        let Some(routine) = self.crew_ui.routines.list.get(id) else { return };
        if self.routines_locked() || routine.missed == missed || self.crew_ui.routines.setting(id) {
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
        });
        self.crew_ui.routines.setting.insert(id.to_owned());
        self.routine_command("crew_routine_save", payload, Act::Missed(id.to_owned()));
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
    /// after a dropped link reuses its command id, so the host runs it once. A switch and a look
    /// at the failures always get a new id: twice does no harm, while for a used id the host only
    /// replays its old answer, and a routine switched since would stay as it is. Answers the
    /// fingerprint its reply comes back with.
    pub(super) fn routine_command(&mut self, kind: &'static str, payload: Value, act: Act) -> u64 {
        // A switch or a setting settles on its own: the dialog may send the very same change.
        let own = matches!(act, Act::Enable(_) | Act::Missed(_));
        let print = fingerprint(kind, &payload) ^ u64::from(own);
        let now = now_ms();
        let ui = &mut self.crew_ui.routines;
        if !ui.busy.insert(print) {
            return print;
        }
        let repeats = matches!(kind, "crew_routine_approve" | "crew_routine_set_enabled" | "crew_routine_seen");
        let id = match ui.commands.get(&print) {
            Some((id, at)) if !repeats && now - at < RETRY_MS => id.clone(),
            _ => crate::ids::uuid(),
        };
        ui.commands.insert(print, (id.clone(), now));
        log::info!("[crew.routines] {kind}");
        self.raw_call_with_command_id(kind, payload, id, |_| Pending::Crew(Call::Routine(act, print)));
        print
    }

    /// Settle a routine request. `tag` is the call id of a read, or a command's fingerprint.
    pub(crate) fn crew_routine_reply(&mut self, act: Act, tag: u64, result: Result<Option<Value>, WsError>) {
        match act {
            Act::List => return self.routines_read(result),
            Act::Refresh => {
                match result {
                    Ok(value) => self.crew_routines_watched(&value.unwrap_or(Value::Null)),
                    Err(e) => log::warn!("[crew.routines] refresh refused: {}", e.code),
                }
                return;
            }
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
            Act::Save(then) | Act::Approve(then) => self.routine_saved(then, tag, result),
            Act::Move(then, old) => {
                let saved = result.is_ok();
                self.routine_saved(then, tag, result);
                // Another device may have approved the old one since. Then it is no proposal to
                // replace but a routine somebody wants, so both stay.
                let stored = self.crew_ui.routines.list.get(&old);
                let kept = stored.filter(|r| saved && !r.proposed).map(|r| r.name.clone());
                if saved && stored.is_some_and(|r| r.proposed) {
                    self.routine_command("crew_routine_delete", json!({"routineId": old}), Act::Delete(old));
                } else if let Some(name) = kept {
                    log::info!("[crew.routines] the replaced proposal was approved elsewhere; keeping it");
                    let words = format!("{name} was approved elsewhere, so the old one stays too");
                    self.toasts.push(self.now, ToastKind::Info, words, None);
                }
            }
            Act::Enable(id) => {
                self.crew_ui.routines.switching.remove(&id);
                if !(matches!(&result, Err(e) if past(e)) && self.pick_new_time(&id)) {
                    let conflict = matches!(&result, Err(e) if e.code == "REVISION_CONFLICT");
                    self.routine_settled("Could not change the routine", result);
                    if conflict {
                        self.show_changed(&id);
                    }
                }
            }
            Act::Missed(id) => {
                self.crew_ui.routines.setting.remove(&id);
                self.routine_settled("Could not change the routine", result);
            }
            Act::Seen(id) => {
                if matches!(&result, Err(e) if e.code == CLOSED) {
                    // The next look, on the new link, asks again.
                    self.crew_ui.routines.seen.remove(&id);
                } else {
                    self.routine_settled("Could not clear the failure", result);
                }
            }
            Act::RunNow => self.routine_started(tag, result),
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
            Act::Ask(member) => self.asked(&member, tag, result),
            Act::List | Act::Refresh | Act::Runs(_) => {}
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

    /// The host started a run, or refused to. The dialog that asked for it says which.
    fn routine_started(&mut self, tag: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.routines;
        if result.is_ok() {
            ui.runs_changed();
        }
        if let Some(draft) = ui.dialog_of(tag) {
            draft.saving = None;
            match result {
                Ok(_) => draft.tried = true,
                Err(e) => draft.error = Some((Field::Form, format!("It didn't start. {}", words(&e)))),
            }
            ui.follow_dialog();
        } else if let Err(e) = result {
            self.toast_error("Could not run it now", &words(&e));
        }
    }

    /// A change with nothing of its own on screen: take the routine it answers with, or say why.
    fn routine_settled(&mut self, title: &str, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => {
                if let Some(routine) = reply_routine(value) {
                    self.crew_ui.routines.list.upsert(routine);
                    self.crew_ui.routines.follow_dialog();
                }
            }
            Err(e) => {
                self.toast_error(title, &words(&e));
                if e.code == "REVISION_CONFLICT" {
                    self.read_routines();
                }
            }
        }
    }

    fn routine_saved(&mut self, then: Then, tag: u64, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => {
                let routine = reply_routine(value);
                let ui = &mut self.crew_ui.routines;
                if let Some(routine) = &routine {
                    ui.list.upsert(routine.clone());
                }
                // The dialog may be closed, or open on another routine, by the time this lands.
                let mine = ui.dialog_of(tag).is_some();
                match (then, routine) {
                    (Then::Close, _) if mine => ui.dialog = None,
                    (Then::Close, Some(routine)) => {
                        let how = if routine.enabled { "is on" } else { "is saved" };
                        self.toasts.push(self.now, ToastKind::Success, format!("{} {how}", routine.name), None);
                    }
                    (Then::Close, None) => {}
                    (Then::Try, Some(routine)) if mine => {
                        if let Some(draft) = &mut ui.dialog {
                            draft.saved(&routine);
                        }
                        self.try_routine(&routine.id);
                    }
                    (Then::Try, Some(routine)) => self.run_routine(&routine.id),
                    (Then::Try, None) => {
                        if let Some(draft) = ui.dialog_of(tag) {
                            draft.saving = None;
                        }
                    }
                }
            }
            Err(e) => {
                let conflict = e.code == "REVISION_CONFLICT";
                let ui = &mut self.crew_ui.routines;
                let Some(draft) = ui.dialog_of(tag) else {
                    return self.toast_error("Could not save the routine", &words(&e));
                };
                draft.saving = None;
                if conflict {
                    draft.stale();
                } else if e.code == "not_found" && draft.routine.is_some() && draft.replaces().is_none() {
                    draft.start_over();
                } else if past(&e) {
                    draft.when_open = true;
                    draft.error = Some((Field::When, words(&e)));
                } else if e.code == "VALIDATION_ERROR" {
                    draft.error = Some((Field::of_issue(&e.message), e.message.clone()));
                } else {
                    draft.error = Some((Field::Form, words(&e)));
                }
                // A frame that came while this was on the wire waited for its answer.
                ui.follow_dialog();
                if conflict {
                    self.read_routines();
                }
            }
        }
    }
}
