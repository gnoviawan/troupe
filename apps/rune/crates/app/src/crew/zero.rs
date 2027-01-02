//! Crew's Today with nobody hired: tell Crew Master what eats the day, or pick a job.

use model::crew::JOBS;
use model::crew_first_run::{CREW_MASTER, person};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::pointer::TOUCH_TARGET;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::first_run_view::{answer_box, face, heading, note, small};
use crate::State;

pub(super) fn view(s: &State, t: &'static Tokens, phone: bool, pad: f32) -> El {
    let c = &t.colors;
    let column = col().key("crew-today-zero").w_full().px(pad).pt(if phone { 24.0 } else { 36.0 }).pb(24.0);
    if let Some(reason) = &s.crew.unavailable {
        return column.child(super::member_view::unavailable(s, t, reason, phone));
    }
    let head = heading(
        t,
        "No one on your crew yet",
        note(t, "Tell Crew Master what eats your day.", phone),
    );
    let blocked = s.crew.hire_blocked();
    // The cards' hover fill stands outside their faces, so the faces are in line with the page.
    // Custom has nobody to show: the rail's "Hire someone" opens a blank hire.
    let mut tiles = JOBS.into_iter().filter_map(|(job, ..)| Some((job, person(job)?))).map(|(job, who)| job_tile(s, t, job, who.face, who.line, phone));
    let jobs = if phone {
        // Two to a line, each half of it on every phone.
        let mut lines = col().gap(4.0);
        while let Some(left) = tiles.next() {
            let half = |tile: El| tile.grow(1.0).min_w(0.0);
            let right = tiles.next().unwrap_or_else(rune::el);
            lines = lines.child(row().w_full().gap(4.0).items_start().child(half(left)).child(half(right)));
        }
        lines
    } else {
        row().gap(4.0).flex_wrap().children(tiles)
    };
    let jobs = jobs.key("jobs").mx(-8.0);
    column.child(
        col()
            .w_full()
            .max_w(640.0)
            .gap(24.0)
            .child(head)
            .child(ask(s, t, phone))
            .child(
                col()
                    .w_full()
                    .gap(12.0)
                    .child(text("Or pick a job").font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground).role("heading"))
                    .children(blocked.map(|why| note(t, why, phone).key("crew-zero-blocked")))
                    .child(jobs),
            ),
    )
}

/// The question, on its card, over the line that says what happens to the answer.
fn ask(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let send = Button::icon_only(&i::ARROW_UP, "Suggest people", ButtonSize::IconSm)
        .variant(ButtonVariant::Composer)
        .disabled(s.first_run.crew.answer.text.trim().is_empty());
    // Square as in the box of a talk, and a finger reaches past it.
    let send = if phone { send.side(36.0).reach(TOUCH_TARGET).glyph(20.0) } else { send };
    let send = send.build(t).key("crew-zero-send").on_press(|s: &mut State| s.suggest_crew());
    let foot = row()
        .w_full()
        .min_h(36.0)
        .px(16.0)
        .py(8.0)
        .gap(6.0)
        .items_center()
        .child(face(s, CREW_MASTER.face, 16.0))
        .child(
            text("Crew Master suggests who to hire. Nothing is hired until you say so.")
                .font(small(phone, 400.0))
                .color(c.muted_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    col()
        .key("crew-zero-ask")
        .w_full()
        .radius(20.0)
        .fill(c.muted)
        .child(answer_box(s, t, phone, "crew-zero-answer", "What takes up most of your day?", send))
        .child(foot)
}

fn job_tile(s: &State, t: &'static Tokens, job: &'static str, who: model::crew_face::Face, line: &'static str, phone: bool) -> El {
    let c = &t.colors;
    let tile = col();
    // On a phone the line says how wide it is.
    let tile = if phone { tile } else { tile.w(106.0) };
    tile.key(format!("crew-zero-job-{job}"))
        .padding(8.0)
        .gap(8.0)
        .radius(12.0)
        .role("button")
        .label(format!("Hire for {job}: {line}"))
        .focusable(s.crew.hire_blocked().is_none())
        .hover(c.row_hover)
        .child(face(s, who, if phone { 107.0 } else { 90.0 }))
        .child(text(job).font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground))
        .child(note(t, line, phone).w_full())
        .on_press(move |s: &mut State| s.hire_for(job))
}
