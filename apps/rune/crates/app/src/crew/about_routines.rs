//! The Routines tab (mockup 29): what the member does on their own, the sentence box that asks
//! them for another, and what ran lately. The phone's About page shows the list on its own (68).

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, MAX_ASK_BYTES, RoutineRun, RunStatus, Status, UNSUPPORTED, clip_bytes};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{FieldMenu, Menu, MenuItem};
use ui::paint::shadows;
use ui::settings::{card, empty_state};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Switch, SwitchSize};

use super::section_meta;
use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::local_time;
use crate::crew::routine_parts::{FADE, paused_note, routine_line, runs_failed, short_line, time};
use crate::crew::routines::{AskNote, RunsOf};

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
            body.push(ask(s, t, m, phone));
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
        let rows = runs.rows.iter().map(|run| run_row(t, m, run, phone));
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

fn try_again(t: &'static Tokens) -> El {
    Button::new("Try again")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key("crew-routines-retry")
        .min_h(32.0)
        .on_press(|s: &mut State| s.retry_routines())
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
fn routine_row(s: &State, t: &'static Tokens, m: &CrewMemberView, routine: &CrewRoutine, phone: bool, full: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let locked = s.routines_locked();
    let id = routine.id.clone();
    let line = if routine.proposed {
        "Check before it's on".to_owned()
    } else if full {
        routine_line(s, m, routine)
    } else {
        short_line(s, m, routine)
    };
    let ink = if routine.proposed {
        c.warning
    } else if routine.unseen_failures > 0 && (routine.enabled || routine.spent(crate::ids::now_ms() as i64)) {
        c.destructive
    } else {
        c.muted_foreground
    };
    let (name_size, line_size) = if phone { (15.0, 13.0) } else { (12.0, 12.0) };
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
        .child(
            text(line)
                .key(format!("crew-routine-line-{id}"))
                .font(sans(line_size, 400.0, if phone { 18.0 } else { 16.0 }))
                .color(ink)
                .single_line()
                .truncate_fade_width(FADE),
        );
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

/// The sentence box: a raised one-line field over a foot that says what happens to it.
fn ask(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.routines;
    let sending = ui.ask_note == Some(AskNote::Sending);
    let locked = s.routines_locked() || sending;
    let size = if phone { 15.0 } else { 14.0 };
    let (submit, send, new) = (m.id.clone(), m.id.clone(), m.id.clone());
    let field = Input::new(&ui.ask)
        .label(format!("Tell {} what to do and when", m.name))
        .placeholder("Every Friday at 17:00, send me a summary of the week")
        .coarse(phone)
        .disabled(locked)
        .build(t)
        .key("crew-routine-ask")
        .grow(1.0)
        .min_w(0.0)
        .px(0.0)
        .fill(c.popover.alpha(0.0))
        .border(0.0, c.border)
        .hover_border(c.popover.alpha(0.0))
        .focus_within_ring(0.0, 0.0, c.focus_ring)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.routines.ask)
        .on_input_change(|s: &mut State, _| {
            let ask = &mut s.crew_ui.routines.ask;
            let clipped = clip_bytes(&ask.text, MAX_ASK_BYTES);
            if clipped.len() != ask.text.len() {
                let clipped = clipped.to_owned();
                ask.amend_text(clipped);
            }
        })
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| s.ask_for_routine(&submit));
    let card = shadows(
        row()
            .key("crew-routine-ask-card")
            .w_full()
            .pl(16.0)
            .pr(10.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .radius(20.0)
            .fill(c.popover)
            .child(field)
            .child(
                Button::icon_only(&i::ARROW_UP, format!("Send to {}", m.name), ButtonSize::IconSm)
                    .variant(ButtonVariant::Composer)
                    .disabled(locked || ui.ask.text.trim().is_empty())
                    .build(t)
                    .key("crew-routine-ask-send")
                    .on_press(move |s: &mut State| s.ask_for_routine(&send)),
            ),
        &t.shadows.shadow_control,
    );
    let (foot, ink) = match &ui.ask_note {
        None => (format!("Say when and what. {} sets it up and shows it to you first.", m.name), c.muted_foreground),
        Some(AskNote::Sending) => (format!("Sending to {}…", m.name), c.muted_foreground),
        Some(AskNote::Sent) => {
            (format!("Sent to {}. You'll check it here before it's on.", m.name), c.muted_foreground)
        }
        Some(AskNote::Failed(why)) => (why.clone(), c.destructive),
    };
    // The member may answer with a question instead of a routine: that is in the chat.
    let chat = (ui.ask_note == Some(AskNote::Sent)).then(|| {
        let member = m.id.clone();
        Button::new("Open chat")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .build(t)
            .key("crew-routine-ask-open")
            .min_h(if phone { 44.0 } else { 28.0 })
            .on_press(move |s: &mut State| s.open_crew_member(&member))
    });
    let foot = row()
        .w_full()
        .min_h(36.0)
        .pl(16.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            text(foot)
                .key("crew-routine-ask-note")
                .role("status")
                .font(sans(size - 2.0, 400.0, 18.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(180.0),
        )
        .children(chat)
        .child(
            Button::new("Set it up yourself")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .disabled(s.routines_locked())
                .build(t)
                .key("crew-routine-new")
                .min_h(if phone { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.new_routine(&new)),
        );
    col()
        .key("crew-routine-ask-box")
        .w_full()
        .radius(20.0)
        .border(0.5, c.border)
        .fill(c.muted)
        .child(card)
        .child(foot)
}

fn run_row(t: &'static Tokens, m: &CrewMemberView, run: &RoutineRun, phone: bool) -> El {
    let c = &t.colors;
    let id = &run.run_id;
    let (glyph, ink) = match run.status {
        RunStatus::Succeeded => (&i::CIRCLE_CHECK, c.success),
        RunStatus::Failed => (&i::XCIRCLE, c.destructive),
        RunStatus::Running => (&i::CIRCLE_DASHED, c.muted_foreground),
        _ => (&i::CIRCLE_MINUS, c.muted_foreground),
    };
    let fix = run.signed_out_app().is_some();
    let member = m.id.clone();
    let out = row()
        .key(format!("crew-routine-run-{id}"))
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .child(icon(glyph, 14.0).color(ink).a11y_hidden())
        .child(
            text(format!("{} · {}", run.routine_name, run.result(&m.name, local_time::clock)))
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
    if !fix && run.chat_id.is_none() {
        return out;
    }
    out.child(
        Button::new(if fix { "Fix" } else { "Open" })
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .build(t)
            .key(format!("crew-routine-run-open-{id}"))
            .min_h(if phone { 44.0 } else { 28.0 })
            .on_press(move |s: &mut State| {
                if fix {
                    s.select_about_tab(AboutTab::Abilities);
                } else {
                    s.open_crew_member(&member);
                }
            }),
    )
}
