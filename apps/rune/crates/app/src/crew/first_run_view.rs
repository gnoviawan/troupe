//! Crew's first run on screen: the welcome choice and Crew's three steps (connect an AI, meet
//! Nina and hire, apps and alerts). Meet also draws inside Crew's Today when nobody is hired.

use model::crew::WorkspaceMode;
use model::crew_face::{Face, FaceState};
use model::crew_first_run::{NINA, Person, person};
use model::shortcuts::format_key_for_display;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use ui::paint::shadows;
use ui::settings::{StatusTone, card, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Switch, SwitchSize, Textarea};

use super::first_run::{Candidate, CrewCard, Hire, MAX_NAME, Step};
use crate::State;
use crate::first_run_agents::Spec;
use crate::first_run_view::touch;

const QUESTION: &str = "Hi, I'm Nina. I run your crew: I hand jobs to the right person and tell you what needs you. What's your business, and what eats most of your day?";

/// Quiet words: 12 px, 13 px on a phone.
pub(super) fn note(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    text(words.into()).font(small(phone, 400.0)).color(t.colors.muted_foreground).wrap()
}

pub(super) fn small(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(13.0, weight, 18.0) } else { sans(12.0, weight, 16.0) }
}

/// A row's name: 12 px, 15 px on a phone.
pub(super) fn named(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    let font = if phone { sans(15.0, 500.0, 20.0) } else { sans(12.0, 500.0, 16.0) };
    text(words.into()).font(font).color(t.colors.foreground)
}

pub(super) fn face(s: &State, face: Face, side: f32) -> El {
    s.crew_faces.view(face, FaceState::Idle, side, ui::crew_face::Motion::Still)
}

/// The step's bar: the mark, where this step is, and the way back.
fn top_bar(t: &'static Tokens, place: El, back: Option<El>) -> El {
    row()
        .key("onboarding-bar")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(16.0)
        .gap(8.0)
        .items_center()
        .child(row().size(28.0, 28.0).center().child(icon(&ui::shell::TROUPE_MARK, 18.0).color(t.colors.foreground).a11y_hidden()))
        .child(place.grow(1.0).min_w(0.0))
        .children(back)
}

fn back_button(t: &'static Tokens, phone: bool, busy: bool) -> El {
    touch(
        Button::new("Back")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .disabled(busy)
            .build(t)
            .key("onboarding-back")
            .on_press(|s: &mut State| s.crew_step_back()),
        phone,
    )
}

/// A whole-window step: the bar, then one column that scrolls under it.
fn page(t: &'static Tokens, key: &str, bar: El, width: f32, top: f32, phone: bool, body: El) -> El {
    let column = body.key(key.to_owned()).w_full().max_w(width);
    col()
        .key("onboarding")
        .w_full()
        .h_full()
        .fill(t.colors.background)
        .child(bar)
        .child(
            col().key("onboarding-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(
                col()
                    .w_full()
                    .items_center()
                    .px(if phone { 16.0 } else { 24.0 })
                    .pt(if phone { 16.0 } else { top })
                    .pb(40.0)
                    .child(column),
            )
            .thin_bar(t),
        )
}

pub(super) fn heading(t: &Tokens, words: &str, under: El) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(words.to_owned()).font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(t.colors.foreground).wrap().role("heading"))
        .child(under.w_full())
}

fn footer() -> El {
    row().key("footer").w_full().flex_wrap().gap(8.0).items_center().justify_end()
}

/// The welcome screen: Crew or Code.
pub(crate) fn welcome(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let offer = s.crew_card();
    let picked = s.first_run_choice();
    let platform = s.shortcuts.platform;
    let under = if phone {
        "Both run on the same agents and the same sign-ins. You can switch any time.".to_owned()
    } else {
        format!(
            "Both run on the same agents and the same sign-ins. Switch any time with {} and {}.",
            format_key_for_display("ctrl+shift+1", platform),
            format_key_for_display("ctrl+shift+2", platform)
        )
    };
    let mut faces = row().key("faces").gap(6.0).items_center();
    for person in ["Inbox", "Customer chat", "Bookkeeping", "Instagram"].into_iter().filter_map(person) {
        faces = faces.child(face(s, person.face, 44.0));
    }
    let off = matches!(offer, CrewCard::Off(_));
    if off {
        faces = faces.opacity(0.5);
    }
    let crew_line = match &offer {
        CrewCard::On => "Hire helpers for your business. Each has a job, its own apps and a memory. You choose what each may do without asking.".to_owned(),
        CrewCard::Loading => "Loading…".to_owned(),
        CrewCard::Off(reason) => reason.clone(),
    };
    let mark = row()
        .key("mark")
        .size(44.0, 44.0)
        .radius(12.0)
        .fill(c.muted)
        .center()
        .child(icon(&ui::shell::TROUPE_MARK, 28.0).color(c.foreground).a11y_hidden());
    let crew = choice(t, "crew", "Crew", &crew_line, faces, picked == WorkspaceMode::Crew, off, phone)
        .on_press(|s: &mut State| s.choose_first_run(WorkspaceMode::Crew));
    let code = choice(
        t,
        "code",
        "Code",
        "Projects, agents, terminals and git. Every model setting, every tool call, worktrees and automations.",
        mark,
        picked == WorkspaceMode::Code,
        false,
        phone,
    )
    .on_press(|s: &mut State| s.choose_first_run(WorkspaceMode::Code));
    let cards = if phone { col() } else { row().items_stretch() };
    let cards = cards.key("choices").w_full().gap(12.0).role("radiogroup").label("How do you want to use Troupe?").child(crew).child(code);
    let (go, ready) = match picked {
        WorkspaceMode::Crew => ("Continue with Crew", offer == CrewCard::On),
        WorkspaceMode::Code => ("Continue with Code", true),
    };
    let next = Button::new(go)
        .size(ButtonSize::Sm)
        .disabled(!ready)
        .build(t)
        .key("onboarding-start")
        .on_press(|s: &mut State| s.start_first_run());
    let body = col()
        .gap(20.0)
        .child(heading(t, "How do you want to use Troupe?", note(t, under, phone)))
        .child(cards)
        .child(footer().justify_between().child(appearance(s, t, phone)).child(touch(next, phone)));
    page(t, "onboarding-welcome", top_bar(t, named(t, "Troupe", false), None), 736.0, 120.0, phone, body)
}

/// One radio card. The picked one has the ring; nothing else changes.
#[allow(clippy::too_many_arguments)]
fn choice(t: &'static Tokens, key: &str, name: &str, line: &str, art: El, on: bool, off: bool, phone: bool) -> El {
    let c = &t.colors;
    let card = col()
        .key(format!("onboarding-choose-{key}"))
        .role("radio")
        .label(name.to_owned())
        .checked(on)
        .disabled(off)
        .focusable(!off)
        .min_w(0.0)
        .gap(14.0)
        .padding(20.0)
        .radius(12.0)
        .fill(c.card)
        .border(if on { 1.5 } else { 1.0 }, if on { c.foreground } else { c.border })
        .child(art)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(text(name.to_owned()).font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(if off { c.muted_foreground } else { c.foreground }))
                .child(note(t, line, phone).key("line").w_full()),
        );
    // Two equal columns; stacked on a phone, each keeps its own height.
    let card = if phone { card.w_full() } else { card.w(0.0).grow(1.0) };
    if off || on { card } else { card.hover(c.foreground.alpha(0.03)) }
}

fn appearance(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let segment = |label: &'static str, mode: &'static str, on: bool| {
        let fill = if on { c.background } else { c.muted.alpha(0.0) };
        row()
            .key(format!("appearance-{mode}"))
            .role("radio")
            .label(label)
            .checked(on)
            .h(if phone { 44.0 } else { 28.0 })
            .px(12.0)
            .radius(6.0)
            .center()
            .fill(fill)
            .child(text(label).font(small(phone, 500.0)).color(if on { c.foreground } else { c.muted_foreground }))
            .on_press(move |s: &mut State| s.set_setting("appearanceMode", serde_json::json!(mode)))
    };
    let track = row()
        .role("radiogroup")
        .label("Appearance")
        .padding(2.0)
        .radius(8.0)
        .fill(c.muted)
        .child(segment("Dark", "dark", s.dark))
        .child(segment("Light", "light", !s.dark));
    row().key("appearance").gap(12.0).items_center().child(note(t, "Appearance", phone)).child(track)
}

/// Crew's own steps, in place of Code's.
pub(crate) fn screen(s: &State, t: &'static Tokens, step: Step, phone: bool, layer: &mut Vec<El>) -> El {
    match step {
        Step::Ai => crate::first_run_agents::step(s, t, phone, &AI),
        Step::Meet => {
            let bar = step_bar(s, t, 2, phone);
            page(t, "onboarding-meet", bar, 640.0, 40.0, phone, meet(s, t, phone))
        }
        Step::Apps => {
            let bar = step_bar(s, t, 3, phone);
            page(t, "onboarding-apps", bar, 560.0, 40.0, phone, super::first_run_apps::step(s, t, phone, layer))
        }
    }
}

fn step_bar(s: &State, t: &'static Tokens, at: usize, phone: bool) -> El {
    let busy = s.first_run.crew.running || s.first_run.agents_step.meet_after_save;
    top_bar(t, note(t, format!("{at} of 3"), false), Some(back_button(t, phone, busy)))
}

/// Crew's side of the agents step.
const AI: Spec = Spec {
    heading: "Connect the AI your crew thinks with",
    body: "Use a plan you already pay for. Troupe never sees your password. You can add more later and pick per member.",
    hint: "Connect one to continue",
    crew: true,
    next: |s, id, _| s.onboarding_crew_agent(id),
    later: |s| s.finish_crew_first_run(),
    place: |s, t, phone, spec, content, end| {
        let body = col()
            .gap(20.0)
            .child(heading(t, spec.heading, note(t, spec.body, phone)))
            .child(content)
            .child(footer().child(end));
        page(t, "onboarding-ai", step_bar(s, t, 1, phone), 560.0, 72.0, phone, body)
    },
};

/// Meet inside Crew's Today, opened from its empty state.
pub(super) fn in_crew(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    if !s.first_run.crew.in_crew || s.onboarding_shown() {
        return None;
    }
    let body = col()
        .key("crew-meet")
        .w_full()
        .max_w(640.0)
        .gap(8.0)
        .child(row().w_full().justify_end().child(back_button(t, phone, s.first_run.crew.running)))
        .child(meet(s, t, phone));
    Some(
        col()
            .key("crew-meet-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .px(if phone { 16.0 } else { 72.0 })
            .pt(if phone { 8.0 } else { 16.0 })
            .pb(24.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(body)
            .thin_bar(t),
    )
}

/// Nina says something: her face, her name, then whatever she brings.
fn nina_says(s: &State, t: &'static Tokens, key: &str, title: bool, words: &str, rest: Vec<El>) -> El {
    let c = &t.colors;
    let mut name = row().gap(6.0).items_center().child(text(NINA.name).font(sans(12.0, 500.0, 16.0)).color(c.foreground));
    if title {
        name = name.child(text(NINA.job).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    row()
        .key(key.to_owned())
        .w_full()
        .gap(12.0)
        .items_start()
        .child(face(s, NINA.face, 28.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(name)
                .child(text(words.to_owned()).key("words").font(sans(16.0, 400.0, 24.0)).color(c.foreground).wrap().w_full())
                .children(rest),
        )
}

/// Nina's question, the user's answer, and who she suggests.
fn meet(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let run = &s.first_run.crew;
    let mut out = col().w_full().gap(18.0);
    let Some(asked) = &run.asked else {
        let send = touch(
            Button::new("Suggest people")
                .size(ButtonSize::Sm)
                .disabled(run.answer.text.trim().is_empty())
                .build(t)
                .key("crew-meet-suggest")
                .on_press(|s: &mut State| s.suggest_crew()),
            phone,
        );
        let ask = answer_box(s, t, phone, "crew-meet-answer", "Your business, and the work that eats your day", send).mt(8.0);
        return out.child(nina_says(s, t, "question", true, QUESTION, vec![ask]));
    };
    out = out.child(nina_says(s, t, "question", true, QUESTION, Vec::new()));
    let mut said = row().key("answer").w_full().gap(8.0).items_center().justify_end();
    if !run.started() {
        said = said.child(touch(
            Button::new("Change")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .key("crew-meet-change")
                .on_press(|s: &mut State| s.change_crew_answer()),
            phone,
        ));
    }
    out = out.child(
        said.child(
            text(asked.answer.clone())
                .key("crew-meet-said")
                .font(sans(16.0, 400.0, 24.0))
                .color(c.foreground)
                .wrap()
                .max_w(if phone { 260.0 } else { 480.0 })
                .px(14.0)
                .py(8.0)
                .radius(16.0)
                .fill(c.muted),
        ),
    );
    let words = if asked.matched {
        "Then I'd start with these. Untick anyone you don't need."
    } else {
        "Here's a common start. Untick anyone you don't need."
    };
    let rows = run.people.iter().enumerate().map(|(at, p)| person_row(s, t, at, p, phone)).collect();
    out.child(nina_says(s, t, "suggestion", false, words, vec![
        card(t, "crew-meet-people", rows).mt(6.0),
        foot(s, t, phone).mt(6.0),
        actions(s, t, phone).mt(14.0),
    ]))
}

/// What the hires share, or what is in the way of hiring.
fn foot(s: &State, t: &'static Tokens, phone: bool) -> El {
    let run = &s.first_run.crew;
    let words = if s.crew_hires_offline() {
        "Waiting for the connection. Hiring goes on by itself once it is back.".to_owned()
    } else if let Some(reason) = s.crew.hire_blocked() {
        reason
    } else if run.unnamed() {
        "Give everyone a name.".to_owned()
    } else if let Some(agent) = s.crew_run_agent() {
        format!("Everyone starts on {} and is set to Ask me first. Change either per member later.", agent.name)
    } else {
        let set_up = Button::new("Set up an AI").variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t).key("crew-meet-set-up-ai").on_press(
            |s: &mut State| {
                if s.first_run.crew.in_crew {
                    s.open_settings(Some(model::settings::agents::PAGE));
                } else {
                    s.crew_step_back();
                }
            },
        );
        return row()
            .key("crew-meet-foot")
            .w_full()
            .flex_wrap()
            .gap(8.0)
            .items_center()
            .child(note(t, "Your crew needs an AI to think with before you can hire.", phone))
            .child(touch(set_up, phone));
    };
    note(t, words, phone).key("crew-meet-foot").role("status").w_full()
}

fn actions(s: &State, t: &'static Tokens, phone: bool) -> El {
    let run = &s.first_run.crew;
    let left = run.to_hire();
    let mut out = footer();
    if run.running {
        return out.child(touch(Button::new("Hiring…").size(ButtonSize::Sm).disabled(true).build(t).key("crew-meet-hire"), phone));
    }
    out = out.child(touch(
        Button::new("Add someone else")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .build(t)
            .key("crew-meet-add")
            .on_press(|s: &mut State| s.add_candidate()),
        phone,
    ));
    // Someone is hired already: a refusal does not hold the user here.
    if run.hired() > 0 {
        out = out.child(touch(
            Button::new(if run.in_crew { "Go to Today" } else { "Continue" })
                .variant(if left == 0 { ButtonVariant::Default } else { ButtonVariant::Secondary })
                .size(ButtonSize::Sm)
                .build(t)
                .key("crew-meet-continue")
                .on_press(|s: &mut State| s.leave_meet()),
            phone,
        ));
    }
    if left > 0 || run.hired() == 0 {
        out = out.child(touch(
            Button::new(if left == 0 { "Hire".to_owned() } else { format!("Hire {left}") })
                .size(ButtonSize::Sm)
                .disabled(!s.can_hire_people())
                .build(t)
                .key("crew-meet-hire")
                .on_press(|s: &mut State| s.hire_people()),
            phone,
        ));
    }
    out
}

/// One person: face, name and job, what they do, and their switch or how their hire is going.
fn person_row(s: &State, t: &'static Tokens, at: usize, p: &Candidate, phone: bool) -> El {
    let c = &t.colors;
    let running = s.first_run.crew.running;
    let mut words = col().key("words").grow(1.0).min_w(0.0).gap(if phone { 2.0 } else { 0.0 });
    let who = match (p.name.text.trim(), p.job.text.trim()) {
        ("", _) => "Someone new".to_owned(),
        (name, "") => name.to_owned(),
        (name, job) => format!("{name} · {job}"),
    };
    let editable = p.person.is_none() && p.to_hire() && !running;
    match p.person {
        Some(Person { line, .. }) => {
            words = words.child(named(t, who.clone(), phone).single_line().truncate()).child(note(t, *line, phone).w_full());
        }
        None if editable => words = words.child(new_person(p, t, at, phone)),
        None => words = words.child(named(t, who.clone(), phone).single_line().truncate()),
    }
    if let Hire::Failed(why) = &p.hire {
        words = words.child(text(why.clone()).key("why").font(small(phone, 400.0)).color(c.destructive).role("alert").wrap().w_full());
    }
    let mut end = row().key("end").gap(12.0).items_center();
    end = match &p.hire {
        Hire::Idle => end.child(
            Switch::new(p.on)
                .size(SwitchSize::Sm)
                .label(format!("Hire {who}"))
                .disabled(running)
                .build(t)
                .key(format!("crew-meet-switch-{at}"))
                .on_press(move |s: &mut State| s.toggle_candidate(at)),
        ),
        Hire::Waiting => end.child(status_word(t, "status", StatusTone::Muted, "Waiting", false)),
        Hire::Hiring => end.child(status_word(t, "status", StatusTone::Muted, "Hiring…", true)),
        Hire::Hired => end.child(status_word(t, "status", StatusTone::Success, "Hired", false)),
        Hire::Failed(_) => end.child(status_word(t, "status", StatusTone::Danger, "Not hired", false)).child(touch(
            Button::new("Try again")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("crew-meet-retry-{at}"))
                .on_press(move |s: &mut State| s.hire_again(at)),
            phone,
        )),
    };
    row()
        .key(format!("crew-meet-person-{at}"))
        .w_full()
        .min_h(if phone { 60.0 } else { 52.0 })
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(face(s, p.face, 32.0))
        .child(words)
        .child(end)
}

/// The two fields of a person the user adds by hand.
fn new_person(p: &Candidate, t: &'static Tokens, at: usize, phone: bool) -> El {
    let field = |edit, label: &'static str, hint: &'static str, job: bool| {
        Input::new(edit)
            .label(label)
            .placeholder(hint)
            .coarse(phone)
            .build(t)
            .key(format!("crew-meet-{}-{at}", if job { "job" } else { "name" }))
            .max_len(MAX_NAME)
            .min_w(120.0)
            .w(0.0)
            .grow(1.0)
            .on_edit_menu(move |s: &mut State| s.first_run.crew.field(at, job))
    };
    row()
        .w_full()
        .flex_wrap()
        .gap(8.0)
        .child(field(&p.name, "Name", "Name", false))
        .child(field(&p.job, "Job", "Job, like Packing", true))
}

/// The field the user answers Nina in, on its raised card, with `send` under it.
pub(super) fn answer_box(s: &State, t: &'static Tokens, phone: bool, key: &'static str, hint: &str, send: El) -> El {
    let c = &t.colors;
    let field = Textarea::new(&s.first_run.crew.answer)
        .label("What takes up most of your day?")
        .placeholder(hint)
        .coarse(phone)
        .build(t)
        .key(key)
        .min_h(if phone { 48.0 } else { 24.0 })
        .max_h(200.0)
        .px(0.0)
        .py(0.0)
        .radius(0.0)
        .fill(c.card.alpha(0.0))
        .border(0.0, c.border)
        .hover_border(c.card.alpha(0.0))
        .focus_within_ring(0.0, 0.0, c.focus_ring)
        .max_len(model::crew::MAX_ROLE_BYTES / 4)
        .on_edit_menu(|s: &mut State| &mut s.first_run.crew.answer)
        // Enter sends, as in a chat; on a phone it is the keyboard's new line.
        .on_input_key(move |s: &mut State, key, _| {
            if phone || key.key != rune::Key::Enter || key.mods.shift {
                return false;
            }
            s.suggest_crew();
            true
        });
    shadows(
        col()
            .key(format!("{key}-card"))
            .w_full()
            .pl(16.0)
            .pr(10.0)
            .pt(14.0)
            .pb(10.0)
            .gap(8.0)
            .radius(20.0)
            .fill(c.card)
            .child(field)
            .child(row().w_full().justify_end().child(send)),
        &t.shadows.shadow_control,
    )
}
