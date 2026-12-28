//! "Every day" on the Schedule page: a routine that runs daily is one row, with its next time and
//! how today went, and not the same line under each of the week's days.

use model::crew_routine_when::When;
use model::crew_routines::{RUNS_LISTED, RunStatus};
use model::crew_schedule::Daily;
use rune::El;
use theme::Tokens;

use super::local_time;
use super::schedule::{cut, dot, end, fix_button, line, pressable, run_words, who, word};
use crate::State;

pub(super) fn daily_row(s: &State, t: &'static Tokens, daily: &Daily, now: i64, phone: bool) -> Option<El> {
    let routine = daily.routine;
    let m = s.crew.members.iter().find(|m| m.id == routine.member_id)?;
    let when = When::parse(&routine.when);
    let at = daily.next.or(daily.last.map(|run| run.scheduled_for)).map_or_else(|| when.brief(), local_time::clock);
    let (words, mark) = stands(s, t, daily, now);
    let mut by = who(m, routine, false, phone);
    if daily.often && !phone && let Some(cadence) = when.cadence() {
        // Its one time is only the next of many.
        by = format!("{by}, {}", cadence.to_lowercase());
    }
    let fix = daily.last.filter(|run| run.status == RunStatus::Failed);
    let fix = fix.and_then(|run| fix_button(s, t, run, &routine.name, phone));
    let label = format!("Every day, next at {at}, {}, {}, {words}", routine.name, m.name);
    let id = routine.id.clone();
    let out = line(s, t, m, &routine.name, at, by, false, phone)
        .key(format!("crew-schedule-daily-{id}"))
        .label(label)
        .child(end(std::iter::once(word(t, words, mark, phone)).chain(fix), phone));
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&id)))
}

/// How today went, or when it runs next.
fn stands(s: &State, t: &Tokens, daily: &Daily, now: i64) -> (String, Option<El>) {
    let c = &t.colors;
    let running = daily.last.filter(|run| run.status == RunStatus::Running);
    if daily.often && running.is_none() {
        if daily.held && daily.ran == 0 {
            return ("Paused".to_owned(), None);
        }
        let times = times_today(daily.ran, cut(s));
        return match daily.failed {
            0 => (times, None),
            failed => (format!("{times}, {failed} failed"), Some(dot(c.destructive))),
        };
    }
    if let Some(run) = daily.last {
        let (words, mark) = run_words(t, run);
        let words = match run.status {
            RunStatus::Succeeded | RunStatus::Failed | RunStatus::Skipped | RunStatus::Unknown => format!("{words} today"),
            RunStatus::Running | RunStatus::Cancelled => words.to_owned(),
        };
        return (words, mark);
    }
    let words = match daily.next {
        _ if daily.held => "Paused",
        None => "",
        Some(at) => match local_time::days_from(at, now) {
            0 => "Later today",
            1 => "Tomorrow",
            _ => local_time::weekday(at),
        },
    };
    (words.to_owned(), None)
}

/// With `cut` some of today's runs may be missing.
fn times_today(n: usize, cut: bool) -> String {
    match n {
        0 if cut => format!("None in the last {RUNS_LISTED} runs"),
        1 if cut => "At least once today".to_owned(),
        n if cut => format!("At least {n} times today"),
        0 => "Not yet today".to_owned(),
        1 => "Once today".to_owned(),
        n => format!("{n} times today"),
    }
}
