//! Hiring on the page over Code's panes (mockup 54): where it starts on top, the form in named
//! groups, and the new teammate as the crew will see them.

use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::{ButtonSize, ButtonVariant};

use super::code_hire::{Profiles, Start, copied, profile_list};
use super::code_hire_brain;
use super::editor::{self, field, note};
use super::members::Editor;
use crate::State;
use crate::model_picker::PickFor;

const PAD: f32 = 32.0;
const ASIDE: f32 = 282.0;
/// From here the page has room for the card beside the form.
const WITH_ASIDE: f32 = 860.0;
/// Under this a group's name goes over its controls.
const STACKED: f32 = 640.0;
/// Overlay key of the "Start from" menu.
pub(super) const START_MENU: &str = "crew-start-menu";

pub(super) fn page(s: &State, t: &'static Tokens) -> El {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let width = s.crew_ui.pane_width.get();
    let stacked = width < STACKED;
    let side = super::page::side(s, false, PAD);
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
        .child(rule(group(t, "Brain", None, stacked, brain(s, t))))
        .child(group(t, "Can use", None, stacked, can_use(s, t, locked)));
    let body = row()
        .w_full()
        .px(side)
        .pt(8.0)
        .pb(PAD)
        .gap(28.0)
        .items_start()
        .child(form)
        .children((width >= WITH_ASIDE).then(|| aside(s, t, e)));
    let problems = editor::problems(s, t, false).map(|words| col().w_full().px(side).pt(16.0).child(words));
    col()
        .key("crew-hire-dialog")
        .role("form")
        .label("Hire someone")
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
    let from = match e.start {
        Start::Blank => "Blank",
        Start::Job => e.job.unwrap_or("Pick a job"),
        // Which one is marked in the list under it.
        Start::Profile => "a profile",
    };
    let words = format!("Start from: {from}");
    let start = editor::picker_button(s, t, "crew-start", START_MENU, false)
        .label(words.clone())
        .child(editor::picker_words(t, &words, false))
        .child(editor::chevrons(t));
    row()
        .key("code-hire-bar")
        .w_full()
        .h(52.0)
        .px(super::page::side(s, false, PAD))
        .gap(10.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(col().w(264.0).shrink().min_w(0.0).child(start))
        .child(el().grow(1.0))
        .child(editor::cancel_button(s, t, ButtonVariant::Ghost, ButtonSize::Sm))
        .child(editor::save_button(s, t, ButtonSize::Sm))
}

/// Blank, the jobs, and a sub-agent profile to copy.
pub(super) fn start_menu(s: &State, t: &'static Tokens, e: &Editor, layer: &mut Vec<El>) {
    let pick = |label: &str, start: Start, job: &'static str| {
        MenuItem::new(label).picked(e.start == start && (start != Start::Job || e.job == Some(job))).on_select(
            move |s: &mut State| {
                s.close(START_MENU);
                match start {
                    Start::Job => s.crew_job(job),
                    _ => s.hire_start(start),
                }
            },
        )
    };
    let mut menu = Menu::new(START_MENU)
        .name("Start from")
        .width(264.0)
        .open(true)
        .on_close(|s: &mut State| s.close(START_MENU))
        .item(pick("Blank", Start::Blank, ""));
    let taken = s.faces_in_use();
    for (title, face, _) in model::crew::JOBS.into_iter().filter(|job| job.0 != super::hire::CUSTOM) {
        let face = s.crew_faces.view(face.free(&taken), model::crew_face::FaceState::Idle, 16.0, Motion::Still);
        menu = menu.item(pick(title, Start::Job, title).leading(face));
    }
    if s.crew_ui.profiles != Profiles::Hidden {
        menu = menu.separator().item(pick("Sub-agent profile", Start::Profile, "").icon(&theme::icons::GIT_BRANCH));
    }
    menu.overlay(t, layer, "crew-start");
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
    let job = field(t, "Job", false, editor::title_input(s, t, false));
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
pub(super) fn line(t: &Tokens, key: &str, title: &str, control: El) -> El {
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

/// The apps, and under them who they may ask and where they work.
fn can_use(s: &State, t: &'static Tokens, locked: bool) -> El {
    let asks = code_hire_brain::can_ask(s, t, false)
        .map(|control| ui::settings::card(t, "code-hire-can-ask-card", vec![line(t, "code-hire-can-ask", "Can ask", control)]));
    col().w_full().gap(8.0).child(super::hire::apps(s, t, false, locked)).children(asks).children(super::hire_works::card(s, t))
}

fn brain(s: &State, t: &'static Tokens) -> El {
    let runs_on = col().w(320.0).shrink().min_w(0.0).child(editor::runs_on(s, t, false));
    let runs_on = row().gap(12.0).items_center().shrink().min_w(0.0).children(editor::recommended(s, t, false)).child(runs_on);
    let mut rows = vec![line(t, "code-hire-runs", editor::BRAIN, runs_on)];
    rows.extend(code_hire_brain::acting(s, t, false).map(|control| line(t, "code-hire-asks", "Before acting", control)));
    col()
        .w_full()
        .gap(8.0)
        .child(ui::settings::card(t, "code-hire-brain", rows))
        .children(code_hire_brain::acting_note(s, t, false))
        .children(editor::runs_on_hint(s, t, false))
}

/// The card the crew shows for them.
fn aside(s: &State, t: &'static Tokens, e: &Editor) -> El {
    let c = &t.colors;
    let or = |words: &str, other: &str| if words.trim().is_empty() { other.to_owned() } else { words.trim().to_owned() };
    let line = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(if weight > 400.0 { 14.0 } else { 12.0 }, weight, 18.0)).color(ink).single_line().truncate()
    };
    let apps = e.apps.len();
    // Its name, where the list has one. Without a model the tag names the agent.
    let model = s.teammate_spec(&PickFor::Hire, false).filter(|_| !e.model.is_empty()).map_or_else(String::new, |spec| spec.pinned_name);
    let tags = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .justify_center()
        .child(super::code_chat::runs_tag(s, t, &e.agent, &model, false))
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
        .child(note(t, &first_chat(e.name.text.trim()), false).px(4.0))
}

/// What comes after the hire, with their name once there is one.
fn first_chat(name: &str) -> String {
    if name.is_empty() {
        return "Their first chat opens after hiring: they say hello and ask one question.".to_owned();
    }
    format!("{name}'s first chat opens after hiring: {name} says hello and asks one question.")
}

#[cfg(test)]
#[path = "code_hire_page_tests.rs"]
mod tests;
