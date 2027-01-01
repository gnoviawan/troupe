//! "Every day" on the Schedule page: a routine that runs daily is one row, with its next time ("All
//! day" for one that runs often) and how today went, and not the same line under each day.

use model::crew_routine_when::When;
use model::crew_routines::{RUNS_LISTED, RunStatus};
use model::crew_schedule::Daily;
use rune::El;
use theme::Tokens;

use super::local_time;
use super::routines::whose::{self, Owner};
use super::schedule::{Edge, cut, dot, ended, fix_button, line, pick, pressable, run_words, who, word};
use crate::State;

pub(super) fn daily_row(s: &State, t: &'static Tokens, daily: &Daily, now: i64, phone: bool) -> Option<El> {
    let routine = daily.routine;
    let owner = Owner::of(s, &routine.whose)?;
    let when = When::parse(&routine.when);
    let next = daily.next.or(daily.last.map(|run| run.scheduled_for));
    // The next of many times would look out of order between the ones that come once a day. It is
    // told of a few set times, "0 8,12,16 * * *", for which there are no words.
    let cadence = when.cadence().filter(|_| daily.often);
    let at = if cadence.is_some() { "All day".to_owned() } else { next.map_or_else(|| when.brief(), local_time::clock) };
    let (words, mark) = stands(s, t, daily, owner, now);
    let mut by = who(owner, routine, false, phone);
    if !phone && let Some(cadence) = &cadence {
        by = format!("{by}, {}", cadence.to_lowercase());
    }
    let fix = daily.last.filter(|run| run.status == RunStatus::Failed);
    let fix = fix.and_then(|run| fix_button(s, t, run, &routine.name, phone)).or_else(|| pick(s, t, routine, phone));
    let days = if cadence.is_some() { at.clone() } else { format!("Every day, next at {at}") };
    let label = format!("{days}, {}, {}, {words}", routine.name, owner.name());
    let id = routine.id.clone();
    let edge = Edge::of(&words, phone);
    let out = ended(line(s, t, owner, &routine.name, at, by, false, phone), [word(t, words, mark, phone)], fix, edge)
        .key(format!("crew-schedule-daily-{id}"))
        .label(label);
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&id)))
}

/// How today went, or when it runs next.
fn stands(s: &State, t: &Tokens, daily: &Daily, owner: Owner, now: i64) -> (String, Option<El>) {
    let c = &t.colors;
    let still = || whose::still(s, daily.routine, daily.next.unwrap_or(now)).map_or("Paused", |why| why.short());
    let running = daily.last.filter(|run| run.status == RunStatus::Running);
    if daily.often && running.is_none() {
        if daily.held && daily.ran == 0 {
            return (still().to_owned(), None);
        }
        let times = times_today(daily.ran, cut(s));
        return match daily.failed {
            0 => (times, None),
            failed => (format!("{times}, {failed} failed"), Some(dot(c.destructive))),
        };
    }
    if let Some(run) = daily.last {
        let (words, mark) = run_words(t, run, whose::who_ran(s, owner.name(), run));
        let words = match run.status {
            RunStatus::Succeeded | RunStatus::Failed | RunStatus::Skipped | RunStatus::Unknown => format!("{words} today"),
            RunStatus::Running | RunStatus::Cancelled => words,
        };
        return (words, mark);
    }
    let words = match daily.next {
        _ if daily.held => still(),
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
