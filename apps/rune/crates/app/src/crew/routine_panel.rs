//! The routine panel (mockup 35): what it does, whether it is on, how its last runs went, and
//! the way to delete it. A side pane on a desktop window, the whole window on a phone.

use model::crew_routine_page::stopped_words;
use model::crew_routines::{CrewRoutine, Missed, RoutineRun, RunStatus, Whose};
use rune::{El, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{ConfirmDialog, ConfirmVariant, Sheet};
use ui::type_::sans;
use ui::{Button, ButtonVariant, Switch, SwitchSize};

use super::form_rows::{FADE, choices_for, removes, small_button};
use super::local_time;
use super::routine_app::{failing_line, failing_reason, offers_edit, stands_now, watch};
use super::routine_commands::run_now;
use super::routine_parts::{
    ASLEEP, MISSED_LABELS, last_failure, missed_at, panel_when_words, paused_note, picker, runs_failed, time, waits, with_items,
};
use super::routines::RunsOf;
use super::routines::whose::{self, Owner};
use super::rule_sheet::part;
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
    let Some(owner) = Owner::of(s, &routine.whose) else { return };
    let touch = phone.is_some();
    let delete = routine.id.clone();
    let rail = if s.layout.record.rail_expanded {
        s.layout.record.rail_width as f32
    } else {
        ui::shell::COLLAPSED_RAIL
    };
    let sheet = Sheet::new("crew-routine-panel", "Routine")
        .pane(phone.map_or(WIDTH, |window| window.0))
        .touch(touch)
        // The design dims the page's content, not the rail or the title bar.
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .child(about(s, t, routine, owner, touch));
    let sheet = if routine.is_page() {
        // It is looked at again when the computer wakes, so there is nothing to choose.
        match watch::panel(s, t, routine, touch) {
            Some(page) => sheet.child(page),
            None => sheet,
        }
    } else {
        sheet.child(asleep(s, t, routine, touch, menus))
    };
    sheet
        .child(recent_runs(s, t, routine, owner, touch))
        .footer(
            removes(t, "Delete routine…", s.routines_locked(), touch)
                .key("crew-routine-panel-delete")
                .on_press(move |s: &mut State| s.crew_ui.routines.delete = Some(delete.clone())),
        )
        .open(true)
        .on_close(close)
        .build(t, layer);
}

/// Asked from the panel or a row's menu: what stops, what stays, and what does for a break.
pub(super) fn delete_dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let ui = &s.crew_ui.routines;
    let Some(routine) = ui.delete.as_ref().and_then(|id| ui.list.get(id)) else { return };
    let (stops, stays) = match Owner::of(s, &routine.whose) {
        Some(Owner::Group(group)) => (format!("this never starts again in {}", group.name), format!("in {}", group.name)),
        Some(Owner::Member(m)) => (format!("{} never starts this again", m.name), format!("in {}'s chat", m.name)),
        None => ("it never starts again".to_owned(), "in the chat".to_owned()),
    };
    let c = &t.colors;
    let line = |glyph: &'static rune::Icon, words: String| {
        row().w_full().gap(10.0).child(icon(glyph, 16.0).color(c.muted_foreground).mt(2.0).a11y_hidden()).child(
            text(words)
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, if phone { 22.0 } else { 20.0 }))
                .color(c.foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
    };
    let mut facts = col()
        .key("crew-routine-delete-facts")
        .w_full()
        .gap(8.0)
        .child(line(&i::CALENDAR_X, format!("Stops: {stops}.")))
        .child(line(&i::MESSAGE_SQUARE, format!("Stays: everything it already did, {stays}.")));
    if ui.switch_on(routine) {
        facts = facts.child(line(&i::PAUSE, "Only need a break? Turn it off with its switch.".to_owned()));
    }
    ConfirmDialog::new("crew-routine-delete", format!("Delete {}?", routine.name), "This can't be undone.")
        .variant(ConfirmVariant::Danger)
        .confirm_label("Delete routine")
        .extra(facts)
        .phone(phone)
        .open(true)
        .on_cancel(|s: &mut State| s.crew_ui.routines.delete = None)
        .on_confirm(|s: &mut State| s.delete_routine())
        .build(t, layer);
}

fn heading(t: &Tokens, words: &str, touch: bool) -> El {
    text(words.to_owned()).font(sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 })).color(t.colors.muted_foreground)
}

/// Who answers in its group: the one picked for it, or whoever leads the group picks. Nothing while
/// nobody does, which is said over the buttons.
fn answers_words(s: &State, routine: &CrewRoutine, owner: Owner) -> Option<String> {
    owner.group()?;
    let who = &whose::answers(s, routine)?.name;
    Some(if routine.answers.is_some() { format!("{who} answers") } else { format!("{who} picks who answers") })
}

/// What it waits for before anything comes of it.
fn waits_note(s: &State, t: &Tokens, routine: &CrewRoutine, owner: Owner, touch: bool) -> Option<El> {
    if let Some(group) = owner.group().filter(|group| group.archived) {
        let words = format!("{} is archived. Its routines wait until you bring it back.", group.name);
        return Some(waits(t, words, touch));
    }
    paused_note(s, t, whose::answers(s, routine)?, touch)
}

fn about(s: &State, t: &'static Tokens, routine: &CrewRoutine, owner: Owner, touch: bool) -> El {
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
    let said = [
        Some(owner.name().to_owned()),
        Some(panel_when_words(s, routine)),
        answers_words(s, routine, owner),
        // The part about the page has it.
        stands_now(s, routine).filter(|_| !routine.is_page()),
    ];
    let said = said.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let last_failed = routine.last_run.as_ref().is_some_and(|run| run.status == RunStatus::Failed);
    let out = part("crew-routine-panel-about").gap(10.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(owner.face(s, 40.0, c.background))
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
                            text(said)
                                .key("crew-routine-panel-when")
                                .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 }))
                                .color(c.muted_foreground)
                                .wrap(),
                        ),
                )
                .child(toggle),
        )
        .children(waits_note(s, t, routine, owner, touch))
        .child(
            text(routine.message.clone())
                .key("crew-routine-panel-message")
                .font(sans(if touch { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(c.secondary_foreground)
                .wrap(),
        );
    // Its only moment is gone: say why nothing came of it, and offer the way to run it again.
    let out = if let Some(over) = watch::over_words(routine) {
        out.child(
            text(over)
                .key("crew-routine-panel-over")
                .role("status")
                .font(sans(if touch { 15.0 } else { 12.0 }, 500.0, if touch { 20.0 } else { 16.0 }))
                .color(c.foreground)
                .wrap(),
        )
    } else if routine.spent(crate::ids::now_ms() as i64) && last_failed {
        let why = last_failure(s, owner, routine).unwrap_or_else(|| "It failed".to_owned());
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
                    small_button(t, Button::new("Pick a new time").variant(ButtonVariant::Secondary).disabled(locked), touch)
                        .key("crew-routine-panel-new-time")
                        .on_press(move |s: &mut State| {
                            s.pick_new_time(&again);
                        }),
                ),
        )
    } else {
        out.children(failing_line(s, t, owner, routine, "crew-routine-panel-failing", touch))
    };
    let now = Button::new("Run now").variant(ButtonVariant::Secondary).disabled(locked || running);
    let now = small_button(t, now, touch).key("crew-routine-panel-run").on_press(move |s: &mut State| s.run_routine(&run));
    let now = if routine.is_over() { watch::again_button(s, t, routine, "crew-routine-panel", touch) } else { now };
    // Where what is wrong is put right with an Edit, that is the one.
    let change = (!offers_edit(s, routine)).then(|| {
        small_button(t, Button::new("Edit").variant(ButtonVariant::Ghost).disabled(locked), touch)
            .key("crew-routine-panel-edit")
            .on_press(move |s: &mut State| s.edit_routine(&edit))
    });
    out.child(row().gap(8.0).child(now).children(change))
}

fn asleep(s: &State, t: &'static Tokens, routine: &CrewRoutine, touch: bool, menus: &mut Vec<El>) -> El {
    let id = routine.id.clone();
    // The host refuses to save a one-time routine that is on once its moment is gone.
    let refused = routine.enabled && routine.spent(crate::ids::now_ms() as i64);
    let locked = s.routines_locked() || refused || s.crew_ui.routines.setting(&id);
    choices_for(
        s,
        t,
        MISSED,
        "crew-routine-panel-missed-pick",
        ASLEEP,
        &MISSED_LABELS,
        missed_at(routine.missed),
        touch,
        menus,
        move |s, n| s.set_routine_missed(&id, Missed::ALL[n]),
    );
    part("crew-routine-panel-asleep").gap(10.0).child(heading(t, ASLEEP, touch)).child(
        picker(
            t,
            "crew-routine-panel-missed-pick",
            ASLEEP,
            routine.missed.label(),
            s.overlays.is_open(MISSED),
            locked,
            touch,
            |s| s.overlays.open(MISSED),
        )
        .self_start(),
    )
}

fn recent_runs(s: &State, t: &'static Tokens, routine: &CrewRoutine, owner: Owner, touch: bool) -> El {
    let out = part("crew-routine-panel-runs").gap(10.0).child(heading(t, "Recent runs", touch));
    let runs = s.crew_ui.routines.runs(&RunsOf::Routine(routine.id.clone()));
    let failed = runs.is_some_and(|runs| runs.failed).then(|| {
        runs_failed(t, "crew-routine-panel-runs-failed", RunsOf::Routine(routine.id.clone()), touch)
    });
    let out = out.children(failed);
    match runs {
        // Older rows stay under the refusal.
        Some(runs) if runs.failed || !runs.rows.is_empty() => {
            // The line over the buttons names the prices, and the run only says that there are several.
            let page = routine.page_problem().filter(|_| routine.is_failing()).map(stopped_words);
            let told = page.map(str::to_owned).or_else(|| failing_reason(s, owner.name(), routine));
            out.children(runs.rows.iter().map(|run| run_row(s, t, owner, run, told.as_deref(), touch)))
        }
        Some(runs) if runs.loaded => out.child(heading(t, "It hasn't run yet.", touch)),
        _ => out.child(heading(t, "Loading…", touch)),
    }
}

/// How many letters have room beside "Done · 19:25".
const BESIDE: usize = 24;

/// One line, "Done · 19:25" and what came of it, which opens the chat it is in. What is longer
/// takes a line of its own, and so does why a run came to nothing: a person has to read it whole.
/// `told` is what the panel says over its buttons already.
fn run_row(s: &State, t: &'static Tokens, owner: Owner, run: &RoutineRun, told: Option<&str>, touch: bool) -> El {
    if run.status == RunStatus::Running {
        return running_row(s, t, owner, run, touch);
    }
    let c = &t.colors;
    let (word, dot) = match run.status {
        RunStatus::Succeeded if run.late() => ("Late", c.warning),
        RunStatus::Succeeded => ("Done", c.success),
        RunStatus::Failed => ("Failed", c.destructive),
        RunStatus::Skipped => ("Skipped", c.muted_foreground),
        RunStatus::Cancelled => ("Stopped by you", c.muted_foreground),
        RunStatus::Running | RunStatus::Unknown => ("Ended", c.muted_foreground),
    };
    let words = with_items(s, run, run.line(whose::who_ran(s, owner.name(), run), local_time::clock));
    let fits = !touch && words.chars().count() <= BESIDE;
    let (beside, below) = match run.status {
        RunStatus::Succeeded if !run.late() && fits => (Some(words), None),
        RunStatus::Succeeded if !run.late() => (None, Some(words)),
        // The word says it all.
        RunStatus::Cancelled => (None, None),
        _ => (None, Some(words).filter(|words| told != Some(words.as_str()))),
    };
    let font = sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 });
    let mark = el().size(6.0, 6.0).radius(3.0).fill(dot).shrink_by(0.0).a11y_hidden();
    let line = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(time(t, local_time::weekday_date(run.scheduled_for), touch).w(84.0))
        .child(
            row()
                .key(format!("crew-routine-panel-word-{}", run.run_id))
                .role("status")
                .label(word)
                .gap(6.0)
                .items_center()
                .shrink_by(0.0)
                .child(mark)
                .child(text(word).font(font).color(c.secondary_foreground).single_line())
                .child(time(t, format!("· {}", local_time::clock(run.at())), touch)),
        )
        .children(beside.map(|words| {
            text(words)
                .font(font)
                .color(c.muted_foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
        }));
    let out = col()
        .key(format!("crew-routine-panel-run-{}", run.run_id))
        .w_full()
        .min_h(if touch { 44.0 } else { 28.0 })
        .py(4.0)
        .gap(2.0)
        .justify_center()
        .radius(6.0)
        .child(line)
        .children(below.map(|words| text(words).font(font).color(c.muted_foreground).pl(94.0).wrap()));
    if run.chat_id.is_none() {
        return out;
    }
    let open = opens(owner, run);
    out.role("button")
        .label(format!("{word}, {}. Open the chat", local_time::weekday_date(run.scheduled_for)))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .on_press(open)
}

/// Opens the teammate's chat, or the talk of the group at the run.
fn opens(owner: Owner, run: &RoutineRun) -> impl Fn(&mut State) + 'static + use<> {
    let whose = match owner {
        Owner::Member(m) => Whose::Member(m.id.clone()),
        Owner::Group(group) => Whose::Group(group.id.clone()),
    };
    let run = run.run_id.clone();
    move |s: &mut State| {
        close(s);
        match &whose {
            Whose::Member(id) => s.open_member_here(id),
            Whose::Group(id) => s.open_group_at_run(id, &run),
        }
    }
}

/// "Running since 09:02", with the ways to look at it and to stop it: beside it on a desktop, and
/// under it, half the width each, on a phone.
fn running_row(s: &State, t: &'static Tokens, owner: Owner, run: &RoutineRun, touch: bool) -> El {
    let c = &t.colors;
    let words = format!("Running since {}", local_time::clock(run.started_at));
    let line = row()
        .key(format!("crew-routine-panel-word-{}", run.run_id))
        .role("status")
        .label(words.clone())
        .gap(8.0)
        .items_center()
        .grow(1.0)
        .min_w(0.0)
        .child(ui::Spinner::new().size(if touch { 14.0 } else { 12.0 }).decorative().build(c.muted_foreground, false))
        .child(
            text(words).font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 20.0)).color(c.foreground).wrap().shrink().min_w(0.0),
        );
    // The chat is known from the moment the turn starts. In a group its message is there before.
    let look = (run.chat_id.is_some() || owner.group().is_some()).then(|| {
        small_button(t, Button::new("Open").variant(ButtonVariant::Secondary), touch)
            .key("crew-routine-panel-open")
            .on_press(opens(owner, run))
    });
    let id = run.run_id.clone();
    let stopping = s.routine_busy("crew_routine_cancel_run", &json!({"runId": id}));
    let stop = Button::new("Stop").variant(ButtonVariant::Secondary).disabled(s.routines_locked() || stopping);
    let stop = small_button(t, stop, touch).key("crew-routine-panel-stop").on_press(move |s: &mut State| s.stop_routine_run(&id));
    let out = |out: El| out.key(format!("crew-routine-panel-run-{}", run.run_id)).w_full();
    if touch {
        let half = |button: El| button.flex_basis(0.0).grow(1.0);
        let both = row().w_full().gap(8.0).children(look.map(half)).child(half(stop));
        return out(col()).gap(8.0).child(row().w_full().min_h(28.0).items_center().child(line)).child(both);
    }
    out(row()).min_h(36.0).gap(8.0).items_center().child(line).children(look).child(stop)
}

/// Every routine surface, in stacking order: the panel, the dialog an Edit opens over it, the
/// delete question, then the menus.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let mut menus = Vec::new();
    build(s, t, phone, layer, &mut menus);
    super::routine_dialog::build(s, t, phone, layer, &mut menus);
    delete_dialog(s, t, phone.is_some(), layer);
    layer.extend(menus);
}
