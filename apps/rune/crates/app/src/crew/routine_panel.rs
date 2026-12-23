//! The routine panel (mockup 35): what it does, whether it is on, how its last runs went, and
//! the way to delete it. A side pane on a desktop window, the whole window on a phone.

use model::crew::CrewMemberView;
use model::crew_routines::{CrewRoutine, Missed, RoutineRun, RunStatus};
use rune::{El, col, el, row, text};
use serde_json::json;
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant, Sheet};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::local_time;
use super::routine_app::{count_today, failing_line};
use super::routine_commands::run_now;
use super::routine_parts::{
    MISSED_LABELS, choices, last_failure, missed_at, paused_note, picker, runs_failed, time, when_words,
};
use super::routines::RunsOf;
use crate::State;

const WIDTH: f32 = 420.0;
const MISSED: &str = "crew-routine-panel-missed";

pub(super) fn close(s: &mut State) {
    s.crew_ui.routines.panel = None;
    s.crew_ui.routines.delete = None;
    s.close(MISSED);
}

pub(super) fn build(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>, menus: &mut Vec<El>) {
    let ui = &s.crew_ui.routines;
    let Some(routine) = ui.panel.as_ref().and_then(|id| ui.list.get(id)) else { return };
    let Some(member) = s.crew.members.iter().find(|m| m.id == routine.member_id) else { return };
    let touch = phone.is_some();
    let delete = routine.id.clone();
    let rail = if s.layout.record.rail_expanded {
        s.layout.record.rail_width as f32
    } else {
        ui::shell::COLLAPSED_RAIL
    };
    Sheet::new("crew-routine-panel", "Routine")
        .pane(phone.map_or(WIDTH, |window| window.0))
        // The design dims the page's content, not the rail or the title bar.
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .child(about(s, t, routine, member, touch))
        .child(asleep(s, t, routine, touch, menus))
        .child(last_runs(s, t, routine, member, touch))
        .footer(
            Button::new("Delete routine")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .ink(t.colors.destructive)
                .disabled(s.routines_locked())
                .build(t)
                .key("crew-routine-panel-delete")
                .min_h(if touch { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.crew_ui.routines.delete = Some(delete.clone())),
        )
        .open(true)
        .on_close(close)
        .build(t, layer);
}

/// Asked from the panel or a row's menu.
pub(super) fn delete_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let ui = &s.crew_ui.routines;
    let Some(routine) = ui.delete.as_ref().and_then(|id| ui.list.get(id)) else { return };
    ConfirmDialog::new(
        "crew-routine-delete",
        format!("Delete {}?", routine.name),
        "It won't run again. What it already did stays in the chat.",
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Delete routine")
    .open(true)
    .on_cancel(|s: &mut State| s.crew_ui.routines.delete = None)
    .on_confirm(|s: &mut State| s.delete_routine())
    .build(t, layer);
}

fn section(t: &Tokens, key: &str) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .px(20.0)
        .py(16.0)
        .gap(10.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border)
}

fn heading(t: &Tokens, words: &str, touch: bool) -> El {
    text(words.to_owned()).font(sans(if touch { 13.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground)
}

fn about(s: &State, t: &'static Tokens, routine: &CrewRoutine, m: &CrewMemberView, touch: bool) -> El {
    let c = &t.colors;
    let locked = s.routines_locked();
    let ui = &s.crew_ui.routines;
    let on = ui.switch_on(routine);
    let still = locked || ui.switching(&routine.id);
    let mut toggle = Switch::new(on)
        .size(if touch { SwitchSize::Default } else { SwitchSize::Sm })
        .label(routine.name.clone())
        .disabled(still)
        .build(t)
        .key("crew-routine-panel-switch");
    if !still {
        let id = routine.id.clone();
        toggle = toggle.on_press(move |s: &mut State| s.set_routine_enabled(&id, !on));
    }
    let (run, edit) = (routine.id.clone(), routine.id.clone());
    let running = s.routine_busy("crew_routine_run_now", &run_now(&routine.id, routine.revision));
    let height = if touch { 44.0 } else { 28.0 };
    let when = [Some(when_words(routine)), count_today(s, routine)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let last_failed = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Failed);
    let out = section(t, "crew-routine-panel-about")
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(super::member_view::avatar(s, m, 40.0, ui::crew_face::Motion::Still))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(routine.name.clone())
                                .font(sans(if touch { 16.0 } else { 14.0 }, 500.0, 20.0))
                                .color(c.foreground)
                                .role("heading")
                                .wrap(),
                        )
                        .child(
                            text(format!("{} · {when}", m.name))
                                .key("crew-routine-panel-when")
                                .font(sans(if touch { 13.0 } else { 12.0 }, 400.0, 16.0))
                                .color(c.muted_foreground)
                                .wrap(),
                        ),
                )
                .child(toggle),
        )
        .children(paused_note(s, t, m, touch))
        .child(
            text(routine.message.clone())
                .key("crew-routine-panel-message")
                .font(sans(if touch { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.secondary_foreground)
                .wrap(),
        );
    // Its only moment is gone: say why nothing came of it, and offer the way to run it again.
    let out = if routine.spent(crate::ids::now_ms() as i64) && last_failed {
        let why = last_failure(s, m, routine).unwrap_or_else(|| "It failed".to_owned());
        let again = routine.id.clone();
        out.child(
            row()
                .key("crew-routine-panel-failed")
                .role("status")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(format!("{why}. It won't run again until you pick a new time."))
                        .key("crew-routine-panel-why")
                        .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 18.0))
                        .color(c.destructive)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new("Pick a new time")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .disabled(locked)
                        .build(t)
                        .key("crew-routine-panel-new-time")
                        .min_h(height)
                        .on_press(move |s: &mut State| {
                            s.pick_new_time(&again);
                        }),
                ),
        )
    } else {
        out.children(failing_line(s, t, m, routine, "crew-routine-panel-failing", touch))
    };
    out.child(
        row()
            .gap(8.0)
            .child(
                Button::new("Run now")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .disabled(locked || running)
                    .build(t)
                    .key("crew-routine-panel-run")
                    .min_h(height)
                    .on_press(move |s: &mut State| s.run_routine(&run)),
            )
            .child(
                Button::new("Edit")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .disabled(locked)
                    .build(t)
                    .key("crew-routine-panel-edit")
                    .min_h(height)
                    .on_press(move |s: &mut State| s.edit_routine(&edit)),
            ),
    )
}

fn asleep(s: &State, t: &'static Tokens, routine: &CrewRoutine, touch: bool, menus: &mut Vec<El>) -> El {
    let id = routine.id.clone();
    // The host refuses to save a one-time routine that is on once its moment is gone.
    let refused = routine.enabled && routine.spent(crate::ids::now_ms() as i64);
    let locked = s.routines_locked() || refused || s.crew_ui.routines.setting(&id);
    choices(
        s,
        t,
        MISSED,
        "crew-routine-panel-missed-pick",
        "If this computer is asleep",
        &MISSED_LABELS,
        missed_at(routine.missed),
        menus,
        move |s, n| s.set_routine_missed(&id, Missed::ALL[n]),
    );
    section(t, "crew-routine-panel-asleep").child(heading(t, "If this computer is asleep", touch)).child(
        picker(
            t,
            "crew-routine-panel-missed-pick",
            "If this computer is asleep",
            routine.missed.label(),
            s.overlays.is_open(MISSED),
            locked,
            touch,
        )
        .self_start()
        .on_press(|s: &mut State| s.overlays.open(MISSED)),
    )
}

fn last_runs(s: &State, t: &'static Tokens, routine: &CrewRoutine, m: &CrewMemberView, touch: bool) -> El {
    let out = col()
        .key("crew-routine-panel-runs")
        .w_full()
        .px(20.0)
        .py(16.0)
        .gap(10.0)
        .child(heading(t, "Last runs", touch));
    let runs = s.crew_ui.routines.runs(&RunsOf::Routine(routine.id.clone()));
    let failed = runs.is_some_and(|runs| runs.failed).then(|| {
        runs_failed(t, "crew-routine-panel-runs-failed", RunsOf::Routine(routine.id.clone()), touch)
    });
    let out = out.children(failed);
    match runs {
        // Older rows stay under the refusal.
        Some(runs) if runs.failed || !runs.rows.is_empty() => {
            out.children(runs.rows.iter().map(|run| run_row(s, t, m, run, touch)))
        }
        Some(runs) if runs.loaded => out.child(heading(t, "It hasn't run yet.", touch)),
        _ => out.child(heading(t, "Loading…", touch)),
    }
}

fn run_row(s: &State, t: &'static Tokens, m: &CrewMemberView, run: &RoutineRun, touch: bool) -> El {
    let c = &t.colors;
    let (word, dot) = match run.status {
        RunStatus::Succeeded if run.late() => ("Late", c.warning),
        RunStatus::Succeeded => ("Done", c.success),
        RunStatus::Failed => ("Failed", c.destructive),
        RunStatus::Skipped => ("Skipped", c.muted_foreground),
        RunStatus::Cancelled => ("You stopped it", c.muted_foreground),
        RunStatus::Running => ("Running", c.muted_foreground),
        RunStatus::Unknown => ("Ended", c.muted_foreground),
    };
    let words = match run.status {
        // The word says who stopped it.
        RunStatus::Cancelled => format!("Stopped at {}", local_time::clock(run.at())),
        _ => run.with_items(run.line(&m.name, local_time::clock)),
    };
    let mark = if run.status == RunStatus::Running {
        ui::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false)
    } else {
        el().size(6.0, 6.0).radius(3.0).fill(dot).a11y_hidden()
    };
    let small = if touch { 13.0 } else { 12.0 };
    let mut out = row()
        .key(format!("crew-routine-panel-run-{}", run.run_id))
        .w_full()
        .min_h(if touch { 44.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .child(time(t, local_time::weekday_date(run.scheduled_for), touch).w(84.0))
        .child(
            text(words)
                .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(c.secondary_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            row()
                .key(format!("crew-routine-panel-word-{}", run.run_id))
                .role("status")
                .label(word)
                .gap(6.0)
                .items_center()
                .child(mark)
                .child(text(word).font(sans(small, 400.0, 16.0)).color(c.muted_foreground).single_line()),
        );
    if run.status == RunStatus::Running {
        // The chat is known from the moment the turn starts.
        if run.chat_id.is_some() {
            let member = m.id.clone();
            out = out.child(
                Button::new("Open")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("crew-routine-panel-open")
                    .min_h(if touch { 44.0 } else { 28.0 })
                    .on_press(move |s: &mut State| {
                        close(s);
                        s.open_crew_member(&member);
                    }),
            );
        }
        let id = run.run_id.clone();
        let stopping = s.routine_busy("crew_routine_cancel_run", &json!({"runId": id}));
        out = out.child(
            Button::new("Stop")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .disabled(s.routines_locked() || stopping)
                .build(t)
                .key("crew-routine-panel-stop")
                .min_h(if touch { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.stop_routine_run(&id)),
        );
    }
    out
}

/// Every routine surface, in stacking order: the panel, the dialog an Edit opens over it, the
/// delete question, then the menus.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let mut menus = Vec::new();
    build(s, t, phone, layer, &mut menus);
    super::routine_dialog::build(s, t, phone, layer, &mut menus);
    delete_dialog(s, t, layer);
    layer.extend(menus);
}
