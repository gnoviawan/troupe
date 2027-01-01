//! The Routines tab (mockup 29): what a member does without being asked, the sentence box for
//! another, and what ran lately. The phone's About page shows the list on its own (68).

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, RoutineRun, RunStatus, Status};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::rows::{blank, button, older, part, says};
use crate::State;
use crate::crew::local_time;
use crate::crew::routine_app::{Fix, failing_fix, failing_words, stands_now, told_by_row, watch};
use crate::crew::routine_ask::ask;
use crate::crew::routine_parts::{FADE, paused_note, routine_line, row_words, runs_failed, short_line, time, with_items};
use crate::crew::routines::RunsOf;
use crate::crew::routines::who::AskTo;
use crate::crew::routines::whose::Owner;

/// Where the words of a routine's row start: past its icon.
const ICON_AND_GAP: f32 = 28.0;

/// Overlay key of a row's menu.
const ROW_MENU: &str = "crew-routine-menu";

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let list = &s.crew_ui.routines.list;
    let count = list.count(&m.id).filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default();
    let mut body = Vec::new();
    let again = |label| button(t, "crew-routines-retry", label, phone, false, State::retry_routines);
    match &list.status {
        Status::Unsupported => {
            let it = format!("give {} routines", m.name);
            body.push(older(s, t, "crew-routines-unsupported", &i::CALENDAR_CLOCK, &it, phone, again("Check again")));
        }
        Status::Error(why) => {
            let why = if s.crew.detailed { why.as_str() } else { "Your computer did not answer." };
            let title = "Could not read the routines";
            body.push(blank(t, "crew-routines-error", &i::ALERT_TRIANGLE, title, why, phone, Some(again("Try again"))));
        }
        Status::Loading => {
            body.push(card(t, "crew-routines-loading", vec![says(t, "loading", "Loading the routines…", phone)]));
        }
        Status::Ready => {
            body.extend(paused_note(s, t, m, phone));
            body.push(rows(s, t, m, phone, true));
            body.push(ask(s, t, &AskTo::member(m), phone, None));
            row_menu(s, t, phone, layer);
        }
    }
    let mut out = vec![part(
        t,
        phone,
        "crew-routines",
        "Routines",
        &count,
        &format!("{} starts these without being asked, also when Troupe is closed on your phone.", m.name),
        body,
    )];
    if list.status == Status::Ready
        && let Some(runs) = s.crew_ui.routines.runs(&RunsOf::Member(m.id.clone()))
    {
        let failed = runs.failed.then(|| {
            let line = runs_failed(t, "crew-routine-runs-failed", RunsOf::Member(m.id.clone()), phone);
            row().w_full().px(14.0).child(line.grow(1.0).min_w(0.0))
        });
        // What a routine's row above says is not news a second time.
        let told = runs.rows.iter().filter(|run| !told_by_row(s, run)).map(|run| run_row(s, t, m, run, phone));
        let rows: Vec<El> = failed.into_iter().chain(told).collect();
        if !rows.is_empty() {
            out.push(part(
                t,
                phone,
                "crew-routine-runs",
                "Recent runs",
                "",
                "",
                vec![card(t, "crew-routine-runs-list", rows)],
            ));
        }
    }
    out
}

/// The phone's Job tab: the routines and their switches (68). Nothing until the host has answered
/// with at least one.
pub(super) fn phone_list(s: &State, t: &'static Tokens, m: &CrewMemberView) -> Option<El> {
    s.crew_ui.routines.list.count(&m.id).filter(|n| *n > 0)?;
    Some(part(t, true, "crew-about-phone-routines", "Routines", "", "", vec![rows(s, t, m, true, false)]))
}

fn rows(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, full: bool) -> El {
    let mine = s.crew_ui.routines.list.of(&m.id);
    if mine.is_empty() {
        return card(t, "crew-routines-empty", vec![says(t, "none", "No routines yet.", phone)]);
    }
    let rows = mine.into_iter().map(|routine| routine_row(s, t, m.into(), routine, phone, full)).collect();
    card(t, if full { "crew-routines-card" } else { "crew-about-phone-routines-card" }, rows)
}

/// `full` adds the icon and the menu; the phone's short list is words and a switch.
pub(in crate::crew) fn routine_row(s: &State, t: &'static Tokens, owner: Owner, routine: &CrewRoutine, phone: bool, full: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let locked = s.routines_locked();
    let id = routine.id.clone();
    let failing = format!("crew-routine-failing-{id}");
    let stands = stands_now(s, routine);
    let line = if routine.proposed {
        "Check before it's on".to_owned()
    } else if full {
        routine_line(s, owner, routine)
    } else {
        short_line(s, owner, routine)
    };
    // Why its page cannot be read is said under the line.
    let told = stands.is_some() || routine.is_page() && routine.is_failing();
    let ink = if routine.proposed {
        c.warning
    } else if routine.unseen_failures > 0 && !told && (routine.enabled || routine.spent(crate::ids::now_ms() as i64)) {
        c.destructive
    } else {
        c.muted_foreground
    };
    let size = if phone { 15.0 } else { 12.0 };
    let line = row_words(line, phone).key(format!("crew-routine-line-{id}")).color(ink);
    let name = text(routine.name.clone()).font(sans(size, if phone { 400.0 } else { 500.0 }, if phone { 20.0 } else { 16.0 })).color(c.foreground);
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(if phone { 2.0 } else { 0.0 })
        .child(if phone { name.wrap().max_lines(2) } else { name.single_line().truncate_fade_width(FADE) })
        .child(if phone {
            // The end of it is how the routine stands, so none of it is cut.
            line.wrap()
        } else if full && (stands.is_some() || routine.is_page()) {
            // How it stands comes last, after words that can fill a line or two.
            line.wrap().max_lines(3)
        } else {
            line.single_line().truncate_fade_width(FADE)
        })
        .children((!phone).then(|| failing_words(s, t, owner, routine, &failing, false)).flatten());
    let open_id = id.clone();
    let whole = col()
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
        .gap(4.0)
        .justify_center()
        .on_press(move |s: &mut State| s.open_routine(&open_id));
    let mut out = row().w_full().gap(12.0).items_center();
    if full {
        out = out.child(icon(watch::glyph(routine), 16.0).color(c.muted_foreground).a11y_hidden());
    }
    out = out.child(words);
    if !phone {
        out = out.children(failing_fix(s, t, routine, &failing, false));
    }
    if full {
        let menu_id = id.clone();
        let side = if phone { 44.0 } else { 24.0 };
        out = out.child(
            Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {}", routine.name), ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .rest_ink(c.muted_foreground)
                .disabled(locked)
                .build(t)
                .key(format!("crew-routine-more-{id}"))
                .min_w(side)
                .min_h(side)
                .on_press(move |s: &mut State| s.crew_ui.routines.menu = Some(menu_id.clone())),
        );
    }
    if routine.proposed {
        let look = id.clone();
        let look = button(t, format!("crew-routine-look-{id}"), "Check it", phone, false, move |s| s.edit_routine(&look));
        return whole.child(out.child(look));
    }
    if routine.is_over() {
        let again = watch::again_button(s, t, routine, &format!("crew-routine-{id}"), phone);
        // A phone has no room for it beside the words, as for the button that puts one right.
        return if phone {
            let start = if full { ICON_AND_GAP } else { 0.0 };
            whole.child(out).child(row().w_full().pl(start).pb(4.0).child(again))
        } else {
            whole.child(out.child(again))
        };
    }
    let on = ui.switch_on(routine);
    let toggle = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(routine.name.clone())
        .disabled(locked || ui.switching(&id))
        .build(t)
        .key(format!("crew-routine-switch-{id}"));
    // Between the icon and the switch a phone has no room for the reason and its button.
    let below = phone.then(|| failing_words(s, t, owner, routine, &failing, true)).flatten().map(|why| {
        let fix = failing_fix(s, t, routine, &failing, true);
        col()
            .w_full()
            .pl(if full { ICON_AND_GAP } else { 0.0 })
            .gap(8.0)
            .child(why)
            .children(fix.map(|fix| row().w_full().pb(4.0).child(fix)))
    });
    let out = out.child(if locked || ui.switching(&id) {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| s.set_routine_enabled(&id, !on))
    });
    whole.child(out).children(below)
}

fn row_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(id) = &s.crew_ui.routines.menu else { return };
    let (run, edit, seen, delete) = (id.clone(), id.clone(), id.clone(), id.clone());
    let routine = s.crew_ui.routines.list.get(id);
    let proposed = routine.is_none_or(|r| r.proposed);
    let mut menu = Menu::new(ROW_MENU)
        .name("Routine")
        .touch(phone)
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
    let stopped = run.status == RunStatus::Cancelled;
    let mark = match run.status {
        RunStatus::Succeeded => icon(&i::CIRCLE_CHECK, 14.0).color(c.success),
        RunStatus::Failed => icon(&i::XCIRCLE, 14.0).color(c.destructive),
        RunStatus::Running => icon(&i::CIRCLE_DASHED, 14.0).color(c.muted_foreground),
        // Nothing went wrong: the person stopped it.
        RunStatus::Cancelled => el().size(6.0, 6.0).radius(3.0).fill(c.muted_foreground),
        _ => icon(&i::CIRCLE_MINUS, 14.0).color(c.muted_foreground),
    };
    // As wide as the glyph of a routine, so both lists of the page start their words on one line.
    let mark = row().size(16.0, 16.0).shrink_by(0.0).items_center().justify_center().child(mark);
    let fix = Fix::of(s, run);
    let result = if stopped { "Stopped by you".to_owned() } else { with_items(s, run, run.result(m.name.as_str(), local_time::clock)) };
    let line = |words: String| row_words(words, phone);
    let key = format!("crew-routine-run-line-{id}");
    let ended = local_time::ended(run.at(), crate::ids::now_ms() as i64);
    let words = if phone {
        // Beside the name there is no room for how it went and when.
        let name = line(run.routine_name.clone()).color(c.secondary_foreground).wrap().max_lines(2);
        col().child(name).child(line(format!("{result} · {ended}")).key(key).color(c.muted_foreground).wrap().max_lines(3))
    } else {
        let words = line(format!("{} · {result}", run.routine_name)).key(key).color(c.secondary_foreground);
        words.single_line().truncate_fade_width(FADE)
    };
    let out = row()
        .key(format!("crew-routine-run-{id}"))
        .w_full()
        .min_h(if phone { 52.0 } else { 44.0 })
        .px(14.0)
        .py(4.0)
        .gap(12.0)
        .items_center()
        .child(mark.a11y_hidden())
        .child(words.grow(1.0).min_w(0.0))
        .children((!phone).then(|| time(t, ended, false)));
    // A run that never reached the chat has nothing to open.
    if fix.is_none() && run.chat_id.is_none() {
        return out;
    }
    let label = fix.as_ref().map_or_else(|| "Open".to_owned(), |fix| fix.words(s));
    let member = m.id.clone();
    out.child(button(t, format!("crew-routine-run-open-{id}"), &label, phone, false, move |s| match &fix {
        Some(fix) => fix.run(s),
        None => s.open_member_here(&member),
    }))
}
