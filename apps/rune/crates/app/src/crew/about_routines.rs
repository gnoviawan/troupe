//! The Routines tab (mockup 29): what the member does on their own, the sentence box that asks
//! them for another, and what ran lately. The phone's About page shows the list on its own (68).

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, RoutineRun, RunStatus, Status, UNSUPPORTED};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};
use ui::settings::{card, empty_state};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::section_meta;
use crate::State;
use crate::crew::local_time;
use crate::crew::routine_app::{Fix, count_today, failing_line};
use crate::crew::routine_ask::ask;
use crate::crew::routine_parts::{FADE, paused_note, routine_line, runs_failed, short_line, time, try_again};
use crate::crew::routines::RunsOf;

/// Overlay key of a row's menu.
const ROW_MENU: &str = "crew-routine-menu";

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let list = &s.crew_ui.routines.list;
    let count = list.count(&m.id).filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default();
    let mut body = Vec::new();
    match &list.status {
        Status::Unsupported => body.push(empty_state(
            t,
            "crew-routines-unsupported",
            "CalendarClock",
            UNSUPPORTED,
            "Update the server this client connects to, then try again.",
            Some(try_again(t)),
        )),
        Status::Error(message) => body.push(empty_state(
            t,
            "crew-routines-error",
            "AlertTriangle",
            "Could not read the routines",
            message,
            Some(try_again(t)),
        )),
        Status::Loading => body.push(card(t, "crew-routines-loading", vec![quiet(t, "Loading the routines…", phone)])),
        Status::Ready => {
            body.extend(paused_note(s, t, m, phone));
            body.push(rows(s, t, m, phone, true));
            body.push(ask(s, t, m, phone, None));
            row_menu(s, t, layer);
        }
    }
    let mut out = vec![section_meta(
        t,
        "crew-routines",
        "Routines",
        &count,
        &format!("{} starts work on their own at these times, even when Troupe is closed on your phone.", m.name),
        body,
    )];
    if list.status == Status::Ready
        && let Some(runs) = s.crew_ui.routines.runs(&RunsOf::Member(m.id.clone()))
        && (runs.failed || !runs.rows.is_empty())
    {
        let failed = runs
            .failed
            .then(|| runs_failed(t, "crew-routine-runs-failed", RunsOf::Member(m.id.clone()), phone));
        let rows = runs.rows.iter().map(|run| run_row(s, t, m, run, phone));
        out.push(section_meta(
            t,
            "crew-routine-runs",
            "Recent runs",
            "",
            "",
            vec![col().key("crew-routine-runs-list").w_full().children(failed).children(rows)],
        ));
    }
    out
}

/// The phone's About page: the routines and their switches, under the job (68). Nothing until
/// the host has answered with at least one.
pub(super) fn phone_list(s: &State, t: &'static Tokens, m: &CrewMemberView) -> Option<El> {
    s.crew_ui.routines.list.count(&m.id).filter(|n| *n > 0)?;
    // The design's phone groups have a small muted title, not a settings heading.
    let title = text("Routines").font(sans(13.0, 400.0, 24.0)).color(t.colors.muted_foreground).role("heading");
    Some(
        col()
            .key("crew-about-phone-routines")
            .role("group")
            .label("Routines")
            .w_full()
            .gap(6.0)
            .child(row().w_full().px(4.0).child(title))
            .child(rows(s, t, m, true, false)),
    )
}

fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    row().w_full().min_h(52.0).px(14.0).py(8.0).items_center().child(
        text(words.to_owned())
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
            .color(t.colors.muted_foreground)
            .wrap(),
    )
}

fn rows(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, full: bool) -> El {
    let mine = s.crew_ui.routines.list.of(&m.id);
    if mine.is_empty() {
        return card(t, "crew-routines-empty", vec![quiet(t, "No routines yet.", phone)]);
    }
    let rows = mine.into_iter().map(|routine| routine_row(s, t, m, routine, phone, full)).collect();
    card(t, if full { "crew-routines-card" } else { "crew-about-phone-routines-card" }, rows)
}

/// `full` adds the icon and the menu; the phone's short list is words and a switch.
pub(in crate::crew) fn routine_row(s: &State, t: &'static Tokens, m: &CrewMemberView, routine: &CrewRoutine, phone: bool, full: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let locked = s.routines_locked();
    let id = routine.id.clone();
    let count = count_today(s, routine);
    let line = if routine.proposed {
        "Check before it's on".to_owned()
    } else if full {
        routine_line(s, m, routine)
    } else {
        short_line(s, m, routine)
    };
    let ink = if routine.proposed {
        c.warning
    } else if routine.unseen_failures > 0 && count.is_none() && (routine.enabled || routine.spent(crate::ids::now_ms() as i64)) {
        c.destructive
    } else {
        c.muted_foreground
    };
    let (name_size, line_size) = if phone { (15.0, 13.0) } else { (12.0, 12.0) };
    let line = text(line)
        .key(format!("crew-routine-line-{id}"))
        .font(sans(line_size, 400.0, if phone { 18.0 } else { 16.0 }))
        .color(ink);
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(routine.name.clone())
                .font(sans(name_size, if phone { 400.0 } else { 500.0 }, if phone { 24.0 } else { 16.0 }))
                .color(c.foreground)
                .single_line()
                .truncate_fade_width(FADE),
        )
        .child(if full && count.is_some() {
            // The count comes last, after words that can fill a line or two.
            line.wrap().max_lines(3)
        } else {
            line.single_line().truncate_fade_width(FADE)
        })
        .children(failing_line(s, t, m, routine, &format!("crew-routine-failing-{id}"), phone));
    let open_id = id.clone();
    let mut out = row()
        .key(format!("crew-routine-{id}"))
        .role("button")
        .label(format!("Open {}", routine.name))
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .w_full()
        .min_h(if phone { 58.0 } else { 52.0 })
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .on_press(move |s: &mut State| s.open_routine(&open_id));
    if full {
        let glyph = if routine.is_event() { &i::INBOX } else { &i::CALENDAR_CLOCK };
        out = out.child(icon(glyph, 16.0).color(c.muted_foreground).a11y_hidden());
    }
    out = out.child(words);
    if full {
        let menu_id = id.clone();
        out = out.child(
            Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {}", routine.name), ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .rest_ink(c.muted_foreground)
                .disabled(locked)
                .build(t)
                .key(format!("crew-routine-more-{id}"))
                .on_press(move |s: &mut State| s.crew_ui.routines.menu = Some(menu_id.clone())),
        );
    }
    if routine.proposed {
        let look = id.clone();
        return out.child(
            Button::new("Look")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("crew-routine-look-{id}"))
                .min_h(if phone { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.edit_routine(&look)),
        );
    }
    let on = ui.switch_on(routine);
    let toggle = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(routine.name.clone())
        .disabled(locked || ui.switching(&id))
        .build(t)
        .key(format!("crew-routine-switch-{id}"));
    out.child(if locked || ui.switching(&id) {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| s.set_routine_enabled(&id, !on))
    })
}

fn row_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(id) = &s.crew_ui.routines.menu else { return };
    let (run, edit, seen, delete) = (id.clone(), id.clone(), id.clone(), id.clone());
    let routine = s.crew_ui.routines.list.get(id);
    let proposed = routine.is_none_or(|r| r.proposed);
    let mut menu = Menu::new(ROW_MENU)
        .name("Routine")
        .open(true)
        .on_close(|s: &mut State| s.crew_ui.routines.menu = None)
        .item(MenuItem::new("Run now").disabled(proposed).on_select(move |s: &mut State| s.run_routine(&run)))
        .item(MenuItem::new("Edit").on_select(move |s: &mut State| s.edit_routine(&edit)));
    if routine.is_some_and(|r| r.unseen_failures > 0) {
        menu = menu.item(MenuItem::new("Clear failure").on_select(move |s: &mut State| s.mark_failures_seen(&seen)));
    }
    menu.separator()
        .item(MenuItem::new("Delete").destructive().on_select(move |s: &mut State| {
            s.crew_ui.routines.menu = None;
            s.crew_ui.routines.delete = Some(delete.clone());
        }))
        .overlay(t, layer, &format!("crew-routine-more-{id}"));
}

fn run_row(s: &State, t: &'static Tokens, m: &CrewMemberView, run: &RoutineRun, phone: bool) -> El {
    let c = &t.colors;
    let id = &run.run_id;
    let (glyph, ink) = match run.status {
        RunStatus::Succeeded => (&i::CIRCLE_CHECK, c.success),
        RunStatus::Failed => (&i::XCIRCLE, c.destructive),
        RunStatus::Running => (&i::CIRCLE_DASHED, c.muted_foreground),
        _ => (&i::CIRCLE_MINUS, c.muted_foreground),
    };
    let fix = Fix::of(s, run);
    let result = run.with_items(run.result(&m.name, local_time::clock));
    let member = m.id.clone();
    let out = row()
        .key(format!("crew-routine-run-{id}"))
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .child(icon(glyph, 14.0).color(ink).a11y_hidden())
        .child(
            text(format!("{} · {result}", run.routine_name))
                .key(format!("crew-routine-run-line-{id}"))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(c.secondary_foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(time(t, local_time::ended(run.at(), crate::ids::now_ms() as i64), phone));
    // A run that never reached the chat has nothing to open.
    if fix.is_none() && run.chat_id.is_none() {
        return out;
    }
    out.child(
        Button::new(fix.as_ref().map_or_else(|| "Open".to_owned(), |fix| fix.words(s)))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .build(t)
            .key(format!("crew-routine-run-open-{id}"))
            .min_h(if phone { 44.0 } else { 28.0 })
            .on_press(move |s: &mut State| match &fix {
                Some(fix) => fix.run(s),
                None => s.open_member_here(&member),
            }),
    )
}
