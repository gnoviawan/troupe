//! Today's routine columns (mockup 11): what runs next, and what finished today, hand-offs too. A
//! host without routines keeps the quiet lines.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_handoffs::finished;
use model::crew_routines::done_since;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::handoffs::Of;
use super::local_time;
use super::routine_parts::{FADE, hand_offs_failed, held, runs_failed, time};
use super::routines::RunsOf;
use crate::State;

const COMING_UP: usize = 3;
const DONE: usize = 4;

/// Beside the page on a desktop window, under it on a phone.
pub(super) fn columns(s: &State, t: &'static Tokens, phone: bool) -> El {
    let out = col()
        .key("crew-today-routines")
        .gap(22.0)
        .child(coming_up(s, t, phone))
        .child(done_today(s, t, phone))
        .children(super::done_alone_view::section(s, t, phone))
        // A phone shows this right under the ideas (`today`).
        .children((!phone).then(|| super::today_ideas::looking_around(s, t, false)).flatten());
    if phone {
        out.w_full().pb(16.0)
    } else {
        // An expanded "Done today" is longer than a window; it scrolls beside the page.
        out.w(308.0)
            .min_h(0.0)
            .pr(48.0)
            .pt(140.0)
            .pb(24.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .thin_bar(t)
    }
}

fn member<'a>(s: &'a State, id: &str) -> Option<&'a CrewMemberView> {
    s.crew.members.iter().find(|m| m.id == id)
}

pub(super) fn section(t: &Tokens, key: &str, title: &str, count: usize, phone: bool) -> El {
    let mut head = row().w_full().gap(8.0).items_center().pb(6.0).child(
        text(title.to_owned())
            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
            .color(t.colors.foreground)
            .role("heading"),
    );
    if count > 0 {
        head = head.child(time(t, count.to_string(), phone));
    }
    col().key(key.to_owned()).w_full().child(head)
}

fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

pub(super) fn line(s: &State, t: &'static Tokens, key: String, m: &CrewMemberView, words: String, at: String, phone: bool) -> El {
    let c = &t.colors;
    row()
        .key(key)
        .role("button")
        .label(format!("{}: {words}, {at}", m.name))
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still))
        .child(
            text(words)
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(c.secondary_foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(time(t, at, phone))
}

fn coming_up(s: &State, t: &'static Tokens, phone: bool) -> El {
    section(t, "crew-today-coming-up", "Coming up", 0, phone).children(coming_up_rows(s, t, phone))
}

/// The next runs, or one line on why there are none.
pub(super) fn coming_up_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let now = crate::ids::now_ms() as i64;
    let rows: Vec<El> = s
        .crew_ui
        .routines
        .list
        .coming_up(now, COMING_UP, |id, at| member(s, id).is_none() || held(s, id, at))
        .into_iter()
        .filter_map(|(at, routine)| {
            let m = member(s, &routine.member_id)?;
            let id = routine.id.clone();
            let key = format!("crew-today-slot-{id}-{at}");
            let row = line(s, t, key, m, routine.name.clone(), local_time::slot(at, now), phone);
            Some(row.on_press(move |s: &mut State| s.open_routine(&id)))
        })
        .collect();
    if rows.is_empty() {
        let paused = !s.crew_ui.routines.list.coming_up(now, 1, |id, _| member(s, id).is_none()).is_empty();
        let crew = u64::try_from(now).is_ok_and(|now| s.crew.paused_at(now));
        let words = match (paused, crew) {
            (false, _) => "Nothing scheduled yet.",
            (true, true) => "Nothing runs while your crew is paused.",
            (true, false) => "Everyone with a routine coming up is paused.",
        };
        return vec![quiet(t, words, phone)];
    }
    rows
}

/// A line of Done today.
struct Done<'a> {
    at: i64,
    id: &'a str,
    member: &'a CrewMemberView,
    words: String,
    /// The group it was done in. Else a press opens the member's chat.
    group: Option<&'a str>,
}

fn done_rows(s: &State, now: f64) -> Vec<Done<'_>> {
    let midnight = crate::ids::day_start(now) as i64;
    let runs = s.crew_ui.routines.runs(&RunsOf::Today).map_or(&[][..], |runs| runs.rows.as_slice());
    // Work of a member who left has no row here, so it does not count or fill the list.
    let ran = done_since(runs, midnight).into_iter().filter_map(|run| {
        let member = member(s, &run.member_id)?;
        let words = match run.summary.as_deref().map(str::trim).filter(|words| !words.is_empty()) {
            Some(summary) => summary.to_owned(),
            None => format!("{} ran {}", member.name, run.routine_name),
        };
        Some(Done { at: run.at(), id: &run.run_id, member, words, group: None })
    });
    // What a routine's run handed off is part of that run's own line.
    let ran_turn = |turn: &str| turn.strip_prefix("routine-").is_some_and(|id| runs.iter().any(|run| run.run_id == id));
    let handed = finished(s.crew_ui.hand_offs.rows(&Of::Everyone), midnight, ran_turn).into_iter().filter_map(|done| {
        let member = member(s, done.member())?;
        let group = done.group_id().filter(|id| s.group_named(id).is_some());
        Some(Done { at: done.at, id: done.id(), member, words: done.title(), group })
    });
    let mut rows: Vec<Done<'_>> = ran.chain(handed).collect();
    rows.sort_by_key(|done| std::cmp::Reverse(done.at));
    rows
}

fn done_today(s: &State, t: &'static Tokens, phone: bool) -> El {
    let ui = &s.crew_ui.routines;
    let done = done_rows(s, crate::ids::now_ms());
    let mut out = section(t, "crew-today-done", "Done today", done.len(), phone);
    let runs_missing = ui.runs(&RunsOf::Today).is_some_and(|runs| runs.failed);
    let handed_missing = s.crew_ui.hand_offs.failed(&Of::Everyone);
    if runs_missing {
        out = out.child(runs_failed(t, "crew-today-done-failed", RunsOf::Today, phone));
    }
    if handed_missing {
        out = out.child(hand_offs_failed(t, "crew-today-done-hand-offs-failed", phone));
    }
    if done.is_empty() && !runs_missing && !handed_missing {
        return out.child(quiet(t, "Nothing yet. What your crew finishes shows up here.", phone));
    }
    let shown = if ui.done_all { done.len() } else { DONE };
    for row in done.iter().take(shown) {
        let key = format!("crew-today-done-{}", row.id);
        let line = line(s, t, key, row.member, row.words.clone(), local_time::clock(row.at), phone);
        out = out.child(match row.group.map(str::to_owned) {
            Some(id) => line.on_press(move |s: &mut State| s.open_crew_page(CrewPage::Group { id: id.clone() })),
            None => {
                let id = row.member.id.clone();
                line.on_press(move |s: &mut State| s.open_crew_member(&id))
            }
        });
    }
    let more = done.len().saturating_sub(shown);
    if more > 0 {
        out = out.child(
            row().w_full().pl(20.0).child(
                Button::new(format!("Show {more} more"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("crew-today-done-more")
                    .min_h(if phone { 44.0 } else { 36.0 })
                    .on_press(|s: &mut State| s.crew_ui.routines.done_all = true),
            ),
        );
    }
    out
}
