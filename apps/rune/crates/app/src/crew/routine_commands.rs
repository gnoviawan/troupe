//! What the routine controls send and what the host's answers do: saves, approvals, switches, runs
//! and deletes. The list and the runs are in `routines`.

use std::hash::{Hash, Hasher};

use model::crew_routine_page::{looks_again, problem_words};
use model::crew_routines::{self as routines, CrewRoutine, Missed};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;

use super::app_source::{Part, issues};
use super::member_view::older_words;
use super::members::Call;
use super::routine_draft::page::problem_of;
use super::routine_draft::{CHANGED, Draft, Field, MAY_BE_SAVED, NOBODY, PagePart};
use super::routine_event::HOST;
use super::routines::{Act, Then, who};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How long a retry of an unanswered command counts as the same action.
pub(super) const RETRY_MS: f64 = 10.0 * 60_000.0;
const CANNOT_CHANGE: &str = "This device can't change routines.";
const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
pub(super) const TIME_PASSED: &str = "The time for this routine has passed. Pick a new time.";

pub(super) fn words(error: &WsError) -> String {
    if let Some(problem) = problem_of(error) {
        return format!("{}.", problem_words(problem));
    }
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "forbidden" => CANNOT_CHANGE.to_owned(),
        "not_found" => "It isn't there any more. Someone may have removed it.".to_owned(),
        "CREW_ROUTINE_NOT_APPROVED" => "Check this routine and turn it on first.".to_owned(),
        "REVISION_CONFLICT" => CHANGED.to_owned(),
        "CREW_CHAT_FAILED" => "The chat didn't open. Try again.".to_owned(),
        _ if past(error) => TIME_PASSED.to_owned(),
        "VALIDATION_ERROR" if Field::of_issue(&error.message) == Field::Who => NOBODY.to_owned(),
        "CREW_ROUTINES_UNAVAILABLE" => "Routines aren't running on your computer right now.".to_owned(),
        code if error.message.is_empty() => code.to_owned(),
        _ => error.message.clone(),
    }
}

/// The host will not turn on a one-time routine whose moment is gone.
fn past(error: &WsError) -> bool {
    error.code == "VALIDATION_ERROR"
        && (routines::time_has_passed(&error.message)
            || issues(error).iter().any(|issue| issue.code == "schedule_in_past"))
}

/// An older host takes no `revision` in this request. It did nothing, and it is never asked again
/// without one: it would then act on a version nobody here has seen.
fn takes_no_revision(error: &WsError) -> bool {
    error.code == "VALIDATION_ERROR" && error.message.contains("unknown field `revision`")
}

/// The `crew_routine_run_now` payload: only the version on screen runs.
pub(super) fn run_now(id: &str, revision: i64) -> Value {
    json!({"routineId": id, "revision": revision})
}

pub(super) fn fingerprint(kind: &str, payload: &Value) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    kind.hash(&mut hasher);
    payload.to_string().hash(&mut hasher);
    hasher.finish()
}

pub(super) fn reply_routine(value: Option<Value>) -> Option<CrewRoutine> {
    serde_json::from_value(value?.get("routine")?.clone()).ok()
}

impl State {
    /// Send the dialog. What the host already has is turned on by approving the revision on
    /// screen; anything else is saved whole, against that revision.
    pub(crate) fn submit_routine(&mut self, then: Then) {
        if self.routines_locked() {
            return;
        }
        let nobody = self.crew_ui.routines.dialog.as_ref().is_some_and(|draft| who::nobody(self, draft));
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return };
        if draft.saving.is_some() || draft.looking() {
            return;
        }
        draft.error = None;
        draft.tried = false;
        // It would stop at every run. A form that changes nothing only closes.
        if nobody && !(then == Then::Close && !draft.turns_on && draft.untouched()) {
            return draft.refuse(Field::Who, NOBODY.to_owned());
        }
        // A proposal has to be approved before it can run. Trying one saves it without `enabled`:
        // it stays off, unless another device has turned it on meanwhile.
        let tries_proposal = then == Then::Try && draft.proposed;
        if let Some(id) = draft.routine.clone().filter(|_| !tries_proposal && draft.untouched()) {
            // The host begins anew when the person says yes to the price that is there now.
            let (revision, turns_on) = (draft.revision, draft.turns_on || draft.is_page() && draft.page.mends);
            if then == Then::Close && turns_on && draft.is_page() && !draft.page.unread() {
                match draft.page.ready(true) {
                    Err((Field::Page(PagePart::Look), _)) => return self.look_at_page(Some(then)),
                    Err((field, why)) => return draft.refuse(field, why),
                    Ok(()) => {}
                }
            }
            match then {
                Then::Close if turns_on => {
                    let payload = json!({"routineId": id, "revision": revision, "enabled": true});
                    self.send_draft("crew_routine_approve", payload, Act::Approve(then), then);
                }
                Then::Close => super::routine_dialog::close(self),
                Then::Try => self.try_routine(&id, revision),
            }
            return;
        }
        let act = match draft.replaces() {
            Some(old) => Act::Move { then, old: old.clone(), revision: draft.revision },
            None => Act::Save(then),
        };
        match draft.payload(then, &crate::chat_strips::user_timezone(), now_ms() as i64) {
            Ok(payload) => self.send_draft("crew_routine_save", payload, act, then),
            Err((Field::Page(PagePart::Look), _)) => self.look_at_page(Some(then)),
            Err((field @ Field::Source(Part::Look), why)) => {
                draft.waits = Some(then);
                if self.look_to_save(HOST) {
                    log::info!("[crew.routines] looking into the app before the save");
                } else if let Some(draft) = &mut self.crew_ui.routines.dialog {
                    draft.waits = None;
                    draft.refuse(field, why);
                }
            }
            Err((field, why)) => draft.refuse(field, why),
        }
    }

    /// Send a request of the dialog's. Only its own answer settles the dialog.
    fn send_draft(&mut self, kind: &'static str, payload: Value, act: Act, then: Then) {
        let print = self.routine_command(kind, payload, act);
        if let Some(draft) = &mut self.crew_ui.routines.dialog {
            draft.saving = Some(then);
            draft.unanswered = false;
            draft.sent = print;
        }
    }

    /// Run the dialog's routine once; it says so when the host has started it.
    fn try_routine(&mut self, id: &str, revision: i64) {
        self.send_draft("crew_routine_run_now", run_now(id, revision), Act::RunNow(id.to_owned()), Then::Try);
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

    /// The panel's "If your computer is asleep", saved with the rest of the routine as it is.
    /// Whether it is on is left out, so the host keeps it.
    pub(crate) fn set_routine_missed(&mut self, id: &str, missed: Missed) {
        let Some(routine) = self.crew_ui.routines.list.get(id) else { return };
        if self.routines_locked() || routine.missed == missed || self.crew_ui.routines.setting(id) {
            return;
        }
        let (field, owner) = routine.whose.on_wire();
        let mut payload = json!({
            "routineId": routine.id,
            "baseRevision": routine.revision,
            "name": routine.name,
            "message": routine.message,
            "when": routine.when,
            "missed": missed.wire(),
        });
        payload[field] = json!(owner);
        if let Some(answers) = &routine.answers {
            payload["answers"] = json!(answers);
        }
        self.crew_ui.routines.setting.insert(id.to_owned());
        self.routine_command("crew_routine_save", payload, Act::Missed(id.to_owned()));
    }

    /// "Run now", from a row's menu or the panel: the version this device lists.
    pub(crate) fn run_routine(&mut self, id: &str) {
        self.crew_ui.routines.menu = None;
        if let Some(revision) = self.crew_ui.routines.list.get(id).map(|r| r.revision) {
            self.run_revision(id, revision);
        }
    }

    fn run_revision(&mut self, id: &str, revision: i64) {
        if !self.routines_locked() {
            self.routine_command("crew_routine_run_now", run_now(id, revision), Act::RunNow(id.to_owned()));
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

    /// "No thanks", to the suggestion on screen. Only the version shown goes: one that somebody
    /// turned on meanwhile stays, and so does a newer one of the teammate.
    pub(crate) fn decline_routine(&mut self) {
        let open = self.crew_ui.routines.dialog.as_ref();
        let open = open.filter(|draft| draft.waits_for_an_answer() && draft.saving.is_none() && !draft.looking());
        let Some((id, revision)) = open.and_then(|draft| Some((draft.routine.clone()?, draft.revision))) else { return };
        if self.routines_locked() {
            return;
        }
        super::routine_dialog::close(self);
        let payload = json!({"routineId": id, "revision": revision});
        self.routine_command("crew_routine_delete", payload, Act::Decline(id));
    }

    /// The suggestion is still there: say why. Its card and its row still have the way to it.
    fn no_refused(&mut self, error: &WsError) {
        if error.code == "REVISION_CONFLICT" {
            self.toast_error("The suggestion just changed", "Check it again before you answer.");
            return self.read_routines();
        }
        let why = if takes_no_revision(error) { older_words(self, "say no from here") } else { words(error) };
        self.toast_error("The suggestion is still there", &why);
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
        // A look at the failures changes nothing the user has to check on.
        if kind != "crew_routine_seen" {
            ui.commands.insert(print, (id.clone(), now));
        }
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
            Act::PageTry => return self.page_tried(tag, result),
            Act::PageLook(id) => return self.page_looked(&id, tag, result),
            Act::Told { group, run } => return self.group_run_read(&group, &run, result),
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
            Act::Move { then, old, revision } => {
                let saved = result.is_ok();
                self.routine_saved(then, tag, result);
                if saved {
                    self.drop_replaced(old, revision, false);
                }
            }
            Act::Enable(id) => {
                self.crew_ui.routines.switching.remove(&id);
                if let Some(problem) = result.as_ref().err().and_then(problem_of) {
                    return self.page_not_on(&id, problem);
                }
                let opened = matches!(&result, Err(e) if past(e)) && self.pick_new_time(&id);
                if !opened {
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
            Act::RunNow(id) => self.routine_started(&id, tag, result),
            Act::Stop => {
                // A run that had already ended sends no frame of its own.
                self.crew_ui.routines.runs_changed();
                self.routine_settled("Could not stop it", result);
            }
            Act::Delete(id) => match result {
                Ok(_) => self.routine_deleted(&id),
                Err(e) => self.toast_error("Could not delete the routine", &words(&e)),
            },
            Act::Decline(id) => match result {
                Err(e) if e.code != "not_found" => self.no_refused(&e),
                _ => {
                    self.crew_ui.routines.suggested.said_no(&id);
                    self.routine_deleted(&id);
                }
            },
            Act::Replace { id, revision, again } => match result {
                // It may have reached the host: the next list says whether to send it again.
                Err(e) if e.code == CLOSED && !again => self.crew_ui.routines.unanswered.push((id, revision)),
                Err(e) if e.code != "not_found" => self.replaced_stays(&id, &e),
                _ => self.routine_deleted(&id),
            },
            Act::Ask { by, whose } => self.asked(&by, whose, tag, result),
            Act::List | Act::Refresh | Act::Runs(_) | Act::Told { .. } | Act::PageTry | Act::PageLook(_) => {}
        }
    }

    fn routine_deleted(&mut self, id: &str) {
        let ui = &mut self.crew_ui.routines;
        ui.list.remove(id);
        if ui.panel.as_deref() == Some(id) {
            ui.panel = None;
        }
    }

    /// Delete the proposal `old`, whose copy somebody else now has. Another device may have
    /// approved it since. Then it is no proposal to replace but a routine somebody wants, so both
    /// stay.
    pub(super) fn drop_replaced(&mut self, old: String, revision: i64, again: bool) {
        let Some(stored) = self.crew_ui.routines.list.get(&old) else { return };
        if stored.proposed {
            let payload = json!({"routineId": old, "revision": revision});
            self.routine_command("crew_routine_delete", payload, Act::Replace { id: old, revision, again });
            return;
        }
        log::info!("[crew.routines] the replaced proposal was approved elsewhere; keeping it");
        let words = format!("{} was approved elsewhere, so the old one stays too", stored.name);
        self.toasts.push(self.now, ToastKind::Info, words, None);
    }

    /// The proposal another member's copy took the place of is still there: say why, and leave it
    /// to the user.
    fn replaced_stays(&mut self, id: &str, error: &WsError) {
        let name = self.crew_ui.routines.list.get(id).map_or("The proposal", |r| r.name.as_str());
        let why = if takes_no_revision(error) {
            format!("{name} is there twice. {}", older_words(self, "take the first one away"))
        } else if error.code == "REVISION_CONFLICT" {
            format!("{name} just changed, so the first one stays too. Check it before you remove it.")
        } else if error.code == CLOSED {
            format!("The connection dropped twice, so {name} may still be there twice.")
        } else {
            words(error)
        };
        log::info!("[crew.routines] the replaced proposal stays: {}", error.code);
        self.toasts.push(self.now, ToastKind::Info, "Remove the old one yourself", Some(why.as_str()));
        if error.code == "REVISION_CONFLICT" {
            self.read_routines();
        }
    }

    /// The host started a run, or refused to. The dialog that asked for it says which. A routine
    /// that changed since it was on screen did not run: its newest version is shown instead.
    fn routine_started(&mut self, id: &str, tag: u64, result: Result<Option<Value>, WsError>) {
        let conflict = matches!(&result, Err(e) if e.code == "REVISION_CONFLICT");
        let why = result.err().map(|e| if takes_no_revision(&e) { older_words(self, "run a routine from here") } else { words(&e) });
        let ui = &mut self.crew_ui.routines;
        if why.is_none() {
            ui.runs_changed();
        }
        if let Some(draft) = ui.dialog_of(tag) {
            draft.saving = None;
            match why {
                None => draft.tried = true,
                Some(_) if conflict => draft.stale(),
                Some(why) => draft.error = Some((Field::Form, format!("It didn't start. {why}"))),
            }
            ui.follow_dialog();
        } else if let Some(why) = why {
            self.toast_error("Could not run it now", &why);
            if conflict {
                self.show_changed(id);
            }
        }
        if conflict {
            self.read_routines();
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

    /// The list came after a link had taken the answer to a save with it. A new routine that is in
    /// it was saved: its form goes, so nobody saves it twice.
    pub(super) fn drop_landed_routines(&mut self) {
        let ui = &mut self.crew_ui.routines;
        let landed = |draft: &Draft| {
            ui.list.all().iter().find(|routine| draft.landed_as(routine)).map(|r| (draft.sent, r.clone()))
        };
        let mut saved: Vec<(u64, CrewRoutine)> = ui.parked.iter().filter_map(landed).collect();
        ui.parked.retain(|draft| !saved.iter().any(|(sent, _)| *sent == draft.sent));
        let open = ui.dialog.as_ref().and_then(landed);
        if open.is_some() {
            super::routine_dialog::close(self);
        }
        saved.extend(open);
        for (sent, routine) in saved {
            log::info!("[crew.routines] an unanswered save is in the list; dropping its form");
            // The same routine again, made later, is a new one.
            self.crew_ui.routines.commands.remove(&sent);
            self.told_saved(&routine);
        }
    }

    fn told_saved(&mut self, routine: &CrewRoutine) {
        let how = if routine.enabled { "is on" } else { "is saved" };
        self.toasts.push(self.now, ToastKind::Success, format!("{} {how}", routine.name), None);
    }

    fn routine_saved(&mut self, then: Then, tag: u64, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => {
                let routine = reply_routine(value);
                let ui = &mut self.crew_ui.routines;
                if let Some(routine) = &routine {
                    ui.list.upsert(routine.clone());
                }
                ui.parked.retain(|draft| !draft.waits_for(tag));
                // The dialog may be closed, or open on another routine, by the time this lands.
                let mine = ui.dialog_of(tag).is_some();
                match (then, routine) {
                    (Then::Close, _) if mine => super::routine_dialog::close(self),
                    (Then::Close, Some(routine)) => self.told_saved(&routine),
                    (Then::Close, None) => {}
                    (Then::Try, Some(routine)) if mine => {
                        if let Some(draft) = &mut ui.dialog {
                            draft.saved(&routine);
                        }
                        self.try_routine(&routine.id, routine.revision);
                    }
                    (Then::Try, Some(routine)) => self.run_revision(&routine.id, routine.revision),
                    (Then::Try, None) => {
                        if let Some(draft) = ui.dialog_of(tag) {
                            draft.saving = None;
                        }
                    }
                }
            }
            Err(e) => {
                let conflict = e.code == "REVISION_CONFLICT";
                // The link took the answer with it, so nobody here knows whether it is saved.
                let unanswered = e.code == CLOSED;
                let why = if unanswered { MAY_BE_SAVED.to_owned() } else { words(&e) };
                let ui = &mut self.crew_ui.routines;
                let Some(draft) = ui.dialog_of(tag) else {
                    let aside = ui.parked.iter_mut().find(|draft| draft.waits_for(tag));
                    let title = match aside {
                        Some(draft) => {
                            draft.saving = None;
                            draft.unanswered = unanswered;
                            if unanswered {
                                "What you wrote is kept"
                            } else {
                                "The routine isn't saved. What you wrote is kept"
                            }
                        }
                        None if unanswered => "Check your routines",
                        None => "Could not save the routine",
                    };
                    return self.toast_error(title, &why);
                };
                draft.saving = None;
                draft.unanswered = unanswered;
                if conflict {
                    draft.stale();
                } else if e.code == "not_found" && draft.routine.is_some() && draft.replaces().is_none() {
                    draft.start_over();
                } else if past(&e) {
                    draft.when_open = true;
                    draft.error = Some((Field::When, words(&e)));
                } else if let Some(problem) = problem_of(&e).filter(|_| draft.is_page()) {
                    // Where the page is and which prices there are is asked for again, to say yes to.
                    if looks_again(problem) && then == Then::Close {
                        self.look_at_page(Some(then));
                    } else {
                        draft.page_refused(problem);
                    }
                } else if e.code == "VALIDATION_ERROR" {
                    let event = draft.is_app().then_some(&draft.event);
                    let reason = issues(&e).iter().find_map(|issue| Field::of_reason(issue, event));
                    let (field, why) = reason.unwrap_or_else(|| (Field::of_issue(&e.message), e.message.clone()));
                    draft.refuse(field, why);
                } else {
                    draft.error = Some((Field::Form, why));
                }
                // A frame that came while this was on the wire waited for its answer.
                self.crew_ui.routines.follow_dialog();
                if conflict {
                    self.read_routines();
                }
            }
        }
    }
}
