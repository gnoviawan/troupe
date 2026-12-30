//! Routines in the app: the lazy `routines` watch, the run lists, and what is open over them. The
//! host owns the routines; a command's reply (`routine_commands`) or the next watch frame is what
//! changes the list.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::{CrewMemberView, CrewPage};
use model::crew_groups::CrewGroupView;
use model::crew_routines::{self as routines, CrewRoutine, RoutineRun, Routines, Status, Whose};
use model::crew_routines_ended::{Ended, LastRuns};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};
use ui::overlay::ToastKind;

use super::about_state::{AboutTab, MemoryStatus, memory_failure};
use super::members::Call;
use super::routine_app::needs_run;
use super::routine_ask::{AskNote, AskOf, Asking, KeptAsk};
use super::routine_commands::{TIME_PASSED, words};
use super::routine_draft::page::DROPPED;
use super::routine_draft::{Draft, Field};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

#[path = "routine_group_scenes.rs"]
pub mod group_scenes;
#[path = "routine_here.rs"]
pub(crate) mod here;
#[path = "routine_page_scenes.rs"]
pub mod page_scenes;
#[path = "routine_posted.rs"]
pub(crate) mod posted;
#[path = "routine_talk_scenes.rs"]
pub mod talk_scenes;
#[path = "routine_told.rs"]
pub(crate) mod told;
#[path = "routines_in_code.rs"]
pub(crate) mod in_code;
#[path = "routine_who.rs"]
pub(crate) mod who;
#[path = "routine_whose.rs"]
pub(crate) mod whose;

/// How long after a sentence a member's proposal still counts as the answer to it.
const ANSWER_MS: f64 = 30.0 * 60_000.0;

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
    /// They were read over a link that dropped since.
    old: bool,
}

impl Runs {
    /// Read, and nothing has changed since.
    pub(super) fn current(&self) -> bool {
        self.loaded && !self.failed && self.call.is_none() && !self.stale
    }

    /// Read over the link that is live.
    pub(super) fn known(&self) -> bool {
        self.counted() && !self.old
    }

    /// Read, over a link that dropped since too, so the rows can be counted.
    pub(super) fn counted(&self) -> bool {
        self.loaded && !self.failed
    }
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
    /// A save for another member, in place of the proposal `old`, seen here at `revision`.
    Move { then: Then, old: String, revision: i64 },
    Approve(Then),
    Enable(String),
    /// The panel's asleep setting.
    Missed(String),
    Seen(String),
    RunNow(String),
    Stop,
    Delete(String),
    /// "No thanks", to a suggestion.
    Decline(String),
    /// The delete of a proposal, seen here at `revision`, whose copy another member now has.
    /// `again` after a link took the first answer with it.
    Replace { id: String, revision: i64, again: bool },
    /// What can be watched on the page of a form.
    PageTry,
    /// A look at the page of this routine now.
    PageLook(String),
    /// What was said in `group`, to tell that its run `run` ended.
    Told { group: String, run: Ended },
    /// A sentence for the teammate `by`, and whose routine it asks for.
    Ask { by: String, whose: Whose },
}

/// A **Look now** on its way.
pub(super) struct OnePageLook {
    pub call: u64,
    /// When the page was looked at before that.
    pub before: Option<u64>,
}

#[derive(Default)]
pub(crate) struct RoutinesUi {
    pub list: Routines,
    /// Those that wait, where a teammate suggested them.
    pub(super) suggested: super::suggested::SuggestedUi,
    /// The watch was asked for on this link.
    watched: bool,
    runs: BTreeMap<RunsOf, Runs>,
    /// The sentence box's text, and whose routine it asks for.
    pub ask: TextEdit,
    pub(super) ask_whose: Option<Whose>,
    pub ask_note: Option<AskNote>,
    /// The sentence the box waits for an answer to.
    pub(super) asking: Option<Asking>,
    /// Which box that is, and the words in the others.
    pub(super) ask_of: AskOf,
    pub(super) asks: BTreeMap<AskOf, KeptAsk>,
    /// The sentence last sent for each and when, until a proposal answers it.
    pub(super) asked: BTreeMap<Whose, (String, f64)>,
    /// The sentence each proposed routine answers, to quote over it.
    sentences: BTreeMap<String, String>,
    pub dialog: Option<Draft>,
    /// Dialogs left for an app's page or with their own, each to open again where it was.
    pub(crate) parked: Vec<Draft>,
    /// The routine whose panel is open.
    pub panel: Option<String>,
    /// The routine row whose menu is open.
    pub menu: Option<String>,
    pub delete: Option<String>,
    /// Takes a key press that lands after its dialog closed.
    pub scratch: TextEdit,
    /// Switches on their way to the host.
    pub(super) switching: BTreeMap<String, bool>,
    /// Routines whose asleep setting is on its way to the host.
    pub(super) setting: BTreeSet<String>,
    /// Routines whose page is looked at now.
    pub(super) looks: BTreeMap<String, OnePageLook>,
    /// What came of the last **Look now** in the panel, by its routine.
    pub(super) look_said: Option<(String, String)>,
    /// The last run each routine's failures were marked seen at, so one look sends one request.
    pub(super) seen: BTreeMap<String, String>,
    /// Commands on the wire, by fingerprint.
    pub(super) busy: BTreeSet<u64>,
    /// The id each unanswered command was sent under, and when.
    pub(super) commands: BTreeMap<u64, (String, f64)>,
    /// Replaced proposals whose delete went unanswered, with the revision it named. The next list
    /// says which are still there.
    pub(super) unanswered: Vec<(String, i64)>,
    /// The host refused a change from this device.
    pub(super) view_only: bool,
    /// The runs in groups that ended last, once the host has said which.
    ended: Option<LastRuns>,
    /// Which lists Code's Automations tab shows.
    pub(super) in_code: in_code::Show,
}

impl RoutinesUi {
    /// The link was replaced: watch and read again. Commands in flight settle as `closed`. Which of the
    /// parked forms waited for a look at their page: its answer went with the link.
    pub fn relink(&mut self) -> Vec<usize> {
        self.watched = false;
        self.view_only = false;
        if let Some(draft) = &mut self.dialog {
            draft.event.picker.relink();
        }
        if let Some(draft) = &mut self.dialog {
            draft.page.relink();
        }
        let parked = self.parked.iter_mut().enumerate();
        let lost = parked.filter_map(|(at, draft)| draft.page.relink().then_some(at)).collect();
        if let Some(id) = self.panel.clone().filter(|id| self.looks.contains_key(id)) {
            self.look_said = Some((id, DROPPED.to_owned()));
        }
        self.looks.clear();
        for runs in self.runs.values_mut() {
            runs.call = None;
            runs.stale = true;
        }
        if self.list.status != Status::Ready {
            self.list.status = Status::Loading;
        }
        lost
    }

    /// The link came back: a run may have ended meanwhile, so each list is read again.
    pub(super) fn link_back(&mut self) {
        for runs in self.runs.values_mut() {
            runs.stale = true;
            runs.old = true;
        }
    }

    /// Something typed here is not on the host: an open form, one that was put aside, or a sentence.
    pub fn unsaved(&self) -> bool {
        self.dialog.is_some() || !self.parked.is_empty() || !self.ask.text.trim().is_empty() || !self.asks.is_empty()
    }

    pub fn runs(&self, of: &RunsOf) -> Option<&Runs> {
        self.runs.get(of)
    }

    /// The run whose chat is `chat`, among the runs read so far.
    pub fn run_in(&self, chat: &str) -> Option<&RoutineRun> {
        self.runs.values().flat_map(|runs| &runs.rows).find(|run| run.chat_id.as_deref() == Some(chat))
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
    pub(super) fn follow_dialog(&mut self) {
        let Some(draft) = &mut self.dialog else { return };
        match draft.routine.as_ref().and_then(|id| self.list.get(id)) {
            Some(routine) => draft.follow(routine),
            None if draft.deleted() => draft.start_over(),
            None => {}
        }
    }

    /// The open dialog, when the request `tag` answers is its own.
    pub(super) fn dialog_of(&mut self, tag: u64) -> Option<&mut Draft> {
        self.dialog.as_mut().filter(|draft| draft.waits_for(tag))
    }

    /// A run started, reached its chat or ended. A list that is on screen is read again; the
    /// others wait until they are.
    pub(super) fn runs_changed(&mut self) {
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

impl State {
    /// Whether this device may only look at routines.
    pub(crate) fn routines_locked(&self) -> bool {
        self.crew.read_only
            || self.crew_ui.routines.view_only
            || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }

    /// Today, Schedule, Activity, About, Crew's page and the Automations tab in Code, the panel and
    /// the talks, where a teammate suggests one, read routines while they are on screen.
    /// Never at boot.
    pub(crate) fn crew_routines_tick(&mut self) -> bool {
        let crew = self.in_crew();
        let home = self.code_home_on();
        let talk = self.crew_talk_on();
        let automations = self.code_automations_on();
        let code = automations || !self.code_crew_on_screen().is_empty();
        if self.session.status != client::link::Status::Live || !(crew || code || talk) || !self.crew.loaded {
            return false;
        }
        let about = self.about_member_id();
        let today = crew && self.crew.crew_page == CrewPage::Today;
        // Crew's page in Code has the latest of Activity under it.
        let week = crew && matches!(self.crew.crew_page, CrewPage::Schedule | CrewPage::Activity) || home || self.code_activity_on();
        let panel = self.crew_ui.routines.panel.clone();
        if about.is_none() && !today && !week && !home && panel.is_none() && !talk && !automations {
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
        // A run that failed long ago keeps away how a routine stands, until its reason is known.
        let odd = automations && self.crew_ui.routines.list.all().iter().any(needs_run);
        if odd {
            changed |= self.read_runs(RunsOf::Week);
        }
        if odd || self.on_schedule() && self.crew_ui.feeds.all_routines {
            changed |= self.read_reasons(|_| true, &RunsOf::Week);
        } else if self.on_schedule() {
            // The week says of an app only how often it started one.
            changed |= self.read_reasons(CrewRoutine::is_page, &RunsOf::Week);
        }
        // The phone lists the routines on the Job tab too, where a run says why one failed.
        let list = &self.crew_ui.routines.list;
        let why = |id: &String| list.of(id).into_iter().any(needs_run);
        if let Some(id) = about.filter(|id| self.crew_ui.about_tab == AboutTab::Routines || why(id)) {
            let of = RunsOf::Member(id.clone());
            changed |= self.read_runs(of.clone());
            changed |= self.read_reasons(|routine| routine.whose.member() == Some(id.as_str()), &of);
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
            .is_some_and(Runs::current);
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

    pub(super) fn read_runs(&mut self, of: RunsOf) -> bool {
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

    pub(super) fn read_routines(&mut self) {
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

    /// A member left, or a group was deleted, while a routine of theirs was open here or waited:
    /// close it and say why. What was written waits for the next new routine. `before` and `groups`
    /// are the crew as it was, for the name.
    pub(crate) fn drop_gone_routines(&mut self, before: &[CrewMemberView], groups: &[CrewGroupView]) {
        if !self.crew.loaded {
            return;
        }
        let gone = |whose: &Whose| match whose {
            Whose::Member(id) => !id.is_empty() && !self.crew.members.iter().any(|m| m.id == *id),
            Whose::Group(id) => !self.crew.groups.iter().any(|group| group.id == *id),
        };
        let ui = &mut self.crew_ui.routines;
        let panel = ui.panel.as_ref().and_then(|id| ui.list.get(id)).map(|r| r.whose.clone()).filter(gone);
        let dialog = ui.dialog.as_ref().map(|draft| draft.whose.clone()).filter(gone);
        let open = ui.dialog.take_if(|draft| gone(&draft.whose)).filter(Draft::filled);
        ui.parked.extend(open);
        // The answer to a save that is on its way settles its own form.
        let waiting = ui.parked.iter_mut().filter(|draft| gone(&draft.whose) && draft.saving.is_none());
        let parked: Vec<Whose> = waiting.map(Draft::leave_home).collect();
        let words = match dialog.as_ref().or(panel.as_ref()).or(parked.first()) {
            None => return,
            Some(Whose::Member(id)) => {
                let name = before.iter().find(|m| m.id == *id).map_or("This teammate", |m| m.name.as_str());
                format!("{name} isn't on the crew any more")
            }
            Some(Whose::Group(id)) => {
                let name = groups.iter().find(|group| group.id == *id).map_or("This group", |group| group.name.as_str());
                format!("{name} was deleted")
            }
        };
        log::info!("[crew.routines] whose routine was open here is gone; closing it");
        if dialog.is_some() {
            super::routine_dialog::close(self);
        }
        if panel.is_some() {
            super::routine_panel::close(self);
        }
        let kept = "What you wrote is kept. Start a new routine for someone else to go on where you were.";
        self.toasts.push(self.now, ToastKind::Info, words, (!parked.is_empty()).then_some(kept));
    }

    /// A routine whose form waits was deleted: the words are a new one's now.
    fn keep_deleted_routines(&mut self) {
        let ui = &mut self.crew_ui.routines;
        let mut whose = Vec::new();
        for draft in ui.parked.iter_mut().filter(|draft| draft.deleted()) {
            if draft.routine.as_ref().is_some_and(|id| ui.list.get(id).is_none()) {
                draft.start_over();
                whose.push(draft.whose.clone());
            }
        }
        for whose in whose {
            log::info!("[crew.routines] a routine whose form waits was deleted; keeping it as a new one");
            let name = whose::Owner::of(self, &whose).map_or("someone", whose::Owner::name);
            let how = format!("Start a new routine for {name} to go on where you were.");
            let title = "The routine was deleted. What you wrote is kept";
            self.toasts.push(self.now, ToastKind::Info, title, Some(how.as_str()));
        }
    }

    pub(crate) fn crew_routines_watched(&mut self, value: &Value) {
        match self.crew_ui.routines.list.replace(value) {
            Ok(proposals) => {
                let left_out = self.crew_ui.routines.list.left_out;
                if left_out > 0 {
                    log::warn!("[crew.routines] {left_out} routines cannot be read and are left out");
                }
                self.drop_landed_routines();
                self.keep_deleted_routines();
                self.routines_changed(proposals);
                for (old, revision) in std::mem::take(&mut self.crew_ui.routines.unanswered) {
                    self.drop_replaced(old, revision, true);
                }
            }
            Err(e) => {
                log::warn!("[crew.routines] unreadable routines: {e}");
                self.crew_ui.routines.list.status =
                    Status::Error("Troupe couldn't read your routines.".to_owned());
            }
        }
    }

    /// The host refused the watch. The plain read says why: an older host does not know it.
    pub(crate) fn crew_routines_refused(&mut self, error: &WsError) {
        log::warn!("[crew.routines] watch refused: {}", error.code);
        // The link asks for a refused watch again for as long as it is wanted. Each refusal is
        // read once, so the page says what is wrong now, until the host turns out to be too old.
        if error.code != "rate_limited" && self.crew_ui.routines.list.status != Status::Unsupported {
            self.read_routines();
        }
    }

    fn routines_changed(&mut self, proposals: Vec<(Whose, String)>) {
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
        for (whose, id) in &proposals {
            if let Some((sentence, at)) = ui.asked.remove(whose)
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
                proposals.into_iter().find(|(whose, _)| whose.member() == Some(open.as_str())).map(|(_, id)| id)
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
        let fresh = Draft::of(routine, sentence, now_ms() as i64);
        if !self.unpark_routine(|draft| draft.routine.as_deref() == Some(id)) {
            self.crew_ui.routines.dialog = Some(fresh);
        }
        // The host sends a frame only when a routine changes, so the slots listed may have passed.
        self.raw_call_with("crew_routines", json!({}), |call| Pending::Crew(Call::Routine(Act::Refresh, call)));
    }

    /// The dialog with nothing in it, for a teammate.
    pub(crate) fn new_routine(&mut self, member: &str) {
        self.new_routine_for(Whose::Member(member.to_owned()));
    }

    /// "Use a form": the dialog with nothing in it.
    pub(crate) fn new_routine_for(&mut self, whose: Whose) {
        if self.unpark_routine(|draft| draft.routine.is_none() && draft.whose == whose) {
            return;
        }
        // What was written for somebody who left goes on for whoever is picked next.
        let nobodys = self.unpark_routine(|draft| draft.routine.is_none() && draft.is_nobodys());
        match &mut self.crew_ui.routines.dialog {
            Some(draft) if nobodys => draft.take_home(whose),
            dialog => *dialog = Some(Draft::new(whose, now_ms() as i64)),
        }
    }

    /// The dialog was left for an app's page, or its own went. What it holds waits for the same
    /// routine, or for the next new one for the same teammate or group.
    pub(super) fn park_routine(&mut self, draft: Option<Draft>) {
        let Some(draft) = draft else { return };
        log::info!("[crew.routines] keeping the routine that was open");
        let words = self.goes_on(&draft);
        let title = if draft.looks_at_page() { "Troupe goes on looking at the page" } else { "Your changes are kept" };
        // A save on the wire needs them only if it is refused, and says so then.
        let saving = draft.saving.is_some();
        self.crew_ui.routines.parked.push(draft);
        if saving {
            return;
        }
        self.toasts.push(self.now, ToastKind::Info, title, Some(words.as_str()));
    }

    /// How to come back to a form that waits.
    pub(super) fn goes_on(&self, draft: &Draft) -> String {
        let how = match &draft.routine {
            Some(_) => "Open the routine again".to_owned(),
            None => match whose::Owner::of(self, &draft.whose) {
                Some(owner) => format!("Start a new routine for {}", owner.name()),
                // The crew is read again after a link was lost.
                None => "Start a new routine".to_owned(),
            },
        };
        format!("{how} to go on where you were.")
    }

    /// Open the dialog that waits, if the one asked for does.
    fn unpark_routine(&mut self, asked: impl Fn(&Draft) -> bool) -> bool {
        let ui = &mut self.crew_ui.routines;
        let Some(at) = ui.parked.iter().position(asked) else { return false };
        let mut draft = ui.parked.remove(at);
        draft.resume();
        ui.dialog = Some(draft);
        ui.follow_dialog();
        true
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

    /// A row's switch or run was refused because the routine changed. The row does not show its
    /// message, so open the panel, unless the user has moved on.
    pub(super) fn show_changed(&mut self, id: &str) {
        if self.crew_ui.routines.panel.is_none() && self.routine_in_sight(id) {
            self.open_routine(id);
        }
    }

    /// Whether the person still looks at this routine, in its panel or where it is listed, so that a form
    /// or a panel may open there by itself.
    pub(super) fn routine_in_sight(&self, id: &str) -> bool {
        let ui = &self.crew_ui.routines;
        let Some(routine) = ui.list.get(id).filter(|_| ui.dialog.is_none()) else { return false };
        if let Some(panel) = &ui.panel {
            return panel == id;
        }
        let about = self.about_member_id();
        about.is_some() && about.as_deref() == routine.whose.member() || self.on_schedule() || self.code_automations_on()
    }

    pub(crate) fn open_routine(&mut self, id: &str) {
        let ui = &mut self.crew_ui.routines;
        match ui.list.get(id) {
            Some(routine) if routine.proposed => self.edit_routine(id),
            Some(_) => {
                ui.panel = Some(id.to_owned());
                ui.look_said = None;
                self.crew_routines_tick();
            }
            None => {}
        }
    }

    pub(super) fn routines_read(&mut self, result: Result<Option<Value>, WsError>) {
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

    pub(super) fn runs_read(&mut self, of: &RunsOf, call: u64, result: Result<Option<Value>, WsError>) {
        let Some(runs) = self.crew_ui.routines.runs.get_mut(of).filter(|runs| runs.call == Some(call)) else {
            return;
        };
        runs.call = None;
        match result {
            Ok(value) => {
                runs.rows = routines::parse_runs(&value.unwrap_or(Value::Null));
                runs.loaded = true;
                runs.old = false;
            }
            Err(e) if e.code == CLOSED => runs.stale = true,
            Err(e) => {
                log::warn!("[crew.routines] reading runs refused: {}", e.code);
                runs.failed = true;
            }
        }
    }
}
