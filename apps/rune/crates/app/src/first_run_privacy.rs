//! Onboarding's privacy step (`PrivacyStep.tsx`): the two consent switches, usage stats on and
//! error reports off, and the optional question about where the user heard of Troupe, saved by
//! Continue. The state is `privacy`. The server setup wizard asks only the first two.

use model::privacy::{ACQUISITION_OPTIONS, Answers, copy, never_sent};
use model::setup::{AGENTS_STEP, PRIVACY_STEP};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::overlay::Select;
use ui::settings::{card, notice, setting_stacked, switch_row_with};
use ui::type_::{TEXT_SM_MEDIUM, TEXT_XS};
use ui::{Button, ButtonSize};

use crate::State;
use crate::first_run_view::{back, frame, touch};
use crate::privacy::StepFailure;
use crate::settings_privacy::{Part, loading_line, off_row, retry_notice, sentence_with_docs};

fn never_sent_strip(t: &Tokens) -> El {
    let c = &t.colors;
    let lock = theme::icons::named("Lock").expect("bundled icon");
    row()
        .key("privacy-never-sent")
        .w_full()
        .flex_wrap()
        .gap(12.0)
        .px(12.0)
        .py(10.0)
        .items_center()
        .radius(8.0)
        .fill(c.foreground.alpha(0.04))
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(icon(lock, 12.0).color(c.muted_foreground).a11y_hidden())
                .child(text(copy("neverSent.label")).font(TEXT_XS).color(c.muted_foreground)),
        )
        .children(never_sent().map(|item| text(item).font(TEXT_XS).color(c.foreground)))
}

/// `PrivacyAnswerRows`, keyed from `prefix`; `set` takes the answers a switch leaves.
fn answer_rows(t: &Tokens, prefix: &str, answers: Answers, locked: bool, set: fn(&mut State, Answers)) -> El {
    let switch = |name: &str, checked: bool, flipped: Answers| {
        switch_row_with(t, &format!("{prefix}-{name}"), copy(&format!("answers.{name}.label")), copy(&format!("answers.{name}.description")), checked, locked, |toggle| {
            toggle.on_press(move |s: &mut State| set(s, flipped))
        })
    };
    card(
        t,
        &format!("{prefix}-answers"),
        vec![
            switch("usage", answers.usage, Answers { usage: !answers.usage, ..answers }),
            switch("errors", answers.errors, Answers { errors: !answers.errors, ..answers }),
        ],
    )
}

/// The step's column (480) less the card's borders and the row's padding.
const ACQUISITION_WIDTH: f32 = 446.0;

fn acquisition_card(s: &State, t: &Tokens, finger: bool, layer: &mut Vec<El>) -> El {
    let step = &s.session.privacy.step;
    let select = Select::new("heard-from", &ACQUISITION_OPTIONS.map(|(_, label)| label))
        .value(step.heard_from)
        .placeholder(copy("acquisition.placeholder"))
        .label(copy("acquisition.label"))
        .width(ACQUISITION_WIDTH)
        .height(32.0)
        .text_size(12.0)
        .touch(finger)
        .wrap_options(finger)
        .open(step.heard_from_open)
        .on_open(|s: &mut State| s.session.privacy.step.heard_from_open = true)
        .on_pick(|s: &mut State, picked: usize| {
            let step = &mut s.session.privacy.step;
            step.heard_from_open = false;
            step.heard_from = Some(picked);
        })
        .on_close(|s: &mut State| s.session.privacy.step.heard_from_open = false)
        .build(t, layer);
    card(
        t,
        "onboarding-acquisition",
        vec![setting_stacked(t, "onboarding-heard-from", copy("acquisition.label"), copy("acquisition.description"), select)],
    )
}

/// The server setup wizard's two questions (`ServerSetupPrivacy.tsx`).
pub(crate) fn setup_questions(s: &State, t: &Tokens) -> El {
    let c = &t.colors;
    let w = &s.first_run.wizard;
    let words = col()
        .w_full()
        .gap(4.0)
        .child(text(copy("wizard.title")).font(TEXT_SM_MEDIUM).color(c.foreground).role("heading"))
        .child(text(copy("wizard.body")).font(TEXT_XS).color(c.muted_foreground).wrap().w_full());
    col()
        .key("setup-privacy")
        .role("region")
        .label(copy("wizard.title"))
        .w_full()
        .gap(8.0)
        .child(words)
        .child(answer_rows(t, "setup-privacy", w.privacy, w.submitting, |s, answers| s.first_run.wizard.privacy = answers))
}

pub(crate) fn step(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let finger = phone || ui::pointer::coarse();
    let p = &s.session.privacy;
    let off = p.view.as_ref().and_then(model::privacy::View::off_reason);
    let locked = p.step_locked();
    let not_saved = p.step.failure == Some(StepFailure::NotSaved) && !locked;
    let mut content = col().w_full().gap(16.0).child(never_sent_strip(t));
    if p.view.is_none() {
        content = content.child(match p.error {
            Some(key) => retry_notice(t, "privacy-read-error", copy(key), false, finger, State::privacy_reload),
            None => loading_line(t),
        });
    }
    if let Some(reason) = &off {
        content = content.child(card(t, "privacy-off-card", vec![off_row(t, reason)]));
    }
    if p.step.failure == Some(StepFailure::ViewOnly) {
        content = content.child(notice(t, "privacy-view-only", copy("viewOnly")));
    }
    if not_saved {
        content = content.child(retry_notice(t, "privacy-save-error", copy("error.save"), p.step.saving, finger, State::privacy_step_save));
    }
    let ping = [Part::Words(copy("onboarding.ping")), Part::Words(copy("anonymous.description"))];
    content = content.child(answer_rows(t, "onboarding-privacy", p.step_answers(), locked, |s, answers| s.session.privacy.step.edited = Some(answers)));
    if p.asks_acquisition() {
        content = content.child(acquisition_card(s, t, finger, layer));
    }
    content = content.child(sentence_with_docs(t, &ping, finger));

    let without_saving = (p.view.is_none() && p.error.is_some()) || not_saved;
    let next = touch(
        Button::new(if without_saving { copy("error.continueUnsaved") } else { "Continue" })
            .size(ButtonSize::Sm)
            .disabled(p.step.saving || p.reading())
            .build(t)
            .key("onboarding-privacy-continue")
            .on_press(|s: &mut State| s.privacy_step_next()),
        finger,
    );
    let footer = row().w_full().justify_between().items_center().child(back(t, AGENTS_STEP, finger)).child(next);
    frame(t, PRIVACY_STEP, copy("onboarding.title"), copy("onboarding.body"), false, content, footer)
}
