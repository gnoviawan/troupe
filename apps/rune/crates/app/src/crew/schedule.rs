//! The Schedule page (mockup 33): what the crew does every day and what else it does this week, or
//! every routine by member, under the box that asks for another.

use model::crew_routine_when::{Repeat, WEEKDAYS, When};
use model::crew_routines::{CrewRoutine, RUNS_LISTED, RoutineRun, RunStatus, Status, Who, runs_cut};
use model::crew_schedule::{self as schedule, Day, Slot, Went};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::about::routines::routine_row;
use super::local_time;
use super::member_view::{older_title, older_ways};
use super::page::{self, Page};
use super::routine_app::{Fix, failing_fix, stands_now, watch};
use super::routine_ask::{AskNote, ask, first_words};
use super::routine_parts::{FADE, row_words, runs_failed, time, when_words};
use super::routines::RunsOf;
use super::routines::who::{self, AskTo};
use super::routines::whose::{self, Owner};
use super::schedule_daily::daily_row;
use crate::State;
use crate::ids::{day_start, now_ms};

/// Overlay key of the menu that picks who gets the sentence.
const WHOM: &str = "crew-schedule-whom";
/// Sentences that show what the box takes. A press puts one in it.
const EXAMPLES: [&str; 3] = [
    "Every day at 08:00, tell me what came in overnight",
    "Every Monday at 09:00, list the invoices that are late",
    "On the 1st of the month, remind me to pay the rent",
];
/// The design's column and its space from the rail, shared with Activity.
const COLUMN: f32 = 860.0;
/// How tall a row is with a pointer.
const ROW: f32 = 36.0;
const PAD: f32 = 72.0;
/// What of a phone's window is not there for who sets it up: the sides of the page and of the foot, the
/// face, the chevron, "Use a form" and what is between them. A small phone has less between them.
const BESIDE_WHOM: f32 = 231.0;
const BESIDE_WHOM_SMALL: f32 = 211.0;

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    let list = &s.crew_ui.routines.list;
    let ready = list.status == Status::Ready;
    let nothing_yet = ready && list.all().is_empty();
    let views = (ready && !nothing_yet).then(|| views(s, t, phone));
    let mut body = Vec::new();
    match &list.status {
        Status::Unsupported => {
            body.push(older(s, t, "crew-schedule-unsupported", "give your crew work on a clock", phone));
        }
        Status::Error(message) => {
            let again = check_again(t, "Try again", phone);
            body.push(nothing(t, "crew-schedule-error", "Could not read the routines", message, vec![again], phone));
        }
        Status::Loading => body.push(quiet(t, "crew-schedule-loading", "Loading the routines…", phone)),
        Status::Ready => {
            body.push(if nothing_yet { heading(t, "Your crew can work on a clock.").key("crew-schedule-empty") } else { hero(s, t, phone) });
            let asked = s.schedule_ask();
            body.extend(asked.as_ref().map(|to| ask(s, t, to, phone, Some(whom(s, t, to, phone, layer)))));
            if nothing_yet {
                body.extend(asked.filter(|_| !s.routines_locked()).map(|_| examples(t, phone)));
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
    frame(s, "crew-schedule", "Schedule", views, body, phone, 20.0)
}

/// A page of one column under its title bar. `side` is the bar's control on the right; a phone
/// has no title bar, so it leads the column there.
pub(super) fn frame(s: &State, key: &'static str, title: &str, side: Option<El>, body: Vec<El>, phone: bool, gap: f32) -> Page {
    let t = s.tokens();
    let mut content = col().w_full().gap(gap).px(page::side(s, phone, PAD));
    let mut out = Page::new(key);
    if phone {
        content = content.pt(16.0).children(side.map(|side| row().w_full().child(side)));
    } else {
        content = content.max_w(COLUMN + 2.0 * PAD).pt(28.0);
        out = out.bar(super::today::top_bar(t, title).pr(8.0).children(side));
    }
    out.child(
        col()
            .key(format!("{key}-scroll"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            // What comes in above does not move what somebody reads further down.
            .scroll_anchor()
            .child(content.pb(24.0).children(body))
            .thin_bar(t),
    )
}

fn views(s: &State, t: &'static Tokens, phone: bool) -> El {
    let picked = usize::from(s.crew_ui.feeds.all_routines);
    let out = ui::Segmented::new("Show", &["Week", "All routines"], picked).page(&[]);
    let out = if phone { out.touch(sans(15.0, 500.0, 20.0)) } else { out };
    out.build(t, "crew-schedule-view", false, |s: &mut State, n| s.crew_ui.feeds.all_routines = n == 1)
}

/// A page with nothing to list, in the middle of its column: why, and what to do about it.
pub(super) fn nothing(t: &Tokens, key: &str, title: &str, words: &str, actions: Vec<El>, phone: bool) -> El {
    let c = &t.colors;
    let title = (!title.is_empty()).then(|| {
        text(title.to_owned())
            .font(sans(if phone { 17.0 } else { 16.0 }, 500.0, 24.0))
            .color(c.foreground)
            .role("heading")
            .wrap()
            .align(rune::Align::Center)
    });
    let words = text(words.to_owned())
        .role("status")
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
        .color(c.muted_foreground)
        .wrap()
        .max_w(420.0)
        .align(rune::Align::Center);
    let actions = (!actions.is_empty()).then(|| row().pt(8.0).gap(8.0).children(actions));
    col()
        .key(key.to_owned())
        .w_full()
        .py(48.0)
        .gap(6.0)
        .items_center()
        .children(title)
        .child(words)
        .children(actions)
}

/// In place of a page that this computer's Troupe does not have yet. `it` is what an update lets a
/// person do, from its verb on.
pub(super) fn older(s: &State, t: &'static Tokens, key: &str, it: &str, phone: bool) -> El {
    let ways = older_ways(t, check_again(t, "Check again", phone), phone);
    nothing(t, key, &older_title(s), &format!("Update it to {it}."), vec![ways], phone)
}

/// Asks for the routines once more.
pub(super) fn check_again(t: &'static Tokens, label: &str, phone: bool) -> El {
    small(t, label, ButtonVariant::Secondary, phone)
        .key("crew-routines-retry")
        .on_press(|s: &mut State| s.retry_routines())
}

/// A button in a row or a foot: small for a pointer, as tall as a finger needs on a phone.
pub(super) fn small(t: &Tokens, label: &str, variant: ButtonVariant, phone: bool) -> El {
    Button::new(label).variant(variant).size(if phone { ButtonSize::Touch } else { ButtonSize::Xs }).build(t)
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
pub(super) fn cut(s: &State) -> bool {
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
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .wrap()
    });
    row()
        .w_full()
        .gap(10.0)
        .items_baseline()
        .flex_wrap()
        .child(heading(t, title))
        .children(summary)
}

fn heading(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(sans(22.0, 500.0, 28.0)).color(t.colors.foreground).role("heading").wrap()
}

/// Under the box while there is no routine: what a person could say in it.
fn examples(t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let rows = EXAMPLES.into_iter().enumerate().map(|(n, words)| {
        row()
            .key(format!("crew-schedule-example-{n}"))
            .role("button")
            .label(format!("Use this sentence: {words}"))
            .w_full()
            .min_h(if phone { 44.0 } else { 36.0 })
            .px(10.0)
            .py(6.0)
            .gap(10.0)
            .items_center()
            .radius(8.0)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .hover(c.row_hover)
            .child(icon(&i::CLOCK, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(
                text(words)
                    .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                    .color(c.foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                let ui = &mut s.crew_ui.routines;
                if ui.ask_note != Some(AskNote::Sending) {
                    ui.ask.replace_text(words);
                    ui.ask_note = None;
                    tx.focus("crew-routine-ask", true);
                }
            })
    });
    let title = text("For example")
        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 18.0))
        .color(c.muted_foreground)
        .px(10.0)
        .pb(4.0);
    col().key("crew-schedule-examples").w_full().child(title).children(rows)
}

/// The start of the box's foot: who it is for and who sets it up, and the way to pick another. While
/// the foot tells how a sentence went, it is only a name. A phone's foot has no room for the rest of
/// the sentence.
fn whom(s: &State, t: &'static Tokens, to: &AskTo, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let note = &s.crew_ui.routines.ask_note;
    let small_phone = phone && page::is_small_phone();
    let (owner, by) = (to.owner(), &to.by.name);
    let name = owner.name();
    let font = sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0);
    let words = match note {
        Some(_) => name.to_owned(),
        None if phone => {
            let sentence = if to.group.is_some() { format!("{by}, for {name}") } else { format!("{by} sets it up") };
            let beside = if small_phone { BESIDE_WHOM_SMALL } else { BESIDE_WHOM };
            // Half a sentence says less than the name.
            let fits = page::window_width().is_none_or(|width| rune::text::advance(&sentence, font) <= width - beside);
            if fits { sentence } else { name.to_owned() }
        }
        None => first_words(to),
    };
    let label = format!("Who gets this: {name}");
    let out = row()
        .gap(if small_phone { 4.0 } else { 8.0 })
        .items_center()
        .shrink()
        .min_w(0.0)
        .min_h(if phone { 44.0 } else { 28.0 })
        .child(owner.face(s, if phone { 20.0 } else { 16.0 }, c.muted))
        .child(
            text(words)
                .font(font)
                .color(c.muted_foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .shrink()
                .min_w(0.0),
        );
    let groups = who::groups_to_ask(s);
    if s.crew.members.len() + groups.len() < 2 {
        return out;
    }
    let key = "crew-schedule-ask-member";
    who::menu(s, t, WHOM, key, "Who gets this", &groups, &to.whose(), phone, layer, State::ask_someone_else);
    let open = s.overlays.is_open(WHOM);
    let out = out
        .key(key)
        .role("combobox")
        .label(label)
        .expanded(open)
        .px(6.0)
        .ml(-6.0)
        .radius(6.0)
        .fill(c.foreground.alpha(if open { 0.06 } else { 0.0 }))
        .child(icon(&i::CHEVRONS_UP_DOWN, 14.0).color(c.muted_foreground).a11y_hidden());
    if s.routines_locked() || *note == Some(AskNote::Sending) {
        return out.disabled(true).opacity(0.6);
    }
    out.focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.foreground.alpha(0.04))
        .on_press(|s: &mut State| s.overlays.open(WHOM))
}

fn week(s: &State, t: &'static Tokens, phone: bool) -> El {
    let list = &s.crew_ui.routines.list;
    let now = now_ms() as i64;
    let failed = s.crew_ui.routines.runs(&RunsOf::Week).is_some_and(|runs| runs.failed);
    let hold = |routine: &CrewRoutine, at: i64| whose::held(s, routine, at);
    let daily = schedule::daily(list, runs(s), now, midnight, hold);
    let days = schedule::week(list, runs(s), now, midnight, hold);
    let quiet_week = daily.is_empty() && days.is_empty();
    let mut groups = Vec::new();
    let waiting: Vec<El> = schedule::proposals(list).into_iter().filter_map(|r| proposal_row(s, t, r, phone)).collect();
    if !waiting.is_empty() {
        groups.push(("To check".to_owned(), None, waiting));
    }
    let daily: Vec<El> = daily.iter().filter_map(|d| daily_row(s, t, d, now, phone)).collect();
    if !daily.is_empty() {
        groups.push(("Every day".to_owned(), None, daily));
    }
    for day in days {
        let (name, date) = day_words(day.start, now);
        groups.push((name, Some(date), day_rows(s, t, &day, now, phone)));
    }
    let over: Vec<El> = schedule::over(list).into_iter().filter_map(|r| over_row(s, t, r, phone)).collect();
    if !over.is_empty() {
        groups.push(("Done watching".to_owned(), None, over));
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
    let title = text(name.to_owned())
        .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
        .color(c.foreground)
        .role("heading");
    let date = date.map(|date| row_words(date, phone).color(c.muted_foreground).single_line());
    let rows = col().w_full().min_w(0.0).children(rows);
    let out = if phone {
        col().gap(4.0).child(row().gap(8.0).items_baseline().child(title).children(date)).child(rows)
    } else {
        // The day reads on one line with its first row.
        let day = col().w(120.0).pt((ROW - 20.0) / 2.0).child(title).children(date);
        row().gap(16.0).items_start().child(day).child(rows.grow(1.0))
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
pub(super) fn word(t: &Tokens, words: String, mark: Option<El>, phone: bool) -> El {
    let words = row_words(words, phone).color(t.colors.muted_foreground).single_line();
    row().shrink_by(0.0).gap(6.0).items_center().children(mark).child(words)
}

/// How a run went, in a word or two.
pub(super) fn run_words(t: &Tokens, run: &RoutineRun, who: Who<'_>) -> (String, Option<El>) {
    let c = &t.colors;
    let (words, ink) = match run.status {
        RunStatus::Running => {
            let spinner = ui::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false);
            return ("Working on it".to_owned(), Some(spinner));
        }
        RunStatus::Succeeded => ("Done", c.success),
        // The person did this: nothing went wrong.
        RunStatus::Cancelled => ("Stopped by you", c.muted_foreground),
        RunStatus::Failed if run.went_in_circles() => return (run.line(who, local_time::clock), Some(dot(c.destructive))),
        RunStatus::Failed => ("Failed", c.destructive),
        RunStatus::Skipped => ("Skipped", c.muted_foreground),
        RunStatus::Unknown => ("Ended", c.muted_foreground),
    };
    (words.to_owned(), Some(dot(ink)))
}

pub(super) fn dot(ink: rune::Color) -> El {
    el().size(6.0, 6.0).radius(3.0).fill(ink).a11y_hidden()
}

/// The button that puts a failed run's app right, if one can.
pub(super) fn fix_button(s: &State, t: &Tokens, run: &RoutineRun, name: &str, phone: bool) -> Option<El> {
    let fix = Fix::of(s, run)?;
    let label = fix.words(s);
    Some(
        small(t, &label, ButtonVariant::Secondary, phone)
            .label(format!("{label}: {name}"))
            .key(format!("crew-schedule-do-{}", run.run_id))
            .on_press(move |s: &mut State| fix.run(s)),
    )
}

/// Where the words of a phone's row start: past its face of 24 px.
const FACE_AND_GAP: f32 = 34.0;

/// What stands at the right edge of a row: on a phone one under the other.
pub(super) fn end(parts: impl IntoIterator<Item = El>, phone: bool) -> El {
    let out = if phone { col().items_end().gap(2.0) } else { row().items_center().gap(8.0) };
    out.shrink_by(0.0).children(parts)
}

/// The most letters of "Stopped by you" and its like that a phone has room for beside a name.
const BESIDE: usize = 16;

/// How a row's last words stand.
#[derive(Clone, Copy)]
pub(super) enum Edge {
    /// At the right edge of a pointer's window.
    Wide,
    /// At the right edge of a phone.
    Beside,
    /// Under the row's words, where a phone has no room beside them.
    Under,
}

impl Edge {
    pub(super) fn of(words: &str, phone: bool) -> Self {
        match phone {
            false => Self::Wide,
            true if words.chars().count() > BESIDE || page::is_small_phone() && !words.is_empty() => Self::Under,
            true => Self::Beside,
        }
    }
}

/// `line` with its right edge. The button that puts it right stands before the words there, so that
/// the words of all rows end under one another. On a phone it has a line of its own under them.
pub(super) fn ended(line: El, parts: impl IntoIterator<Item = El>, fix: Option<El>, edge: Edge) -> El {
    let line = match edge {
        Edge::Wide => return line.child(end(fix.into_iter().chain(parts), false)),
        Edge::Beside => line.child(end(parts, true)),
        Edge::Under => {
            let parts = row().w_full().pl(FACE_AND_GAP).mt(-6.0).pb(8.0).gap(8.0).items_center().flex_wrap().children(parts);
            col().w_full().radius(8.0).child(line).child(parts)
        }
    };
    match fix {
        Some(fix) => col().w_full().radius(8.0).child(line).child(row().w_full().pl(FACE_AND_GAP).pb(6.0).child(fix)),
        None => line,
    }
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
    let owner = Owner::of(s, slot.whose)?;
    let routine = s.crew_ui.routines.list.get(slot.routine);
    let still = || routine.and_then(|routine| whose::still(s, routine, slot.at)).map_or("Paused", |why| why.short());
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
            let (words, dot) = run_words(t, run, whose::who_ran(s, owner.name(), run));
            mark = dot;
            words
        }
        Went::Held | Went::AllDay { held: true, done: 0 } | Went::Often { held: true, done: 0 } => still().to_owned(),
        // Today's rows say it is still ahead; a later day's say how often it comes.
        Went::Later => {
            let cadence = routine.filter(|_| !today).and_then(|r| When::parse(&r.when).cadence());
            cadence.unwrap_or_else(|| "Later".to_owned())
        }
        Went::Often { done: 0, .. } => "Several times".to_owned(),
        Went::Often { done, .. } => times(done, cut(s)),
        Went::AllDay { .. } if routine.is_some_and(CrewRoutine::is_page) => {
            routine.and_then(|routine| page_words(s, routine)).unwrap_or_else(|| "Nothing yet".to_owned())
        }
        // The host counted these itself, so none can be missing.
        Went::AllDay { done, .. } => times(done, cut(s) && routine.is_none_or(|r| r.events_today.is_none())),
    };
    let at = match slot.went {
        Went::AllDay { .. } => "All day".to_owned(),
        _ => local_time::clock(slot.at),
    };
    let fix = match slot.went {
        Went::Run(run) => fix_button(s, t, run, slot.name, phone),
        _ => routine.and_then(|routine| {
            let key = format!("crew-schedule-page-{}", routine.id);
            pick(s, t, routine, phone).or_else(|| failing_fix(s, t, routine, &key, phone).filter(|_| routine.is_page()))
        }),
    };
    let label = format!("{at}, {}, {}, {words}", slot.name, owner.name());
    let who = routine.map_or_else(|| owner.name().to_owned(), |routine| who(owner, routine, true, phone));
    // A phone's row says when it runs under its name, so only today's have a time at the right, and
    // a later day's have words there only when it will not run.
    let held = matches!(slot.went, Went::Held | Went::Often { held: true, .. });
    let edge = match slot.went {
        // Its words say what it looks for, how often and between when, which takes the whole width.
        Went::AllDay { .. } if phone => Edge::Under,
        _ if !phone || today || held => Edge::of(&words, phone),
        _ => Edge::Beside,
    };
    let how = (!phone || today || held).then(|| word(t, words, mark, phone));
    let time = (phone && today).then(|| match slot.went {
        Went::AllDay { .. } => word(t, at.clone(), None, true),
        _ => time(t, at.clone(), true),
    });
    let out = ended(line(s, t, owner, slot.name, at, who, false, phone), time.into_iter().chain(how), fix, edge)
        .key(format!("crew-schedule-{key}"))
        .label(label);
    if let Some(routine) = routine {
        let id = routine.id.clone();
        return Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&id)));
    }
    // The routine was deleted since. What it did is in the chat.
    let Went::Run(RoutineRun { chat_id: Some(_), run_id, .. }) = slot.went else { return Some(out) };
    let run = run_id.clone();
    Some(match owner {
        Owner::Member(member) => {
            let id = member.id.clone();
            pressable(out, t).on_press(move |s: &mut State| s.open_crew_member(&id))
        }
        Owner::Group(group) => {
            let id = group.id.clone();
            pressable(out, t).on_press(move |s: &mut State| s.open_group_at_run(&id, &run))
        }
    })
}

/// **Edit** on a row of the week that says "Nobody answers".
pub(super) fn pick(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    whose::pick_button(s, t, routine, format!("crew-schedule-pick-{}", routine.id), phone)
}

pub(super) fn pressable(line: El, t: &Tokens) -> El {
    line.role("button").focusable(true).focus_ring(2.0, 0.0, t.colors.focus_ring).hover(t.colors.row_hover)
}

/// Whose it is. A phone's row has no time in front, so there it also says when: "Leo, every day at
/// 08:00". `dated` is for a row that stands under its day.
pub(super) fn who(owner: Owner, routine: &CrewRoutine, dated: bool, phone: bool) -> String {
    if !phone {
        let what = watch::beside_name(routine);
        return what.map_or_else(|| owner.name().to_owned(), |what| format!("{}, {what}", owner.name()));
    }
    let when = match When::parse(&routine.when) {
        When { repeat: Repeat::Once, at, .. } if dated => format!("once at {}", local_time::clock(at)),
        _ => inside(&when_words(routine)),
    };
    format!("{}, {when}", owner.name())
}

/// A schedule's words inside a sentence: "every day at 08:00", but "Mondays at 08:00".
fn inside(words: &str) -> String {
    let mut rest = words.chars();
    match rest.next() {
        Some(first) if !WEEKDAYS.iter().any(|day| words.starts_with(day)) => first.to_lowercase().chain(rest).collect(),
        _ => words.to_owned(),
    }
}

/// The time, the face, the routine's name and who runs it, or on a phone the face and the two under
/// each other. The caller adds what stands on the right.
#[allow(clippy::too_many_arguments)]
pub(super) fn line(s: &State, t: &Tokens, owner: Owner, name: &str, at: String, who: String, muted: bool, phone: bool) -> El {
    let c = &t.colors;
    let ink = if muted { c.muted_foreground } else { c.foreground };
    let name = |size: f32| {
        let name = text(name.to_owned()).font(sans(size, 400.0, 20.0)).color(ink).shrink().min_w(0.0);
        if phone { name.wrap().max_lines(2) } else { name.single_line().truncate_fade_width(FADE) }
    };
    let who = row_words(who, phone).color(c.muted_foreground);
    let face = |side: f32| owner.face(s, side, c.background);
    let out = row().w_full().gap(10.0).items_center().radius(8.0);
    if phone {
        let words = col().grow(1.0).min_w(0.0).child(name(15.0)).child(who.wrap());
        return out.min_h(56.0).py(6.0).child(face(24.0)).child(words);
    }
    let words = row().grow(1.0).min_w(0.0).gap(8.0).items_baseline().child(name(14.0)).child(who.single_line().shrink_by(0.0));
    out.min_h(ROW).child(time(t, at, false).w(60.0).min_w(60.0)).child(face(20.0)).child(words)
}

/// Which days, for a row with no slot of its own.
fn brief(routine: &CrewRoutine) -> String {
    if routine.is_event() { "All day".to_owned() } else { When::parse(&routine.when).brief() }
}

fn proposal_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    let owner = Owner::of(s, &routine.whose)?;
    let (open, look) = (routine.id.clone(), routine.id.clone());
    let look = small(t, "Check it", ButtonVariant::Secondary, phone)
        .label(format!("Check it: {}", routine.name))
        .key(format!("crew-schedule-look-{}", routine.id))
        .on_press(move |s: &mut State| s.open_routine(&look));
    let out = line(s, t, owner, &routine.name, brief(routine), who(owner, routine, false, phone), false, phone);
    let out = ended(out, None, Some(look), Edge::of("", phone))
        .key(format!("crew-schedule-proposal-{}", routine.id))
        .label(format!("Check {}, {}", routine.name, owner.name()));
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&open)))
}

/// How the page of an all-day row is at the last look, or that it cannot be read. The panel says why.
fn page_words(s: &State, routine: &CrewRoutine) -> Option<String> {
    if routine.is_failing() { Some(watch::cannot(routine).to_owned()) } else { stands_now(s, routine) }
}

/// A watch that turned itself off, with the way to begin it again.
fn over_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    let owner = Owner::of(s, &routine.whose)?;
    let words = watch::over_words(routine)?;
    let words = words.split(". ").next().unwrap_or(&words).to_owned();
    let again = watch::again_button(s, t, routine, &format!("crew-schedule-{}", routine.id), phone);
    let label = format!("Open {}, {}, {words}", routine.name, owner.name());
    let edge = Edge::of(&words, phone);
    let out = line(s, t, owner, &routine.name, String::new(), who(owner, routine, false, phone), true, phone);
    let out = ended(out, Some(word(t, words, None, phone)), Some(again), edge)
        .key(format!("crew-schedule-over-{}", routine.id))
        .label(label);
    let id = routine.id.clone();
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&id)))
}

fn paused_row(s: &State, t: &'static Tokens, routine: &CrewRoutine, phone: bool) -> Option<El> {
    let owner = Owner::of(s, &routine.whose)?;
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
    let out = line(s, t, owner, &routine.name, brief(routine), who(owner, routine, false, phone), true, phone)
        .key(format!("crew-schedule-paused-{}", routine.id))
        .label(format!("Open {}, {}", routine.name, owner.name()));
    Some(pressable(out, t).on_press(move |s: &mut State| s.open_routine(&open)).child(toggle))
}

/// Every routine under the member or the group it belongs to.
fn all_routines(s: &State, t: &'static Tokens, phone: bool) -> El {
    let list = &s.crew_ui.routines.list;
    let members = s.crew.members.iter().map(|m| (Owner::Member(m), &m.id, list.of(&m.id)));
    let groups = s.crew.groups.iter().map(|group| (Owner::Group(group), &group.id, list.of_group(&group.id)));
    let each = members.chain(groups).filter(|(_, _, routines)| !routines.is_empty());
    let each = each.map(|(owner, id, routines)| {
        let rows = routines.into_iter().map(|routine| routine_row(s, t, owner, routine, phone, false)).collect();
        // A teammate and a group can have the same id.
        let id = if owner.group().is_some() { format!("group-{id}") } else { id.clone() };
        let head = row().gap(8.0).items_center().child(owner.face(s, 20.0, t.colors.background)).child(
            text(owner.name().to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                .color(t.colors.foreground)
                .role("heading"),
        );
        col()
            .key(format!("crew-schedule-of-{id}"))
            .role("group")
            .label(owner.name().to_owned())
            .w_full()
            .gap(8.0)
            .child(head)
            .child(card(t, &format!("crew-schedule-card-{id}"), rows))
    });
    col().key("crew-schedule-all").w_full().gap(20.0).children(each)
}
