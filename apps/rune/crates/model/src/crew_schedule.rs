//! The Schedule page's week: first the routines that run every day, one row each, then what else
//! runs on each of the next days, with what already ran today in the place of its slot. Local
//! midnights and pauses come from the caller.

use std::collections::BTreeMap;

use crate::automations::Schedule;
use crate::crew_routine_when::{Repeat, When};
use crate::crew_routines::{CrewRoutine, RoutineRun, Routines, RunStatus, Whose};

const HOUR: i64 = 3_600_000;
const DAY: u64 = 24 * 3_600_000;
/// The host lists slots this many days ahead.
const DAYS_AHEAD: usize = 7;
/// The host lists this many slots of one routine at most.
const LISTED: usize = 20;
/// A routine with more rows than this in one day reads as one row.
const MANY: usize = 4;

/// How a row of the week stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Went<'a> {
    /// Still to come.
    Later,
    /// Still to come, but its member, its group or the whole crew is paused then.
    Held,
    Run(&'a RoutineRun),
    /// A clock routine with many slots this day.
    Often { done: usize, held: bool },
    /// Started by something arriving, at any time of the day.
    AllDay { done: usize, held: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot<'a> {
    pub at: i64,
    pub routine: &'a str,
    pub whose: &'a Whose,
    pub name: &'a str,
    pub went: Went<'a>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day<'a> {
    /// Its local midnight.
    pub start: i64,
    pub slots: Vec<Slot<'a>>,
}

/// A routine that runs every day, as the one row it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daily<'a> {
    pub routine: &'a CrewRoutine,
    /// Its next slot, without one that ran already.
    pub next: Option<i64>,
    /// Its member, its group or the whole crew is paused at that slot.
    pub held: bool,
    /// More than one slot in a day.
    pub often: bool,
    /// Today's newest run.
    pub last: Option<&'a RoutineRun>,
    /// How many of today's runs started, and how many of those failed.
    pub ran: usize,
    pub failed: usize,
}

/// The routines that are on and run on every day of the week: once a day first, by the time of
/// day, then those that run more often.
#[must_use]
pub fn daily<'a>(
    routines: &'a Routines,
    runs: &'a [RoutineRun],
    now: i64,
    day_start: impl Fn(i64) -> i64,
    held: impl Fn(&CrewRoutine, i64) -> bool,
) -> Vec<Daily<'a>> {
    let today = day_start(now);
    let end = day_start(today + 36 * HOUR);
    let row = |routine: &'a CrewRoutine| {
        let ahead = |at: &i64| *at > now && !ran_at(runs, &routine.id, *at);
        let slots: Vec<i64> = routine.upcoming.iter().copied().filter(ahead).collect();
        let next = slots.iter().copied().min();
        let of_today = |run: &&RoutineRun| run.routine_id == routine.id && (today..end).contains(&shown_at(run, today));
        let mine: Vec<&'a RoutineRun> = runs.iter().filter(of_today).collect();
        Daily {
            routine,
            next,
            held: next.is_some_and(|at| held(routine, at)),
            // Two slots of one time of day are 23 to 25 hours apart.
            often: next.is_some_and(|first| slots.iter().any(|at| *at > first && *at - first < 20 * HOUR)),
            last: mine.iter().copied().max_by_key(|run| run.started_at),
            ran: mine.iter().filter(|run| run.status != RunStatus::Skipped).count(),
            failed: mine.iter().filter(|run| run.status == RunStatus::Failed).count(),
        }
    };
    let mut out: Vec<Daily<'a>> = routines.all().iter().filter(|r| every_day(r)).map(row).collect();
    let time = |d: &Daily| d.next.or(d.last.map(|run| run.scheduled_for)).map_or(i64::MAX, |at| at - day_start(at));
    out.sort_by(|a, b| {
        a.often.cmp(&b.often).then(time(a).cmp(&time(b))).then_with(|| a.routine.name.cmp(&b.routine.name))
    });
    out
}

/// It is on, and its clock starts it on each day of the week.
fn every_day(routine: &CrewRoutine) -> bool {
    if !is_on(routine) || routine.is_event() {
        return false;
    }
    match serde_json::from_value::<Schedule>(routine.when.clone()) {
        Ok(Schedule::Every { every_ms, .. }) => (1..=DAY).contains(&every_ms),
        Ok(Schedule::Cron { expr, .. }) => {
            let days: Vec<&str> = expr.split_whitespace().skip(2).collect();
            days == ["*"; 3] || When::parse(&routine.when).repeat == Repeat::Day
        }
        _ => false,
    }
}

fn ran_at(runs: &[RoutineRun], routine: &str, at: i64) -> bool {
    runs.iter().any(|run| run.routine_id == routine && run.scheduled_for == at)
}

/// Today and the seven days after it, without the empty ones and without what [`daily`] lists.
/// `day_start` answers the local midnight before a moment.
#[must_use]
pub fn week<'a>(
    routines: &'a Routines,
    runs: &'a [RoutineRun],
    now: i64,
    day_start: impl Fn(i64) -> i64,
    held: impl Fn(&CrewRoutine, i64) -> bool,
) -> Vec<Day<'a>> {
    let shown_once: Vec<&str> = routines.all().iter().filter(|r| every_day(r)).map(|r| r.id.as_str()).collect();
    let is_daily = |id: &str| shown_once.contains(&id);
    let mut start = day_start(now);
    let mut out = Vec::new();
    for ahead in 0..=DAYS_AHEAD {
        // A day is 23 to 25 hours long, so 36 hours on is always inside the next one.
        let end = day_start(start + 36 * HOUR);
        let mut slots: Vec<Slot<'a>> = Vec::new();
        for routine in routines.all().iter().filter(|r| is_on(r) && !r.is_event() && !is_daily(&r.id)) {
            for at in routine.upcoming.iter().copied().filter(|at| (start..end).contains(at) && *at > now) {
                if !ran_at(runs, &routine.id, at) {
                    let went = if held(routine, at) { Went::Held } else { Went::Later };
                    slots.push(slot(routine, at, went));
                }
            }
        }
        if ahead == 0 {
            let ran = runs.iter().filter(|run| !is_daily(&run.routine_id) && (start..end).contains(&shown_at(run, start)));
            slots.extend(ran.map(|run| Slot {
                at: shown_at(run, start),
                routine: &run.routine_id,
                whose: &run.whose,
                name: routines.get(&run.routine_id).map_or(run.routine_name.as_str(), |r| r.name.as_str()),
                went: Went::Run(run),
            }));
        }
        let events: Vec<&'a CrewRoutine> =
            routines.all().iter().filter(|r| ahead == 0 && is_on(r) && r.is_event()).collect();
        fold(&mut slots, &events, now, &held);
        slots.sort_by(|a, b| {
            all_day(a).cmp(&all_day(b)).then(a.at.cmp(&b.at)).then_with(|| a.name.cmp(b.name))
        });
        if !slots.is_empty() {
            out.push(Day { start, slots });
        }
        start = end;
    }
    out
}

/// What a pause of the whole crew would skip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skips {
    pub times: usize,
    /// The host's list ends before the pause does, so there may be more.
    pub least: bool,
}

/// How often a routine would start by the clock from `now` until `until`, without those that are
/// `held` anyway. None when nobody can say that nothing would: something can still arrive, or the
/// list ends early.
#[must_use]
pub fn skips(routines: &Routines, now: i64, until: i64, held: impl Fn(&CrewRoutine, i64) -> bool) -> Option<Skips> {
    let on: Vec<&CrewRoutine> = routines.all().iter().filter(|r| is_on(r) && !held(r, now)).collect();
    let clocks: Vec<&CrewRoutine> = on.iter().copied().filter(|r| !r.is_event()).collect();
    let slots = |r: &CrewRoutine| r.upcoming.iter().filter(|at| **at > now && **at < until && !held(r, **at)).count();
    let ends_early = |r: &CrewRoutine| r.upcoming.len() >= LISTED && r.upcoming.iter().all(|at| *at < until);
    let beyond_the_list = until - now > DAYS_AHEAD as i64 * 24 * HOUR;
    let out = Skips {
        times: clocks.iter().map(|r| slots(r)).sum(),
        least: clocks.iter().any(|r| beyond_the_list || ends_early(r)),
    };
    let nothing_for_sure = !out.least && !on.iter().any(|r| r.is_event());
    (out.times > 0 || nothing_for_sure).then_some(out)
}

/// It starts by itself: approved and switched on.
fn is_on(routine: &CrewRoutine) -> bool {
    routine.enabled && !routine.proposed
}

fn slot<'a>(routine: &'a CrewRoutine, at: i64, went: Went<'a>) -> Slot<'a> {
    Slot { at, routine: &routine.id, whose: &routine.whose, name: &routine.name, went }
}

/// A run stands at its slot. One that caught up on an earlier day's slot stands where it began.
fn shown_at(run: &RoutineRun, midnight: i64) -> i64 {
    if run.scheduled_for >= midnight { run.scheduled_for } else { run.started_at }
}

fn all_day(slot: &Slot) -> bool {
    matches!(slot.went, Went::AllDay { .. })
}

/// Nothing about it needs a row of its own.
fn plain(slot: &Slot) -> bool {
    use RunStatus::{Cancelled, Failed, Running};
    !matches!(slot.went, Went::Run(run) if matches!(run.status, Failed | Running | Cancelled))
}

/// Join the rows of a routine that has many into one, and every event routine's into its
/// "All day". A run that failed, was stopped or is still going keeps its own row, so none of those
/// is only a count. Beside such a row an "All day" that has nothing to count would be the routine a
/// second time, with "Nothing yet" next to "Failed".
fn fold<'a>(slots: &mut Vec<Slot<'a>>, events: &[&'a CrewRoutine], now: i64, held: &impl Fn(&CrewRoutine, i64) -> bool) {
    let mut rows: BTreeMap<&'a str, Vec<Slot<'a>>> = BTreeMap::new();
    for s in slots.iter().filter(|s| plain(s)) {
        rows.entry(s.routine).or_default().push(*s);
    }
    let is_event = |id: &str| events.iter().any(|r| r.id == id);
    rows.retain(|id, rows| is_event(id) || rows.len() > MANY);
    slots.retain(|s| !(plain(s) && rows.contains_key(s.routine)));
    for routine in events.iter().copied() {
        // The host's own count is whole; the runs listed here may not be.
        let done = match routine.events_today {
            Some(times) => usize::try_from(times).unwrap_or(usize::MAX),
            None => rows.get(routine.id.as_str()).map_or(0, |rows| ran(rows)),
        };
        let held = held(routine, now);
        if done > 0 || held || !slots.iter().any(|s| s.routine == routine.id) {
            slots.push(slot(routine, now, Went::AllDay { done, held }));
        }
    }
    for (_, rows) in rows.iter().filter(|(id, _)| !is_event(id)) {
        let ahead = rows.iter().filter(|s| matches!(s.went, Went::Later | Went::Held)).min_by_key(|s| s.at);
        // The next one, else the last.
        let Some(at) = ahead.or_else(|| rows.iter().max_by_key(|s| s.at)) else { continue };
        let held = !rows.iter().any(|s| s.went == Went::Later) && at.went == Went::Held;
        slots.push(Slot { went: Went::Often { done: ran(rows), held }, ..*at });
    }
}

fn ran(rows: &[Slot]) -> usize {
    rows.iter().filter(|s| matches!(s.went, Went::Run(run) if run.status != RunStatus::Skipped)).count()
}

/// The routines a person switched off, for the group at the end.
#[must_use]
pub fn paused(routines: &Routines, now: i64) -> Vec<&CrewRoutine> {
    routines.all().iter().filter(|r| !r.enabled && !r.proposed && !r.ended(now)).collect()
}

/// The routines that turned themselves off, for the last group of the week. A one-time routine that
/// ran is not among them.
#[must_use]
pub fn over(routines: &Routines) -> Vec<&CrewRoutine> {
    routines.all().iter().filter(|r| r.is_over()).collect()
}

/// What members set up and nobody has checked.
#[must_use]
pub fn proposals(routines: &Routines) -> Vec<&CrewRoutine> {
    routines.all().iter().filter(|r| r.proposed).collect()
}

/// "8 routines · 1 paused · 1 failed yesterday". Nothing waiting for a check counts, nor a
/// one-time routine that is over. `midnight` is today's, `yesterday` the one before. With `cut` the
/// host may have left out some of yesterday's runs.
#[must_use]
pub fn summary(routines: &Routines, runs: &[RoutineRun], now: i64, midnight: i64, yesterday: i64, cut: bool) -> String {
    let count = routines.all().iter().filter(|r| !r.proposed && !r.ended(now)).count();
    let paused = paused(routines, now).len();
    let failed = runs
        .iter()
        .filter(|run| run.status == RunStatus::Failed && (yesterday..midnight).contains(&run.at()))
        .count();
    let mut out = if count == 1 { "1 routine".to_owned() } else { format!("{count} routines") };
    if paused > 0 {
        out.push_str(&format!(" · {paused} paused"));
    }
    if failed > 0 {
        let least = if cut { "at least " } else { "" };
        out.push_str(&format!(" · {least}{failed} failed yesterday"));
    }
    out
}

#[cfg(test)]
#[path = "crew_schedule_tests.rs"]
mod tests;
