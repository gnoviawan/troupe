//! Crew's Today with nobody hired: tell Nina what eats the day, or pick a job.

use model::crew::JOBS;
use model::crew_first_run::{NINA, person};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::first_run_view::{answer_box, face, note, small};
use crate::State;
use crate::first_run_view::touch;

pub(super) fn view(s: &State, t: &'static Tokens, phone: bool, pad: f32) -> El {
    let c = &t.colors;
    let column = col().key("crew-today-zero").w_full().px(pad).pt(if phone { 24.0 } else { 36.0 }).pb(24.0);
    if let Some(reason) = &s.crew.unavailable {
        return column.child(super::member_view::unavailable(t, reason, phone));
    }
    let head = col()
        .w_full()
        .gap(4.0)
        .child(text("No one on your crew yet").font(sans(22.0, 500.0, 28.0)).color(c.foreground).wrap().role("heading"))
        .child(note(t, "Tell Nina what eats your day and she'll suggest people. Or pick a job yourself.", phone).w_full());
    let mut jobs = row().key("jobs").w_full().gap(4.0).flex_wrap();
    for (job, ..) in JOBS {
        // Custom has nobody to show: the button under the jobs opens a blank hire.
        if let Some(person) = person(job) {
            jobs = jobs.child(job_tile(s, t, job, person.face, person.line, phone));
        }
    }
    let hire = Button::new("Hire your first teammate")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .disabled(s.crew.hire_blocked().is_some())
        .build(t)
        .key("crew-hire-first")
        .on_press(|s: &mut State| s.edit_crew_member(None));
    column.child(
        col()
            .w_full()
            .max_w(760.0)
            .gap(24.0)
            .child(head)
            .child(ask(s, t, phone))
            .child(
                col()
                    .w_full()
                    .gap(12.0)
                    .child(text("Pick a job").font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground).role("heading"))
                    .child(jobs),
            )
            .child(row().w_full().child(super::rail::hire_help(s, touch(hire, phone)))),
    )
}

/// The question, on its card, over the line that says what happens to the answer.
fn ask(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let send = touch(
        Button::icon_only(&i::ARROW_UP, "Suggest people", ButtonSize::IconSm)
            .variant(ButtonVariant::Composer)
            .disabled(s.first_run.crew.answer.text.trim().is_empty())
            .build(t)
            .key("crew-zero-send")
            .on_press(|s: &mut State| s.suggest_crew()),
        phone,
    );
    let foot = row()
        .w_full()
        .min_h(36.0)
        .px(16.0)
        .py(8.0)
        .gap(6.0)
        .items_center()
        .child(face(s, NINA.face, 16.0))
        .child(
            text("Nina suggests who to hire. Nothing is hired until you say so.")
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
    col()
        .key(format!("crew-zero-job-{job}"))
        .w(if phone { 156.0 } else { 123.0 })
        .padding(8.0)
        .gap(8.0)
        .radius(12.0)
        .role("button")
        .label(format!("Hire for {job}: {line}"))
        .focusable(s.crew.hire_blocked().is_none())
        .hover(c.row_hover)
        .child(face(s, who, 107.0))
        .child(text(job).font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground).px(4.0))
        .child(note(t, line, phone).px(4.0).w_full())
        .on_press(move |s: &mut State| {
            s.edit_crew_member(None);
            s.crew_job(job);
        })
}
