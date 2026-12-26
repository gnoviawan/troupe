//! Hiring on the page over Code's panes (mockup 54): where it starts on top, the form in named
//! groups, and the new teammate as the crew will see them.

use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{ButtonSize, ButtonVariant};

use super::code_hire::{Start, blank_choice, choice, choices, copied, profile_choice, profile_list, start_label};
use super::code_hire_brain;
use super::editor::{self, field, note};
use super::members::Editor;
use crate::State;

const PAD: f32 = 32.0;
const ASIDE: f32 = 282.0;
/// From here the page has room for the card beside the form.
const WITH_ASIDE: f32 = 860.0;
/// Under this a group's name goes over its controls.
const STACKED: f32 = 640.0;

pub(super) fn page(s: &State, t: &'static Tokens) -> El {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let width = s.crew_ui.pane_width.get();
    let stacked = width < STACKED;
    let locked = editor::locked(s);
    let rule = |group: El| group.border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border);
    let list = (e.start == Start::Profile)
        .then(|| rule(group(t, "Profile", Some("Pick one to copy."), stacked, profile_list(s, t, false))));
    let form = col()
        .grow(1.0)
        .min_w(0.0)
        .children(list)
        .child(rule(group(t, "Who", None, stacked, who(s, t, stacked))))
        .child(rule(group(t, "Role", Some("Sent with every message."), stacked, role(s, t))))
        .child(rule(group(t, "Brain", None, stacked, brain(s, t, locked))))
        .child(group(t, "Can use", None, stacked, can_use(s, t, locked)));
    let body = row()
        .w_full()
        .px(PAD)
        .pt(8.0)
        .pb(PAD)
        .gap(28.0)
        .items_start()
        .child(form)
        .children((width >= WITH_ASIDE).then(|| aside(s, t, e)));
    let problems = editor::problems(s, t, false);
    let problems = (!problems.is_empty())
        .then(|| col().key("crew-hire-problems").w_full().px(PAD).pt(16.0).gap(8.0).items_start().children(problems));
    col()
        .key("crew-hire-dialog")
        .role("form")
        .label("New member")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(bar(s, t, e))
        .child(
            col()
                .key("code-hire-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .children(problems)
                .child(body)
                .thin_bar(t),
        )
}

fn bar(s: &State, t: &'static Tokens, e: &Editor) -> El {
    let mut starts = vec![blank_choice(t, e, false)];
    for (title, face, _) in model::crew::JOBS.into_iter().filter(|job| job.0 != "Custom") {
        let face = s.crew_faces.view(face, model::crew_face::FaceState::Idle, 16.0, Motion::Still);
        let picked = e.start == Start::Job && e.job == Some(title);
        starts.push(
            choice(t, format!("crew-job-{title}"), title, Some(face), picked, e.saving, false)
                .on_press(move |s: &mut State| s.crew_job(title)),
        );
    }
    starts.extend(profile_choice(s, t, false));
    row()
        .key("code-hire-bar")
        .w_full()
        .min_h(52.0)
        .px(24.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .items_center()
                .child(start_label(t, false))
                .child(row().grow(1.0).min_w(0.0).child(choices(t, "crew-start", "Start from", starts).shrink().min_w(0.0))),
        )
        .child(editor::cancel_button(s, t, ButtonVariant::Ghost, ButtonSize::Sm))
        .child(editor::save_button(s, t, ButtonSize::Sm))
}

fn group(t: &Tokens, title: &str, about: Option<&str>, stacked: bool, body: El) -> El {
    let words = col()
        .gap(2.0)
        .child(
            text(title.to_owned())
                .font(sans(14.0, 500.0, 20.0))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .children(about.map(|about| note(t, about, false)));
    let out = if stacked {
        col().gap(10.0).child(words.w_full()).child(col().w_full().child(body))
    } else {
        row().gap(24.0).items_start().child(words.w(150.0)).child(col().grow(1.0).min_w(0.0).child(body))
    };
    out.w_full().py(18.0)
}

fn who(s: &State, t: &'static Tokens, stacked: bool) -> El {
    let half = |e: El| e.grow(1.0).flex_basis(0.0).min_w(0.0);
    let name = field(t, "Name", false, editor::name_input(s, t, false));
    let job = field(t, "Job", false, editor::title_input(s, t, "Job", false));
    let fields = if stacked {
        col().gap(10.0).child(name).child(job)
    } else {
        row().gap(14.0).child(half(name)).child(half(job))
    };
    col().w_full().gap(10.0).children(copied(s, t, false)).child(
        row()
            .w_full()
            .gap(14.0)
            .items_end()
            .child(super::face_picker::preview(s, 56.0))
            .child(fields.grow(1.0).min_w(0.0)),
    )
}

fn role(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    col()
        .key("code-hire-role")
        .w_full()
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            row()
                .w_full()
                .min_h(40.0)
                .px(16.0)
                .py(4.0)
                .gap(8.0)
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(editor::role_switch(s, t))
                .child(el().grow(1.0))
                .child(note(t, "ROLE.md", false)),
        )
        .child(col().w_full().px(16.0).py(14.0).child(editor::role_body(s, t, false)))
}

/// One named control of a card.
fn line(t: &Tokens, key: &str, title: &str, control: El) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(48.0)
        .px(14.0)
        .py(4.0)
        .gap(16.0)
        .items_center()
        .child(
            text(title.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(control)
}

/// The apps, and under them who they may ask.
fn can_use(s: &State, t: &'static Tokens, locked: bool) -> El {
    let asks = code_hire_brain::can_ask(s, t, false)
        .map(|control| ui::settings::card(t, "code-hire-can-ask-card", vec![line(t, "code-hire-can-ask", "Can ask", control)]));
    col().w_full().gap(8.0).child(super::hire::apps(s, t, false, locked)).children(asks)
}

fn brain(s: &State, t: &'static Tokens, locked: bool) -> El {
    let wide = |e: El| col().w(264.0).shrink().min_w(0.0).child(e);
    let mut rows = vec![
        line(t, "code-hire-runs", "Runs on", wide(editor::runs_on(s, t, false, locked))),
        line(t, "code-hire-model", "Model", wide(editor::model_input(s, t, false))),
    ];
    rows.extend(code_hire_brain::thinking(s, t, false).map(|control| line(t, "code-hire-thinking", "Thinking", control)));
    rows.extend(code_hire_brain::acting(s, t, false).map(|control| line(t, "code-hire-asks", "Before acting", control)));
    col()
        .w_full()
        .gap(8.0)
        .child(ui::settings::card(t, "code-hire-brain", rows))
        .children(code_hire_brain::acting_note(s, t, false))
        .child(editor::runs_on_hint(s, t, false))
}

/// The card the crew shows for them.
fn aside(s: &State, t: &'static Tokens, e: &Editor) -> El {
    let c = &t.colors;
    let or = |words: &str, other: &str| if words.trim().is_empty() { other.to_owned() } else { words.trim().to_owned() };
    let line = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(if weight > 400.0 { 14.0 } else { 12.0 }, weight, 18.0)).color(ink).single_line().truncate()
    };
    let apps = e.apps.len();
    let tags = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .justify_center()
        .child(super::code_chat::runs_tag(s, t, &e.agent, &e.model.text, false))
        .children((apps > 0).then(|| super::code_chat::apps_tag(t, apps, false)))
        .child(super::code_chat::asks_tag(t, e.allow, e.asks(s.crew.asks.as_ref()), false));
    let card = col()
        .w_full()
        .px(16.0)
        .pt(16.0)
        .pb(16.0)
        .gap(2.0)
        .items_center()
        .radius(16.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(s.crew_faces.view(e.face, model::crew_face::FaceState::Idle, 96.0, Motion::Still))
        .child(line(or(&e.name.text, "Your teammate"), 500.0, c.foreground).mt(10.0))
        .child(line(or(&e.title.text, "Teammate"), 400.0, c.muted_foreground))
        .child(tags.pt(10.0));
    col()
        .key("code-hire-aside")
        .role("region")
        .label("In Crew")
        .w(ASIDE)
        .pt(18.0)
        .gap(8.0)
        .child(note(t, "In Crew", false))
        .child(card)
        .child(note(t, "Their first chat opens after hiring: they say hello and ask one question.", false).px(4.0))
}
