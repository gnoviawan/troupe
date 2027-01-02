//! Crew's first run on screen: the welcome choice and Crew's three steps (connect an AI, meet
//! Crew Master and hire, apps and alerts). Meet also draws inside Crew's Today when nobody is hired.

use model::crew::{OUTDATED, WorkspaceMode};
use model::crew_face::{Face, FaceState};
use model::crew_first_run::{CREW_MASTER, Person, person};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use ui::paint::shadows;
use ui::settings::{StatusTone, card, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Switch, SwitchSize, Textarea};

use super::first_run::{Candidate, CrewCard, Hire, MAX_NAME, Step};
use crate::State;

/// How a sentence about something that failed ends.
pub(super) const TRY_AGAIN: &str = " Try again.";

const QUESTION: &str = "Hi, I'm Crew Master. I hand jobs to the right person and tell you what needs you. What's your business, and what eats most of your day?";

/// Where every step starts, in points under its bar: 112 from the window's top edge.
const TOP: f32 = 112.0 - ui::shell::TOP_ROW;

pub(super) fn button_size(phone: bool, desktop: ButtonSize) -> ButtonSize {
    if phone { ButtonSize::Touch } else { desktop }
}

/// Quiet words: 12 px, 15 px on a phone.
pub(super) fn note(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    text(words.into()).font(small(phone, 400.0)).color(t.colors.muted_foreground).wrap()
}

pub(super) fn small(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
}

/// A row's name: 12 px, 15 px on a phone.
pub(super) fn named(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    let font = if phone { sans(15.0, 500.0, 20.0) } else { sans(12.0, 500.0, 16.0) };
    text(words.into()).font(font).color(t.colors.foreground)
}

/// A row's state: the kit's dot and word on a desktop, words a phone can read on a phone.
pub(super) fn state_word(t: &Tokens, tone: StatusTone, words: &str, pending: bool, phone: bool) -> El {
    if !phone {
        return status_word(t, "status", tone, words, pending);
    }
    let ink = match tone {
        StatusTone::Warning => t.colors.warning,
        StatusTone::Danger => t.colors.destructive,
        StatusTone::Success | StatusTone::Muted => t.colors.muted_foreground,
    };
    let out = row().key("status").role("status").label(words.to_owned()).gap(6.0).items_center();
    let out = if pending { out.child(ui::Spinner::new().size(12.0).decorative().build(ink, false).key("spinner")) } else { out };
    out.child(text(words.to_owned()).font(small(true, 400.0)).color(ink).single_line())
}

pub(super) fn face(s: &State, face: Face, side: f32) -> El {
    s.crew_faces.view(face, FaceState::Idle, side, ui::crew_face::Motion::Still)
}

/// The step's bar: the mark, the way back, and where this step is. On a phone the way back takes
/// the mark's place.
fn top_bar(t: &'static Tokens, place: El, back: Option<El>, phone: bool) -> El {
    let mut bar = row().key("onboarding-bar").w_full().h(ui::shell::TOP_ROW).gap(8.0).items_center();
    bar = if phone && back.is_some() { bar.pl(8.0).pr(16.0) } else { bar.px(16.0) };
    if !(phone && back.is_some()) {
        bar = bar.child(row().size(28.0, 28.0).center().child(icon(&ui::shell::TROUPE_MARK, 18.0).color(t.colors.foreground).a11y_hidden()));
    }
    bar.children(back).child(place.grow(1.0).min_w(0.0))
}

fn back_button(t: &'static Tokens, phone: bool, busy: bool) -> El {
    let back = if phone {
        ui::mobile::icon_button(t, &i::CHEVRON_LEFT, "Back").disabled(busy)
    } else {
        Button::new("Back").variant(ButtonVariant::Ghost).size(ButtonSize::Xs).icon(&i::CHEVRON_LEFT).disabled(busy).build(t)
    };
    back.key("onboarding-back").on_press(|s: &mut State| s.crew_step_back())
}

/// A whole-window step: the bar, then one column that scrolls under it. `foot` stays at the
/// window's bottom edge.
fn page(t: &'static Tokens, key: &str, bar: El, width: f32, phone: bool, body: El, foot: Option<El>) -> El {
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
                    .pt(if phone { 16.0 } else { TOP })
                    .pb(40.0)
                    .child(column),
            )
            .thin_bar(t),
        )
        .children(foot)
}

pub(super) fn heading(t: &Tokens, words: &str, under: El) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(words.to_owned()).font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(t.colors.foreground).wrap().role("heading"))
        .child(under.w_full())
}

pub(super) fn footer() -> El {
    row().key("footer").w_full().flex_wrap().gap(8.0).items_center().justify_end()
}

/// The way on of a step on a phone, where the thumb is: `words`, then the buttons one under the
/// other as wide as the phone, the blue one first. The page scrolls away under the line on its top.
pub(super) fn phone_foot(t: &Tokens, words: Option<El>, buttons: impl IntoIterator<Item = El>) -> El {
    col()
        .key("onboarding-foot")
        .w_full()
        .px(16.0)
        .pt(12.0)
        .pb(16.0 + ui::overlay::mobile_sheet::safe_area_bottom())
        .gap(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border)
        .children(words)
        .children(buttons.into_iter().map(El::w_full))
}

/// The welcome screen: Crew or Code.
pub(crate) fn welcome(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let offer = s.crew_card();
    let picked = s.first_run_choice();
    let mut faces = row().key("faces").gap(6.0).items_center();
    for person in ["Inbox", "Customer chat", "Bookkeeping", "Instagram"].into_iter().filter_map(person) {
        faces = faces.child(face(s, person.face, 44.0));
    }
    let off = matches!(offer, CrewCard::Off(_));
    if off {
        faces = faces.opacity(0.5);
    }
    let crew_line = match &offer {
        CrewCard::On => "Hire teammates for your business. Each has a job, its own apps and a memory. You choose what each may do without asking.".to_owned(),
        CrewCard::Loading => "Loading…".to_owned(),
        CrewCard::Off(reason) => super::member_view::no_crew_words(s, reason),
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
        .size(button_size(phone, ButtonSize::Sm))
        .disabled(!ready)
        .build(t)
        .key("onboarding-start")
        .on_press(|s: &mut State| s.start_first_run());
    let update = (offer == CrewCard::Off(OUTDATED.to_owned())).then(|| super::member_view::how_to_update(t, button_size(phone, ButtonSize::Sm)));
    let mut body = col()
        .gap(20.0)
        .child(heading(t, "How do you want to use Troupe?", note(t, "You can switch any time.", phone)))
        .child(cards);
    let foot = if phone {
        body = body.children(update);
        Some(phone_foot(t, None, [next]))
    } else {
        body = body.child(footer().children(update).child(next));
        None
    };
    page(t, "onboarding-welcome", top_bar(t, named(t, "Troupe", phone), None, phone), 736.0, phone, body, foot)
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

/// Crew's own steps, in place of Code's.
pub(crate) fn screen(s: &State, t: &'static Tokens, step: Step, phone: bool, layer: &mut Vec<El>) -> El {
    let bar = |at: usize| step_bar(s, t, at, phone);
    match step {
        Step::Ai => {
            let (body, foot) = super::first_run_ai::step(s, t, phone);
            page(t, "onboarding-ai", bar(1), 560.0, phone, body, foot)
        }
        Step::Meet => {
            // Before the answer, the way on is in Crew Master's own card.
            let apart = phone && s.first_run.crew.asked.is_some();
            let foot = apart.then(|| phone_foot(t, foot(s, t, true), ways_on(s, t, true).into_iter().rev()));
            page(t, "onboarding-meet", bar(2), 640.0, phone, meet(s, t, phone, apart), foot)
        }
        Step::Apps => {
            let (body, foot) = super::first_run_apps::step(s, t, phone, layer);
            page(t, "onboarding-apps", bar(3), 560.0, phone, body, foot)
        }
    }
}

fn step_bar(s: &State, t: &'static Tokens, at: usize, phone: bool) -> El {
    let busy = s.first_run.crew.running || s.first_run.agents_step.meet_after_save;
    top_bar(t, note(t, format!("{at} of 3"), phone), Some(back_button(t, phone, busy)), phone)
}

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
        .child(row().w_full().child(back_button(t, phone, s.first_run.crew.running)))
        .child(meet(s, t, phone, false));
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

/// Crew Master says something: face, name, then whatever comes with it.
fn crew_master_says(s: &State, t: &'static Tokens, key: &str, words: &str, phone: bool, rest: Vec<El>) -> El {
    let c = &t.colors;
    let mut name = row().gap(6.0).items_center().child(named(t, CREW_MASTER.name, phone));
    if key == "question" {
        name = name.child(note(t, CREW_MASTER.job, phone));
    }
    row()
        .key(key.to_owned())
        .w_full()
        .gap(12.0)
        .items_start()
        .child(face(s, CREW_MASTER.face, 28.0))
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

/// Crew Master's question, the user's answer, and who is suggested. `apart`: the way on is in the page's
/// foot.
fn meet(s: &State, t: &'static Tokens, phone: bool, apart: bool) -> El {
    let c = &t.colors;
    let run = &s.first_run.crew;
    let mut out = col().w_full().gap(18.0);
    let Some(asked) = &run.asked else {
        let send = Button::new("Suggest people")
                .size(button_size(phone, ButtonSize::Sm))
                .disabled(run.answer.text.trim().is_empty())
                .build(t)
                .key("crew-meet-suggest")
                .on_press(|s: &mut State| s.suggest_crew());
        let ask = answer_box(s, t, phone, "crew-meet-answer", "Your business, and the work that eats your day", send).mt(8.0);
        return out.child(crew_master_says(s, t, "question", QUESTION, phone, vec![ask]));
    };
    out = out.child(crew_master_says(s, t, "question", QUESTION, phone, Vec::new()));
    let change = (!run.started()).then(|| {
        Button::new("Change")
            .variant(ButtonVariant::Ghost)
            .size(button_size(phone, ButtonSize::Xs))
            .build(t)
            .key("crew-meet-change")
            .on_press(|s: &mut State| s.change_crew_answer())
    });
    let said = text(asked.answer.clone())
        .key("crew-meet-said")
        .font(sans(16.0, 400.0, 24.0))
        .color(c.foreground)
        .wrap()
        .max_w(if phone { 260.0 } else { 480.0 })
        .px(14.0)
        .py(8.0)
        .radius(16.0)
        .fill(c.muted);
    out = out.child(if phone {
        // Beside the bubble there is no room. The place stays when the button goes, or all under it
        // would move up as the hiring begins.
        let under = row().h(44.0).mb(-12.0).items_center().children(change);
        col().key("answer").w_full().items_end().child(said).child(under)
    } else {
        row().key("answer").w_full().gap(8.0).items_center().justify_end().children(change).child(said)
    });
    let words = if asked.matched {
        "Then I'd start with these. Turn off anyone you don't need."
    } else {
        "Here's a common start. Turn off anyone you don't need."
    };
    let shared = run.shared_refusal();
    let rows = run.people.iter().enumerate().map(|(at, p)| person_row(s, t, at, p, shared.is_some(), phone)).collect();
    let mut rest: Vec<El> = Vec::new();
    rest.extend(shared.map(|why| refused(t, why, phone).key("crew-meet-refused").mt(6.0)));
    rest.push(card(t, "crew-meet-people", rows).mt(6.0));
    let add = (!run.running).then(|| add_button(t, phone));
    if apart {
        rest.extend(add.map(|add| add.w_full().mt(8.0)));
    } else {
        rest.extend(foot(s, t, phone).map(|foot| foot.mt(6.0)));
        rest.push(footer().children(add).children(ways_on(s, t, phone)).mt(14.0));
    }
    out.child(crew_master_says(s, t, "suggestion", words, phone, rest))
}

/// Why somebody could not be hired.
fn refused(t: &Tokens, why: String, phone: bool) -> El {
    text(why).font(small(phone, 400.0)).color(t.colors.destructive).role("alert").wrap().w_full()
}

/// What the hires share, or what is in the way of hiring. Nothing when nobody can be hired: the
/// list says why.
fn foot(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let run = &s.first_run.crew;
    let words = if s.crew_hires_offline() {
        "Waiting for the connection. Hiring goes on by itself once it is back.".to_owned()
    } else if let Some(reason) = s.crew.hire_blocked() {
        reason
    } else if run.unnamed() {
        "Give everyone a name.".to_owned()
    } else if run.refused_for_good() {
        return None;
    } else if let Some(agent) = s.new_hire_agent() {
        let ai = model::setup::agents::crew_name(&agent.id, &agent.name);
        // On a phone it takes room from the list over it.
        if phone {
            format!("Everyone thinks with {ai} and asks you first.")
        } else {
            format!("Everyone thinks with {ai} and is set to Ask me first. You can change both for each of them later.")
        }
    } else {
        let set_up = Button::new("Set up an AI").variant(ButtonVariant::Secondary).size(button_size(phone, ButtonSize::Xs)).build(t).key("crew-meet-set-up-ai").on_press(
            |s: &mut State| {
                if s.first_run.crew.in_crew {
                    s.open_settings(Some(model::settings::agents::PAGE));
                } else {
                    s.crew_step_back();
                }
            },
        );
        return Some(
            row()
                .key("crew-meet-foot")
                .w_full()
                .flex_wrap()
                .gap(8.0)
                .items_center()
                .child(note(t, "Your crew needs an AI to think with before you can hire.", phone))
                .child(set_up),
        );
    };
    Some(note(t, words, phone).key("crew-meet-foot").role("status").w_full())
}

fn add_button(t: &'static Tokens, phone: bool) -> El {
    Button::new("Add someone else")
        .variant(ButtonVariant::Secondary)
        .size(button_size(phone, ButtonSize::Sm))
        .build(t)
        .key("crew-meet-add")
        .on_press(|s: &mut State| s.add_candidate())
}

/// What leads on from here, the blue button last.
fn ways_on(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let run = &s.first_run.crew;
    let left = run.to_hire();
    if run.running {
        return vec![Button::new("Hiring…").size(button_size(phone, ButtonSize::Sm)).disabled(true).build(t).key("crew-meet-hire")];
    }
    let mut out = Vec::new();
    // Nobody can be hired from here. Inside Crew, Back leads out.
    if run.refused_for_good() && !run.in_crew {
        out.push(set_up_later(t, phone));
    }
    // Someone is hired already: a refusal does not hold the user here.
    if run.hired() > 0 {
        out.push(
            Button::new(if run.in_crew { "Go to Today" } else { "Continue" })
                .variant(if left == 0 { ButtonVariant::Default } else { ButtonVariant::Secondary })
                .size(button_size(phone, ButtonSize::Sm))
                .build(t)
                .key("crew-meet-continue")
                .on_press(|s: &mut State| s.leave_meet()),
        );
    }
    // One refused person has their own "Try again" and needs no second one here.
    let failed = run.failed();
    let only_failed = failed == left;
    let nobody_picked = left == 0 && run.hired() == 0 && run.refused() < run.people.len();
    if (left > 0 || nobody_picked) && !(failed == 1 && only_failed) {
        let words = match left {
            0 => "Hire".to_owned(),
            _ if only_failed => "Try again for all".to_owned(),
            _ => format!("Hire {left}"),
        };
        out.push(
            Button::new(words)
                .size(button_size(phone, ButtonSize::Sm))
                .disabled(!s.can_hire_people())
                .build(t)
                .key("crew-meet-hire")
                .on_press(|s: &mut State| s.hire_people()),
        );
    }
    out
}

/// Ends the first run with nobody hired.
pub(super) fn set_up_later(t: &'static Tokens, phone: bool) -> El {
    Button::new("Set up later")
        .variant(ButtonVariant::Ghost)
        .size(button_size(phone, ButtonSize::Sm))
        .build(t)
        .key("onboarding-later")
        .on_press(|s: &mut State| s.finish_crew_first_run())
}

/// One person: face, name and job, what they do, and their switch or how their hire is going.
/// `told`: the line over the list says why they were not hired.
fn person_row(s: &State, t: &'static Tokens, at: usize, p: &Candidate, told: bool, phone: bool) -> El {
    let running = s.first_run.crew.running;
    let mut words = col().key("words").grow(1.0).min_w(0.0).gap(if phone { 2.0 } else { 0.0 });
    let who = match (p.name.text.trim(), p.job.text.trim()) {
        ("", _) => "Someone new".to_owned(),
        (name, "") => name.to_owned(),
        (name, job) => format!("{name} · {job}"),
    };
    let editable = p.person.is_none() && p.to_hire() && !running;
    // A small phone breaks "Crew Master · Chief of staff" rather than cutting it.
    let title = named(t, who.clone(), phone);
    let title = if phone { title.wrap_anywhere().max_lines(2) } else { title.single_line().truncate() };
    match p.person {
        Some(Person { line, .. }) => {
            words = words.child(title.w_full()).child(note(t, *line, phone).w_full());
        }
        None if editable => words = words.child(new_person(p, t, at, phone)),
        None => words = words.child(title.w_full()),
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
        Hire::Waiting => end.child(state_word(t, StatusTone::Muted, "Waiting", false, phone)),
        Hire::Hiring => end.child(state_word(t, StatusTone::Muted, "Hiring…", true, phone)),
        Hire::Hired => end.child(state_word(t, StatusTone::Success, "Hired", false, phone)),
        Hire::Refused(_) => {
            let tone = if told { StatusTone::Muted } else { StatusTone::Danger };
            end.child(state_word(t, tone, "Not hired", false, phone))
        }
        Hire::Failed(_) => end
            .child(state_word(t, StatusTone::Danger, "Not hired", false, phone))
            // A phone has no room for it beside the name.
            .children((!phone).then(|| try_again(t, at, phone))),
    };
    let line = row()
        .w_full()
        .min_h(if phone { 60.0 } else { 52.0 })
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(face(s, p.face, 32.0))
        .child(words)
        .child(end);
    let out = col().key(format!("crew-meet-person-{at}")).w_full().child(line);
    let (why, again) = match &p.hire {
        Hire::Failed(why) => (why, true),
        Hire::Refused(why) if !told => (why, false),
        _ => return out,
    };
    // Under the row, so a phone gives it more width. The button there says "Try again" itself.
    let why = if phone && again { why.trim_end_matches(TRY_AGAIN) } else { why.as_str() };
    let why = refused(t, why.to_owned(), phone).key("why");
    out.child(
        col()
            .w_full()
            .gap(8.0)
            .items_start()
            .pl(58.0)
            .pr(14.0)
            .pb(12.0)
            .child(why)
            .children((phone && again).then(|| try_again(t, at, phone))),
    )
}

/// Sends one refused person again.
fn try_again(t: &'static Tokens, at: usize, phone: bool) -> El {
    Button::new("Try again")
        .variant(ButtonVariant::Secondary)
        .size(button_size(phone, ButtonSize::Xs))
        .build(t)
        .key(format!("crew-meet-retry-{at}"))
        .on_press(move |s: &mut State| s.hire_again(at))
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

/// The field the user answers Crew Master in, on its raised card, with `send` under it.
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
