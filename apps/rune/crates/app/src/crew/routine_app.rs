//! What an event routine's row and panel say of the app or the page it looks at: how often something
//! arrived today or how the page stands, and why that fails, with the button that puts it right.

use model::crew_room_words::name_list;
use model::crew_routine_page::{looks_again, remedy};
use model::crew_routines::{CrewRoutine, LastRun, Remedy, RoutineRun, RunStatus, Status};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::CrewPageProblem;
use ui::type_::sans;
use ui::{Button, ButtonVariant};

use super::form_rows::small_button;
use super::routine_panel;
use super::routines::RunsOf;
use super::routines::whose::{self, Owner};
use crate::State;

#[path = "routine_watch.rs"]
pub(in crate::crew) mod watch;

/// Said while the failed check is in none of the runs read here.
const NO_REASON: &str = "Couldn't check its app";

/// The button of a run that failed over its app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    /// The app, where it can be signed in to again.
    App { member: String, app: Option<String>, server: Option<String> },
    Edit(String),
    /// Its form, with a look at its page: where it is now, or which prices there are.
    Look(String, CrewPageProblem),
}

impl Fix {
    /// None when nothing here helps, and for an edit of a routine that is gone or that this device
    /// can't change.
    pub(super) fn of(s: &State, run: &RoutineRun) -> Option<Fix> {
        let routine = s.crew_ui.routines.list.get(&run.routine_id);
        if run.stop_reason.as_deref() == Some("nobody_answers") {
            return routine.and_then(|routine| Fix::pick(s, routine));
        }
        if let Some(problem) = run.page_problem() {
            return routine.and_then(|routine| Fix::page(s, routine, problem));
        }
        let problem = run.app_problem()?;
        match problem.remedy() {
            Remedy::SignIn => Some(Fix::App {
                member: run.whose.member()?.to_owned(),
                app: problem.app.map(str::to_owned),
                server: routine.and_then(|r| r.app_id()).map(str::to_owned),
            }),
            Remedy::Edit => routine.filter(|_| !s.routines_locked()).map(|r| Fix::Edit(r.id.clone())),
            Remedy::Wait => None,
        }
    }

    /// The way to another address, limit or price of its page, where one helps.
    fn page(s: &State, routine: &CrewRoutine, problem: CrewPageProblem) -> Option<Fix> {
        let helps = remedy(problem) == Remedy::Edit && !s.routines_locked();
        let id = || routine.id.clone();
        helps.then(|| if looks_again(problem) { Fix::Look(id(), problem) } else { Fix::Edit(id()) })
    }

    /// The way to pick who answers in the group of `routine`, when nobody does.
    fn pick(s: &State, routine: &CrewRoutine) -> Option<Fix> {
        (!s.routines_locked() && whose::nobody(s, routine)).then(|| Fix::Edit(routine.id.clone()))
    }

    /// The words of its button. An app is put right in the Crew workspace.
    pub(super) fn words(&self, s: &State) -> String {
        match self {
            Fix::App { .. } => s.app_words("Fix"),
            Fix::Edit(_) => "Edit".to_owned(),
            Fix::Look(_, CrewPageProblem::Moved) => "See where".to_owned(),
            Fix::Look(..) => "Pick again".to_owned(),
        }
    }

    pub(super) fn run(&self, s: &mut State) {
        match self {
            Fix::App { member, app, server } => s.fix_routine_app(member, app.as_deref(), server.as_deref()),
            Fix::Edit(id) => s.edit_routine(id),
            Fix::Look(id, _) => {
                s.look_from_form(id);
            }
        }
    }
}

/// The sentence that follows what else an app's going ends: the routines that check it. Not read
/// yet, they are not named and not denied.
pub(super) fn stops_without(s: &State, app: &str) -> String {
    let list = &s.crew_ui.routines.list;
    match list.status {
        Status::Ready => {}
        Status::Unsupported => return String::new(),
        Status::Loading | Status::Error(_) => return " A routine that looks into it can't run without it.".to_owned(),
    }
    let mut names: Vec<&str> = Vec::new();
    for routine in list.all().iter().filter(|r| !r.proposed && r.app_id() == Some(app)) {
        if !names.contains(&routine.name.as_str()) {
            names.push(&routine.name);
        }
    }
    let verb = match names.as_slice() {
        [] => return String::new(),
        [_] => "looks",
        _ => "look",
    };
    let more = names.len().saturating_sub(3);
    let mut said: Vec<String> = names.iter().take(3).map(|name| format!("“{name}”")).collect();
    if more > 0 {
        said.push(format!("{more} more"));
    }
    let said: Vec<&str> = said.iter().map(String::as_str).collect();
    format!(" {} {verb} into it and can't run without it.", name_list(&said))
}

impl State {
    /// Opens the app a routine could not check. The routine may read another app since, so the name
    /// in the reason goes before the routine's own.
    pub(crate) fn fix_routine_app(&mut self, member: &str, app: Option<&str>, server: Option<&str>) {
        routine_panel::close(self);
        self.open_member_app(member, app, server);
    }

    /// Where others ran more often, the run a routine's row needs is not among the ones `of` lists.
    /// Once those are read, read the routine's own, for the ones that are `shown` with it.
    pub(super) fn read_reasons(&mut self, shown: impl Fn(&CrewRoutine) -> bool, of: &RunsOf) -> bool {
        let ui = &self.crew_ui.routines;
        let Some(runs) = ui.runs(of).filter(|runs| runs.current()) else { return false };
        let missing: Vec<String> = ui
            .list
            .all()
            .iter()
            .filter(|r| shown(r) && needs_run(r))
            .filter(|r| !runs.rows.iter().any(|run| explains(r, run)))
            .map(|r| r.id.clone())
            .collect();
        missing.into_iter().fold(false, |changed, id| self.read_runs(RunsOf::Routine(id)) || changed)
    }
}

/// How often something arrived for it today, while it is on and the host counts.
fn counted(routine: &CrewRoutine) -> Option<u32> {
    routine.events_today.filter(|_| routine.enabled && !routine.proposed)
}

/// Its row says how it stands, and not only how its last run went.
fn says_more(routine: &CrewRoutine) -> bool {
    let on = routine.enabled && !routine.proposed;
    counted(routine).is_some() || on && routine.is_page()
}

fn last_failed(routine: &CrewRoutine) -> Option<&LastRun> {
    routine.last_run.as_ref().filter(|run| run.status == RunStatus::Failed)
}

/// Whether its row needs one of its runs: to say why its app checks fail, or whether the last run
/// failed over its app or over something else.
pub(super) fn needs_run(routine: &CrewRoutine) -> bool {
    // A page says itself why it cannot be read.
    routine.is_failing() && !routine.is_page() || says_more(routine) && last_failed(routine).is_some()
}

/// Whether `run` is the one that row needs.
fn explains(routine: &CrewRoutine, run: &RoutineRun) -> bool {
    run.routine_id == routine.id
        && if routine.is_failing() && !routine.is_page() {
            run.app_problem().is_some()
        } else {
            last_failed(routine).is_some_and(|last| last.run_id == run.run_id)
        }
}

fn times_today(n: u32) -> String {
    match n {
        0 => "Not yet today".to_owned(),
        1 => "once today".to_owned(),
        n => format!("{n} times today"),
    }
}

/// How it stands, as its row shows it: how often an app started it today, or how its page is. A look
/// that failed has its own line, so only a run that failed for another reason keeps this away.
pub(super) fn stands_now(s: &State, routine: &CrewRoutine) -> Option<String> {
    let said = match counted(routine) {
        _ if routine.is_page() => watch::stood(routine).filter(|_| says_more(routine))?,
        times => times_today(times?),
    };
    let told = last_failed(routine).is_none_or(|last| {
        routine.is_failing()
            || runs_of(s, routine).any(|run| run.run_id == last.run_id && looked_in_vain(run))
    });
    told.then_some(said)
}

/// Every run of it that was read, for any page.
fn runs_of<'a>(s: &'a State, routine: &'a CrewRoutine) -> impl Iterator<Item = &'a RoutineRun> {
    let own = routine.whose.member().map(|id| RunsOf::Member(id.to_owned()));
    [Some(RunsOf::Routine(routine.id.clone())), own, Some(RunsOf::Week)]
        .into_iter()
        .flatten()
        .filter_map(move |of| s.crew_ui.routines.runs(&of))
        .flat_map(|runs| &runs.rows)
        .filter(move |run| run.routine_id == routine.id)
}

/// It failed over its app or its page, and not over what the teammate did.
fn looked_in_vain(run: &RoutineRun) -> bool {
    run.app_problem().is_some() || run.page_problem().is_some()
}

/// The host records only the first failed check in a row, so the newest one is the reason.
fn failed_check<'a>(s: &'a State, routine: &'a CrewRoutine) -> Option<&'a RoutineRun> {
    runs_of(s, routine).filter(|run| looked_in_vain(run)).max_by_key(|run| run.started_at)
}

/// What puts right that it does nothing: a teammate who answers in its group, its app or its page.
fn fix(s: &State, routine: &CrewRoutine) -> Option<Fix> {
    if routine.is_page() {
        return routine.page_problem().filter(|_| routine.is_failing()).and_then(|problem| Fix::page(s, routine, problem));
    }
    Fix::pick(s, routine).or_else(|| failed_check(s, routine).filter(|_| routine.is_failing()).and_then(|run| Fix::of(s, run)))
}

/// Whether the line about what is wrong has an Edit, so that its panel needs no second one.
pub(super) fn offers_edit(s: &State, routine: &CrewRoutine) -> bool {
    matches!(fix(s, routine), Some(Fix::Edit(_)))
}

/// Whether the row of its routine already says how `run` went.
pub(super) fn told_by_row(s: &State, run: &RoutineRun) -> bool {
    let Some(routine) = s.crew_ui.routines.list.get(&run.routine_id).filter(|_| run.status == RunStatus::Failed) else {
        return false;
    };
    if routine.is_failing() {
        return failed_check(s, routine).is_some_and(|told| told.run_id == run.run_id);
    }
    // A routine that is off says that it is paused, and an app's count comes before a failure.
    let speaks = routine.enabled || routine.ended(crate::ids::now_ms() as i64);
    speaks && stands_now(s, routine).is_none() && last_failed(routine).is_some_and(|last| last.run_id == run.run_id)
}

/// Why its app checks fail, or that nobody answers in its group, as the line over its buttons says it.
/// `name` is the teammate's or the group's.
pub(super) fn failing_reason(s: &State, name: &str, routine: &CrewRoutine) -> Option<String> {
    if whose::nobody(s, routine) {
        return Some(format!("Nobody answers in {name}"));
    }
    if routine.is_page() {
        return routine.is_failing().then(|| watch::reason(routine));
    }
    let problem = || failed_check(s, routine).and_then(RoutineRun::app_problem);
    routine.is_failing().then(|| problem().map_or_else(|| NO_REASON.to_owned(), |problem| problem.words(name)))
}

/// [`failing_reason`] as a line, its mark beside the first line of the words.
pub(super) fn failing_words<'a>(
    s: &State,
    t: &'static Tokens,
    whose: impl Into<Owner<'a>>,
    routine: &CrewRoutine,
    key: &str,
    phone: bool,
) -> Option<El> {
    let words = failing_reason(s, whose.into().name(), routine)?;
    let c = &t.colors;
    let font = sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 });
    let lines = watch::reason_lines(routine).into_iter().enumerate().map(|(n, line)| {
        text(line).key(format!("{key}-price-{n}")).font(font).color(c.foreground).wrap()
    });
    Some(
        row()
            .key(key.to_owned())
            .role("status")
            .w_full()
            .gap(6.0)
            .items_start()
            .child(icon(&i::ALERT_TRIANGLE, 14.0).color(c.warning).mt(if phone { 3.0 } else { 1.0 }).a11y_hidden())
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(words)
                            .key(format!("{key}-why"))
                            .font(font)
                            .color(c.muted_foreground)
                            .wrap()
                            .max_lines(if phone { 5 } else { 3 }),
                    )
                    .children(lines),
            ),
    )
}

/// The button that puts right what [`failing_reason`] says. None where nothing here helps.
pub(super) fn failing_fix(s: &State, t: &'static Tokens, routine: &CrewRoutine, key: &str, phone: bool) -> Option<El> {
    let fix = fix(s, routine)?;
    let words = fix.words(s);
    let button = small_button(t, Button::new(words.clone()).variant(ButtonVariant::Secondary), phone);
    Some(
        button
            .label(format!("{words}: {}", routine.name))
            .key(format!("{key}-fix"))
            .on_press(move |s: &mut State| fix.run(s)),
    )
}

/// Why its app checks fail, and at the right edge the button for it.
pub(super) fn failing_line<'a>(
    s: &State,
    t: &'static Tokens,
    whose: impl Into<Owner<'a>>,
    routine: &CrewRoutine,
    key: &str,
    phone: bool,
) -> Option<El> {
    let why = failing_words(s, t, whose, routine, key, phone)?;
    // The words of the page beside each price need the whole width of a phone.
    if phone && !watch::reason_lines(routine).is_empty() {
        let fix = failing_fix(s, t, routine, key, phone).map(|fix| row().w_full().child(fix));
        return Some(col().w_full().gap(8.0).child(why).children(fix));
    }
    Some(row().w_full().gap(6.0).items_center().child(why.grow(1.0).min_w(0.0)).children(failing_fix(s, t, routine, key, phone)))
}
