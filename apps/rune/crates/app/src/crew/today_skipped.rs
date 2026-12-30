//! "Skipped while paused" beside Today: the routines that a pause of the crew has kept from
//! running, each with when it would have.

use model::crew_skipped::{Skipped, skipped_by_the_pause};
use rune::El;
use theme::Tokens;

use super::local_time::{clock, day_date, days_from, weekday};
use super::routines::RunsOf;
use super::routines::whose::{self, Owner};
use super::today_routines::{Line, button, line, section, under};
use crate::State;

const ROWS: usize = 3;
/// More days than this are a number.
const DAYS: usize = 3;

/// "Today", "Sat" in the week before, then "19 Dec".
fn day(at: i64, now: i64) -> String {
    match days_from(at, now) {
        0.. => "Today".to_owned(),
        -6..=-1 => weekday(at).chars().take(3).collect(),
        _ => day_date(at),
    }
}

/// The days it would have run on, oldest first: "Sat, Sun", or "5 times". Nothing for one time
/// today: the clock says it.
fn when(at: &[i64], now: i64) -> Option<String> {
    let mut days: Vec<String> = at.iter().rev().map(|at| day(*at, now)).collect();
    days.dedup();
    if let ([at], [day]) = (at, days.as_slice()) {
        return (days_from(*at, now) != 0).then(|| day.clone());
    }
    let one_a_day = days.len() == at.len() && days.len() <= DAYS;
    Some(if one_a_day { days.join(", ") } else { format!("{} times", at.len()) })
}

/// The block, or none while the crew works or nothing was skipped.
pub(super) fn block(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let now = crate::ids::now_ms() as i64;
    if !s.crew.paused_at(now as u64) {
        return None;
    }
    let routines = &s.crew_ui.routines;
    let skips = skipped_by_the_pause(&routines.runs(&RunsOf::Today)?.rows);
    // One that is gone, or whose teammate left, has nothing to open. The host gives the same reason
    // for a teammate who is paused for themselves, and those did not wait for the crew.
    let row = |skipped: &Skipped<'_>| {
        let routine = routines.list.get(skipped.routine)?;
        let owner = Owner::of(s, skipped.whose)?;
        if whose::answers(s, routine).is_none_or(|who| who.paused) {
            return None;
        }
        let id = routine.id.clone();
        let latest = *skipped.at.first()?;
        let said = Line { words: routine.name.clone(), under: when(&skipped.at, now), at: clock(latest) };
        let row = line(s, t, format!("crew-today-skipped-{id}"), owner, said, phone);
        Some((skipped.at.len(), row.on_press(move |s: &mut State| s.open_routine(&id))))
    };
    let rows: Vec<(usize, El)> = skips.rows.iter().filter_map(row).collect();
    if rows.is_empty() {
        return None;
    }
    let count: usize = if skips.whole { rows.iter().map(|(times, _)| times).sum() } else { 0 };
    let shown = if s.crew_ui.feeds.skipped_all { rows.len() } else { ROWS };
    let more = rows.len().saturating_sub(shown);
    let more = (more > 0).then(|| {
        let words = format!("Show {more} more");
        button(t, "crew-today-skipped-more", &words, phone).on_press(|s: &mut State| s.crew_ui.feeds.skipped_all = true)
    });
    let out = section(t, "crew-today-skipped", "Skipped while paused", count, phone);
    Some(out.children(rows.into_iter().take(shown).map(|(_, row)| row)).children(more.map(|more| under(more, phone))))
}

#[cfg(test)]
#[path = "today_skipped_tests.rs"]
mod tests;
