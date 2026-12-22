//! The small pieces the routine views share: the outlined value picker, its menus, and the
//! lines a routine and a run read as.

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, Missed, RunStatus};
use rune::{El, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::diff_stat_counts::tabular;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;

use super::local_time;
use super::routines::RunsOf;
use crate::State;

/// The design's `sel`: a value in a 28 px outlined box that opens a menu. `key` anchors it.
pub(super) fn picker(t: &'static Tokens, key: &str, name: &str, value: &str, open: bool, locked: bool, phone: bool) -> El {
    let c = &t.colors;
    let size = if phone { 15.0 } else { 12.0 };
    let out = row()
        .key(key.to_owned())
        .role("combobox")
        .label(format!("{name}: {value}"))
        .expanded(open)
        .h(if phone { 44.0 } else { 28.0 })
        .pl(11.0)
        .pr(9.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(8.0)
        .border(1.0, c.field_border)
        .focusable(!locked)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(value.to_owned())
                .font(sans(size, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(icon(&i::CHEVRONS_UP_DOWN, 14.0).color(c.muted_foreground).a11y_hidden());
    let out = if open { out.fill(c.foreground.alpha(0.06)) } else { out };
    if locked {
        out.disabled(true).opacity(0.6)
    } else {
        out.hover(c.foreground.alpha(0.04)).press(c.foreground.alpha(0.04))
    }
}

/// The menu a [`picker`] opens: one of `options`, the current one on the neutral fill.
#[allow(clippy::too_many_arguments)]
pub(super) fn choices(
    s: &State,
    t: &'static Tokens,
    overlay: &'static str,
    anchor: &str,
    name: &str,
    options: &[&str],
    picked: Option<usize>,
    layer: &mut Vec<El>,
    pick: impl Fn(&mut State, usize) + Clone + 'static,
) {
    if !s.overlays.is_open(overlay) {
        return;
    }
    let mut menu = Menu::new(overlay).name(name).open(true).on_close(move |s: &mut State| s.close(overlay));
    for (n, option) in options.iter().enumerate() {
        let pick = pick.clone();
        menu = menu.item(MenuItem::new(*option).picked(picked == Some(n)).on_select(move |s: &mut State| {
            s.close(overlay);
            pick(s, n);
        }));
    }
    menu.overlay(t, layer, anchor);
}

pub(super) const MISSED_LABELS: [&str; 2] = ["Run when it wakes", "Skip it"];

pub(super) fn missed_at(missed: Missed) -> Option<usize> {
    Missed::ALL.iter().position(|m| *m == missed)
}

/// A time or a day in the design's muted, tabular `tm`.
pub(super) fn time(t: &Tokens, words: String, phone: bool) -> El {
    text(words)
        .font(tabular(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0)))
        .color(t.colors.muted_foreground)
        .single_line()
}

/// When a routine runs, in words.
pub(super) fn when_words(routine: &CrewRoutine) -> String {
    routine.when_words(&crate::chat_strips::user_timezone(), local_time::date_at)
}

/// The line under a routine's name: when, then what happened last.
pub(super) fn routine_line(s: &State, m: &CrewMemberView, routine: &CrewRoutine) -> String {
    let when = when_words(routine);
    match last_words(s, m, routine) {
        Some(last) => format!("{when} · {last}"),
        None => when,
    }
}

/// The phone's short list says when a routine runs, and what went wrong if something did.
pub(super) fn short_line(s: &State, m: &CrewMemberView, routine: &CrewRoutine) -> String {
    let failed = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Failed);
    if routine.enabled && failed { routine_line(s, m, routine) } else { when_words(routine) }
}

/// Why the last run failed, once its runs have been read.
pub(super) fn last_failure(s: &State, m: &CrewMemberView, routine: &CrewRoutine) -> Option<String> {
    let last = routine.last_run.as_ref().filter(|run| run.status == RunStatus::Failed)?;
    [RunsOf::Routine(routine.id.clone()), RunsOf::Member(m.id.clone())]
        .iter()
        .filter_map(|of| s.crew_ui.routines.runs(of))
        .flat_map(|runs| &runs.rows)
        .find(|run| run.run_id == last.run_id)
        .map(|run| run.line(&m.name, local_time::clock))
}

fn last_words(s: &State, m: &CrewMemberView, routine: &CrewRoutine) -> Option<String> {
    let now = crate::ids::now_ms() as i64;
    let runs = s.crew_ui.routines.runs(&RunsOf::Member(m.id.clone()));
    // `lastRun` is the last one that ended; a run still going is only in the runs.
    let running = runs
        .is_some_and(|runs| runs.rows.iter().any(|r| r.routine_id == routine.id && r.status == RunStatus::Running));
    if running {
        return Some("running now".to_owned());
    }
    if !routine.enabled {
        return Some("Paused".to_owned());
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
        return Some(match last_failure(s, m, routine) {
            Some(why) => format!("{failed}: {why}"),
            None => failed,
        });
    }
    if routine.is_event() {
        let midnight = crate::ids::day_start(now as f64) as i64;
        let times = runs?
            .rows
            .iter()
            .filter(|run| run.routine_id == routine.id && run.started_at >= midnight)
            .count();
        return match times {
            0 => None,
            1 => Some("once today".to_owned()),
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
