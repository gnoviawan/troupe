//! The Schedule page (mockup 33): what the crew does by itself this week, or every routine by
//! member, under the box that asks for another.

use model::crew::CrewMemberView;
use model::crew_routine_when::When;
use model::crew_routines::{CrewRoutine, RUNS_LISTED, RoutineRun, RunStatus, Status, runs_cut};
use model::crew_schedule::{self as schedule, Day, Slot, Went};
use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::settings::{card, empty_state};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::about::routines::routine_row;
use super::local_time;
use super::routine_ask::{AskNote, ask};
use super::routine_parts::{FADE, choices, held, picker, runs_failed, time, try_again};
use super::routines::RunsOf;
use crate::State;
use crate::ids::{day_start, now_ms};

/// Overlay key of the menu that picks who gets the sentence.
const WHOM: &str = "crew-schedule-whom";
/// Shown in place of the week on a host without routines.
const UNSUPPORTED: &str = "Schedule needs a newer Troupe server";
/// The design's column and its space from the rail, shared with Activity.
const COLUMN: f32 = 860.0;
const PAD: f32 = 72.0;

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let list = &s.crew_ui.routines.list;
    let ready = list.status == Status::Ready;
    let views = ready.then(|| views(s, t));
    let mut body = Vec::new();
    match &list.status {
        Status::Unsupported => body.push(empty_state(
            t,
            "crew-schedule-unsupported",
            "CalendarClock",
            UNSUPPORTED,
            "Update the server this client connects to, then try again.",
            Some(try_again(t)),
        )),
        Status::Error(message) => body.push(empty_state(
            t,
            "crew-schedule-error",
            "AlertTriangle",
            "Could not read the routines",
            message,
            Some(try_again(t)),
        )),
        Status::Loading => body.push(quiet(t, "crew-schedule-loading", "Loading the routines…", phone)),
        Status::Ready => {
            body.push(hero(s, t, phone));
            body.extend(s.schedule_ask_member().map(|m| ask(s, t, m, phone, whom(s, t, m, phone, layer))));
            if list.all().is_empty() {
                body.push(quiet(t, "crew-schedule-empty", "Nothing scheduled yet.", phone));
            } else if s.crew_ui.feeds.all_routines {
                body.push(all_routines(s, t, phone));
            } else {
                body.push(week(s, t, phone));
            }
            if cut(s) {
                body.push(quiet(t, "crew-schedule-cut", &last_runs(), phone));
            }
        }
    }
    frame(t, "crew-schedule", "Schedule", views, body, phone, 20.0)
}

/// A page of one column under its title bar. `side` is the bar's control on the right; a phone
/// has no title bar, so it leads the column there.
pub(super) fn frame(t: &'static Tokens, key: &str, title: &str, side: Option<El>, body: Vec<El>, phone: bool, gap: f32) -> El {
    let mut content = col().w_full().gap(gap);
    let mut out = col().key(key.to_owned()).grow(1.0).w_full().min_h(0.0);
    if phone {
        content = content.px(16.0).pt(16.0).children(side.map(|side| row().w_full().child(side)));
    } else {
        content = content.max_w(COLUMN + 2.0 * PAD).px(PAD).pt(28.0);
        out = out.child(super::today::top_bar(t, title, None).pr(8.0).children(side));
    }
    out.child(
        col()
            .key(format!("{key}-scroll"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(content.pb(24.0).children(body))
            .thin_bar(t),
    )
}

fn views(s: &State, t: &'static Tokens) -> El {
    ui::Segmented::new("Show", &["Week", "All routines"], usize::from(s.crew_ui.feeds.all_routines)).page(&[]).build(
        t,
        "crew-schedule-view",
        false,
        |s: &mut State, n| s.crew_ui.feeds.all_routines = n == 1,
    )
}

/// Said where runs may be missing.
pub(super) fn last_runs() -> String {
    format!("Shows the last {RUNS_LISTED} routine runs.")
}

pub(super) fn quiet(t: &Tokens, key: &str, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .key(key.to_owned())
        .role("status")
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

fn midnight(at: i64) -> i64 {
    day_start(at as f64) as i64
}

fn runs(s: &State) -> &[RoutineRun] {
    s.crew_ui.routines.runs(&RunsOf::Week).map_or(&[][..], |runs| runs.rows.as_slice())
}

/// Whether runs of yesterday or today may be missing.
fn cut(s: &State) -> bool {
    runs_cut(runs(s), midnight(midnight(now_ms() as i64) - 1))
}

/// "This week" and what is in it, on one line.
fn hero(s: &State, t: &Tokens, phone: bool) -> El {
    let now = now_ms() as i64;
    let today = midnight(now);
    let list = &s.crew_ui.routines.list;
    let title = if s.crew_ui.feeds.all_routines { "All routines" } else { "This week" };
    let summary = (!list.all().is_empty()).then(|| {
        text(schedule::summary(list, runs(s), now, today, midnight(today - 1), cut(s)))
            .key("crew-schedule-summary")
            .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .wrap()
    });
    row()
        .w_full()
        .gap(10.0)
        .items_baseline()
        .flex_wrap()
        .child(text(title).font(sans(22.0, 500.0, 28.0)).color(t.colors.foreground).role("heading"))
        .children(summary)
}

/// Who gets the sentence, in front of the field. In a crew of one it is only their name.
fn whom(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if s.crew.members.len() < 2 {
        let size = if phone { 15.0 } else { 12.0 };
        return Some(text(m.name.clone()).font(sans(size, 500.0, 16.0)).color(t.colors.foreground).single_line());
    }
    let key = "crew-schedule-ask-member";
    let locked = s.routines_locked() || s.crew_ui.routines.ask_note == Some(AskNote::Sending);
    let ids: Vec<String> = s.crew.members.iter().map(|m| m.id.clone()).collect();
    let names: Vec<&str> = s.crew.members.iter().map(|m| m.name.as_str()).collect();
    let picked = ids.iter().position(|id| *id == m.id);
    choices(s, t, WHOM, key, "Who gets this", &names, picked, layer, move |s, n| s.ask_someone_else(&ids[n]));
    Some(
        picker(t, key, "Who gets this", &m.name, s.overlays.is_open(WHOM), locked, phone, |s| s.overlays.open(WHOM))
            .max_w(140.0),
    )
}

fn week(s: &State, t: &'static Tokens, phone: bool) -> El {
    let list = &s.crew_ui.routines.list;
    let now = now_ms() as i64;
    let failed = s.crew_ui.routines.runs(&RunsOf::Week).is_some_and(|runs| runs.failed);
    let days = schedule::week(list, runs(s), now, midnight, |member, at| held(s, member, at));
    let quiet_week = days.is_empty();
    let mut groups = Vec::new();
    let waiting: Vec<El> = schedule::proposals(list).into_iter().filter_map(|r| proposal_row(s, t, r, phone)).collect();
    if !waiting.is_empty() {
        groups.push(("To check".to_owned(), None, waiting));
    }
    for day in days {
        let (name, date) = day_words(day.start, now);
        groups.push((name, Some(date), day_rows(s, t, &day, now, phone)));
    }
    let paused: Vec<El> = schedule::paused(list, now).into_iter().filter_map(|r| paused_row(s, t, r, phone)).collect();
    if !paused.is_empty() {
        groups.push(("Paused".to_owned(), None, paused));
    }
    let mut out = col()
        .key("crew-schedule-week")
        .w_full()
        .children(failed.then(|| runs_failed(t, "crew-schedule-runs-failed", RunsOf::Week, phone)))
        .children(quiet_week.then(|| {
            quiet(t, "crew-schedule-quiet", "Nothing runs in the next 7 days.", phone).pb(14.0)
        }));
    for (n, (name, date, rows)) in groups.into_iter().enumerate() {
        out = out.child(group(t, &name, date, rows, n > 0, phone));
    }
    out
}

/// "Today" over "Thu 17 Dec", then "Tomorrow" and the weekdays over "19 Dec".
fn day_words(start: i64, now: i64) -> (String, String) {
    match local_time::days_from(start, now) {
        0 => ("Today".to_owned(), local_time::weekday_date(start)),
        1 => ("Tomorrow".to_owned(), local_time::day_date(start)),
        _ => (local_time::weekday(start).to_owned(), local_time::day_date(start)),
    }
}

/// A day beside its rows, or over them on a phone.
fn group(t: &Tokens, name: &str, date: Option<String>, rows: Vec<El>, line: bool, phone: bool) -> El {
    let c = &t.colors;
    let small = if phone { 13.0 } else { 12.0 };
    let title = text(name.to_owned())
        .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
        .color(c.foreground)
        .role("heading");
    let date = date.map(|date| text(date).font(sans(small, 400.0, 16.0)).color(c.muted_foreground).single_line());
    let rows = col().w_full().min_w(0.0).children(rows);
    let out = if phone {
        col().gap(4.0).child(row().gap(8.0).items_baseline().child(title).children(date)).child(rows)
    } else {
        row().gap(16.0).items_start().child(col().w(120.0).child(title).children(date)).child(rows.grow(1.0))
    };
    out.key(format!("crew-schedule-day-{}", name.to_lowercase().replace(' ', "-")))
        .role("group")
        .label(name.to_owned())
        .w_full()
        .py(14.0)
        .border_sides([if line { 0.5 } else { 0.0 }, 0.0, 0.0, 0.0], c.border)
}

fn day_rows(s: &State, t: &'static Tokens, day: &Day, now: i64, phone: bool) -> Vec<El> {
    let today = day.start <= now;
    day.slots.iter().filter_map(|slot| slot_row(s, t, slot, day.start, today, phone)).collect()
}

/// A row's last words, after a dot that says how it went.
fn word(t: &Tokens, words: String, mark: Option<El>, phone: bool) -> El {
    row().gap(6.0).items_center().children(mark).child(
        text(words)
            .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .single_line(),
    )
}

fn run_words(t: &Tokens, run: &RoutineRun) -> (&'static str, Option<El>) {
    let c = &t.colors;
    let (words, ink) = match run.status {
        RunStatus::Running => {
            let spinner = ui::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false);
            return ("Working on it", Some(spinner));
        }
        RunStatus::Succeeded => ("Done", c.success),
        RunStatus::Cancelled => ("You stopped it", c.destructive),
        RunStatus::Failed => ("Failed", c.destructive),
        RunStatus::Skipped => ("Skipped", c.muted_foreground),
        RunStatus::Unknown => ("Ended", c.muted_foreground),
    };
    (words, Some(el().size(6.0, 6.0).radius(3.0).fill(ink).a11y_hidden()))
}

/// With `cut` some of today's runs may be missing.
fn times(n: usize, cut: bool) -> String {
    match n {
        0 if cut => format!("None in the last {RUNS_LISTED} runs"),
        1 if cut => "At least once so far".to_owned(),
        n if cut => format!("At least {n} times so far"),
        0 => "Nothing yet".to_owned(),
        1 => "Once so far".to_owned(),
        n => format!("{n} times so far"),
    }
}

fn slot_row(s: &State, t: &'static Tokens, slot: &Slot, day: i64, today: bool, phone: bool) -> Option<El> {
    let m = s.crew.members.iter().find(|m| m.id == slot.member)?;
    let routine = s.crew_ui.routines.list.get(slot.routine);
    // A row keeps its key while its count or its next time moves on.
    let key = match slot.went {
        Went::Run(run) => format!("run-{}", run.run_id),
        Went::Later | Went::Held => format!("slot-{}-{}", slot.routine, slot.at),
        Went::Often { .. } => format!("often-{}-{day}", slot.routine),
        Went::AllDay { .. } => format!("all-day-{}", slot.routine),
    };
    let mut mark = None;
    let words = match slot.went {
        Went::Run(run) => {
            let (words, dot) = run_words(t, run);
            mark = dot;
            words.to_owned()
        }
        Went::Held | Went::AllDay { held: true, done: 0 } | Went::Often { held: true, done: 0 } => "Paused".to_owned(),
        // Today's rows say it is still ahead; a later day's say how often it comes.
        Went::Later => {
            let cadence = routine.filter(|_| !today).and_then(|r| When::parse(&r.when).cadence());
            cadence.unwrap_or_else(|| "Later".to_owned())
        }
        Went::Often { done: 0, .. } => "Several times".to_owned(),
        Went::Often { done, .. } => times(done, cut(s)),
        // The host counted these itself, so none can be missing.
        Went::AllDay { done, .. } => times(done, cut(s) && routine.is_none_or(|r| r.events_today.is_none())),
    };
    let at = match slot.went {
        Went::AllDay { .. } => "All day".to_owned(),
        _ => local_time::clock(slot.at),
    };
    let label = format!("{at}, {} · {}, {words}", m.name, slot.name);
    let out = line(s, t, m, slot.name, at, false, phone)
        .key(format!("crew-schedule-{key}"))
        .label(label)
        .child(word(t, words, mark, phone));
    if let Some(routine) = routine {
        let id = routine.id.clone();
        return Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&id)));
    }
    // The routine was deleted since. What it did is in the chat.
    let chat = matches!(slot.went, Went::Run(run) if run.chat_id.is_some());
    Some(if chat {
        let id = m.id.clone();
        pressable(out, t).on_press(move |s: &mut State| s.open_crew_member(&id))
    } else {
        out
    })
}

fn pressable(line: El, t: &Tokens) -> El {
    line.role("button").focusable(true).focus_ring(2.0, 0.0, t.colors.focus_ring).hover(t.colors.row_hover)
}

/// The time, the face and "Leo · Morning inbox sweep". The caller adds what stands on the right.
fn line(s: &State, t: &Tokens, m: &CrewMemberView, name: &str, at: String, muted: bool, phone: bool) -> El {
    let c = &t.colors;
    row()
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .child(time(t, at, phone).w(60.0))
        .child(super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still))
        .child(
            text(format!("{} · {name}", m.name))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(if muted { c.muted_foreground } else { c.secondary_foreground })
                .single_line()
                .truncate_fade_width(FADE)
                .grow(1.0)
                .min_w(0.0),
        )
}

/// Which days, for a row with no slot of its own.
fn brief(routine: &CrewRoutine) -> String {
    if routine.is_event() { "All day".to_owned() } else { When::parse(&routine.when).brief() }
}

fn proposal_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    let m = s.crew.members.iter().find(|m| m.id == routine.member_id)?;
    let (open, look) = (routine.id.clone(), routine.id.clone());
    let out = line(s, t, m, &routine.name, brief(routine), false, phone)
        .key(format!("crew-schedule-proposal-{}", routine.id))
        .label(format!("Check {} · {}", m.name, routine.name));
    Some(
        pressable(out, t).on_press(move |s: &mut State| s.open_routine(&open)).child(
            Button::new("Look")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("crew-schedule-look-{}", routine.id))
                .min_h(if phone { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.open_routine(&look)),
        ),
    )
}

fn paused_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    let m = s.crew.members.iter().find(|m| m.id == routine.member_id)?;
    let ui = &s.crew_ui.routines;
    let (open, id) = (routine.id.clone(), routine.id.clone());
    let on = ui.switch_on(routine);
    let locked = s.routines_locked() || ui.switching(&id);
    let toggle = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(routine.name.clone())
        .disabled(locked)
        .build(t)
        .key(format!("crew-schedule-switch-{id}"));
    let toggle = if locked { toggle } else { toggle.on_press(move |s: &mut State| s.set_routine_enabled(&id, !on)) };
    let out = line(s, t, m, &routine.name, brief(routine), true, phone)
        .key(format!("crew-schedule-paused-{}", routine.id))
        .label(format!("Open {} · {}", m.name, routine.name));
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&open)).child(toggle))
}

/// Every routine under the member who runs it.
fn all_routines(s: &State, t: &'static Tokens, phone: bool) -> El {
    let list = &s.crew_ui.routines.list;
    let mut out = col().key("crew-schedule-all").w_full().gap(20.0);
    for m in &s.crew.members {
        let mine = list.of(&m.id);
        if mine.is_empty() {
            continue;
        }
        let rows = mine.into_iter().map(|routine| routine_row(s, t, m, routine, phone, false)).collect();
        let head = row()
            .gap(8.0)
            .items_center()
            .child(super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still))
            .child(
                text(m.name.clone())
                    .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                    .color(t.colors.foreground)
                    .role("heading"),
            );
        out = out.child(
            col()
                .key(format!("crew-schedule-of-{}", m.id))
                .role("group")
                .label(m.name.clone())
                .w_full()
                .gap(8.0)
                .child(head)
                .child(card(t, &format!("crew-schedule-card-{}", m.id), rows)),
        );
    }
    out
}
