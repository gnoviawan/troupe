//! The small pieces the routine views share: the lines a routine and a run read as.

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, Missed, RoutineRun, RunStatus};
use rune::{El, row, text};
use theme::Tokens;
use ui::base::diff_stat_counts::tabular;
use ui::type_::sans;
use ui::ButtonVariant;

pub(super) use super::form_rows::{FADE, choices, picker};
use super::local_time;
use super::routine_app::{stands_now, watch};
use super::routines::whose::{self, Owner, who_ran};
use super::routines::{RUNS_READ, RunsOf};
use super::schedule::small;
use crate::State;

/// The question about a run that comes due while the computer sleeps.
pub(super) const ASLEEP: &str = "If your computer is asleep";
pub(super) const MISSED_LABELS: [&str; 2] = ["Run when it wakes", "Skip it"];

pub(super) fn missed_at(missed: Missed) -> Option<usize> {
    Missed::ALL.iter().position(|m| *m == missed)
}

/// The words of a routine's row, the same on Today, on Schedule and in About. A phone sets only a
/// time or a count smaller.
pub(super) fn row_words(words: String, phone: bool) -> El {
    let (size, height) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    text(words).font(sans(size, 400.0, height))
}

/// A time or a day in the design's muted, tabular `tm`.
pub(super) fn time(t: &Tokens, words: String, phone: bool) -> El {
    text(words)
        .font(tabular(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0)))
        .color(t.colors.muted_foreground)
        .single_line()
}

/// This device's zone, or nothing when it cannot be read: a clock time then names its own.
pub(super) fn device_zone() -> String {
    crate::chat_strips::device_timezone().unwrap_or_default()
}

/// When a routine runs, in words.
pub(super) fn when_words(routine: &CrewRoutine) -> String {
    routine.when_words(&device_zone(), local_time::date_at)
}

/// The same in a routine's own panel, where Detailed adds what of the app is used to look.
pub(super) fn panel_when_words(s: &State, routine: &CrewRoutine) -> String {
    let when = when_words(routine);
    match routine.tool_words().filter(|_| s.crew.detailed) {
        Some(tool) => format!("{when} · Uses {tool}"),
        None => when,
    }
}

/// `words` of how `run` went, with how much an app brought. A page brings what changed on it, which is
/// no number of items.
pub(super) fn with_items(s: &State, run: &RoutineRun, words: String) -> String {
    let page = s.crew_ui.routines.list.get(&run.routine_id).is_some_and(CrewRoutine::is_page);
    if page { words } else { run.with_items(words) }
}

/// Whether the host will skip what is due at `at`: the member, or the whole crew, is paused.
pub(super) fn held(s: &State, member: &str, at: i64) -> bool {
    s.crew.members.iter().any(|m| m.id == member && m.paused)
        || u64::try_from(at).is_ok_and(|at| s.crew.paused_at(at))
}

/// Why nothing runs right now, over the routines of a paused member.
pub(super) fn paused_note(s: &State, t: &Tokens, m: &CrewMemberView, phone: bool) -> Option<El> {
    let words = if m.paused {
        format!("{0} is paused. Routines wait until you resume {0}.", m.name)
    } else if held(s, &m.id, crate::ids::now_ms() as i64) {
        "Your crew is paused. Routines wait until you resume it.".to_owned()
    } else {
        return None;
    };
    Some(waits(t, words, phone))
}

/// The words of a [`paused_note`].
pub(super) fn waits(t: &Tokens, words: String, phone: bool) -> El {
    text(words)
        .key("crew-routine-paused-note")
        .role("status")
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
        .color(t.colors.warning)
        .wrap()
}

/// "Runs" is no word for somebody who reads what the crew did.
pub(super) const NOT_READ: &str = "Could not read what the routines did.";

/// The host refused to list runs: say so, with the way to ask again.
pub(super) fn runs_failed(t: &'static Tokens, key: &str, of: RunsOf, phone: bool) -> El {
    let words = if matches!(of, RunsOf::Routine(_)) { "Could not read what this routine did." } else { NOT_READ };
    read_failed(t, key, words, phone, move |s| s.retry_runs(&of))
}

/// The same for the work teammates gave each other.
pub(super) fn hand_offs_failed(t: &'static Tokens, key: &str, phone: bool) -> El {
    read_failed(t, key, "Could not read who gave work to whom.", phone, State::retry_hand_offs)
}

pub(super) fn read_failed(t: &'static Tokens, key: &str, words: &str, phone: bool, retry: impl Fn(&mut State) + 'static) -> El {
    row()
        .key(key.to_owned())
        .role("status")
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .gap(8.0)
        .items_center()
        // Words of two lines keep off the row under them.
        .child(before_retry(row_words(words.to_owned(), phone).color(t.colors.muted_foreground), phone).py(4.0))
        .child(
            small(t, "Try again", ButtonVariant::Ghost, phone)
                .key(format!("{key}-retry"))
                .on_press(move |s: &mut State| retry(s)),
        )
}

/// The words before a "Try again", which stands at the edge of a phone whether they are short or long.
pub(super) fn before_retry(words: El, phone: bool) -> El {
    let words = words.wrap().shrink().min_w(0.0);
    if phone { words.grow(1.0) } else { words }
}

/// What stops when a member leaves: how many routines, and the next thing that won't happen.
pub(super) fn stops_words(s: &State, member: &str) -> Option<String> {
    let list = &s.crew_ui.routines.list;
    let count = list.count(member).filter(|n| *n > 0)?;
    let name = s.crew_name(member);
    let stops = if count == 1 { format!("{name}'s routine stops.") } else { format!("{name}'s {count} routines stop.") };
    let now = crate::ids::now_ms() as i64;
    let tomorrow = |r: &&CrewRoutine| {
        let due = |at: &i64| local_time::is_tomorrow(*at, now) && !held(s, member, *at);
        r.enabled && !r.proposed && r.upcoming.iter().any(due)
    };
    let missed: Vec<&str> = list.of(member).into_iter().filter(tomorrow).map(|r| r.name.as_str()).collect();
    Some(match missed.as_slice() {
        [] => stops,
        [one] => format!("{stops} {one} won't run tomorrow."),
        [first, rest @ ..] => format!("{stops} {first} and {} more won't run tomorrow.", rest.len()),
    })
}

/// The line under a routine's name: when, then what happened last.
pub(super) fn routine_line(s: &State, owner: Owner, routine: &CrewRoutine) -> String {
    let when = when_words(routine);
    match last_words(s, owner, routine) {
        Some(last) => format!("{when} · {last}"),
        None => when,
    }
}

/// The phone's short list says when a routine runs, and what went wrong if something did.
pub(super) fn short_line(s: &State, owner: Owner, routine: &CrewRoutine) -> String {
    let failed = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Failed);
    let paused = !routine.enabled && !routine.ended(crate::ids::now_ms() as i64);
    // What a page costs or since when it is the same is why somebody looks here.
    let says_more = routine.is_page() || failed && !paused && stands_now(s, routine).is_none();
    if says_more { routine_line(s, owner, routine) } else { when_words(routine) }
}

/// Why the last run failed, once its runs have been read.
pub(super) fn last_failure<'a>(s: &State, whose: impl Into<Owner<'a>>, routine: &CrewRoutine) -> Option<String> {
    let owner: Owner = whose.into();
    let last = routine.last_run.as_ref().filter(|run| run.status == RunStatus::Failed)?;
    [RunsOf::Routine(routine.id.clone()), owner.runs(), RunsOf::Week]
        .iter()
        .filter_map(|of| s.crew_ui.routines.runs(of))
        .flat_map(|runs| &runs.rows)
        .find(|run| run.run_id == last.run_id && run.status == RunStatus::Failed)
        .map(|run| run.line(who_ran(s, owner.name(), run), local_time::clock))
}

fn last_words(s: &State, owner: Owner, routine: &CrewRoutine) -> Option<String> {
    let now = crate::ids::now_ms() as i64;
    let runs = s.crew_ui.routines.runs(&owner.runs());
    // `lastRun` is the last one that ended; a run still going is only in the runs.
    let running = runs
        .is_some_and(|runs| runs.rows.iter().any(|r| r.routine_id == routine.id && r.status == RunStatus::Running));
    if running {
        return Some("running now".to_owned());
    }
    if let Some(over) = watch::over_words(routine) {
        return Some(over);
    }
    // A one-time routine is off once its moment came: how that went says more than "Paused".
    let over = routine.spent(now) && routine.last_run.is_some();
    if !routine.enabled && !over {
        return Some("Paused".to_owned());
    }
    // Why its page cannot be read has the line under this one.
    if routine.is_page() && routine.is_failing() {
        return None;
    }
    if let Some(stands) = stands_now(s, routine) {
        return Some(stands);
    }
    let last = routine.last_run.as_ref()?;
    let at = last.finished_at?;
    let day = local_time::ended(at, now);
    let today = at as f64 >= crate::ids::day_start(now as f64);
    if last.status == RunStatus::Failed {
        let failed = match day.as_str() {
            _ if today => "Failed today".to_owned(),
            "Yesterday" => "Failed yesterday".to_owned(),
            day => format!("Failed {day}"),
        };
        // That nobody answers has a line of its own under this one.
        let why = last_failure(s, owner, routine).filter(|_| !whose::nobody(s, routine));
        return Some(match why {
            Some(why) => format!("{failed}: {why}"),
            None => failed,
        });
    }
    if routine.is_event() {
        let midnight = crate::ids::day_start(now as f64) as i64;
        let rows = &runs?.rows;
        // A full list whose oldest run is from today may leave out more of today's.
        let cut = rows.len() >= RUNS_READ && rows.last().is_some_and(|run| run.started_at >= midnight);
        let times = rows
            .iter()
            .filter(|run| run.routine_id == routine.id && run.started_at >= midnight)
            .count();
        return match times {
            0 => None,
            1 if cut => Some("at least once today".to_owned()),
            1 => Some("once today".to_owned()),
            n if cut => Some(format!("{n}+ times today")),
            n => Some(format!("{n} times today")),
        };
    }
    let day = if day == "Yesterday" { "yesterday".to_owned() } else { day };
    match last.status {
        RunStatus::Skipped => return Some(format!("skipped {day}")),
        RunStatus::Cancelled => return Some(format!("stopped {day}")),
        _ => {}
    }
    let summary = runs
        .and_then(|runs| runs.rows.iter().find(|run| run.run_id == last.run_id))
        .filter(|run| run.status == RunStatus::Succeeded)
        .and_then(|run| run.summary.as_deref())
        .filter(|summary| !summary.trim().is_empty());
    Some(match summary {
        Some(summary) => format!("last run {day}, {summary}"),
        None => format!("last run {day}"),
    })
}
