//! What Crew's page in Code draws: how to start a crew (mockup 46), or who is on it, what needs
//! the user and what runs next (mockup 47). The live parts are Today's own. The groups, the latest of
//! Activity and the ⋯ are in `code_home_parts`.

use model::crew::CrewMemberView;
use model::crew_asks::Level;
use model::crew_profile::Profile;
use model::crew_routines::{RunStatus, runs_cut};
use model::crew_works_told::how_far;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about::{brain_agent, model_label};
use super::code_hire::{Profiles, Start};
use super::code_home::crew_shortcut;
use super::routines::RunsOf;
use super::works_today::Whose;
use super::{approval_card, code_home_parts, member_view, plan_usage, rail, rail_marks, today, today_routines};
use crate::State;
use crate::ids::now_ms;

/// From here "Coming up" stands beside the members.
const SPLIT: f32 = 860.0;
const NEXT: f32 = 300.0;
const GAP: f32 = 20.0;
const SIDE: f32 = 40.0;
/// Under this the table keeps only the name, and the status while there is one.
const WIDE_ROWS: f32 = 600.0;
const RUNS_ON: f32 = 120.0;
const TODAY: f32 = 60.0;
/// What the status keeps from the jobs of today beside it, over the 10 px between the columns.
const APART: f32 = 14.0;

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool) -> El {
    let width = s.crew_ui.pane_width.get();
    let side = super::page::side(s, phone, SIDE);
    let (top, max) = match (phone, s.crew.members.is_empty()) {
        (true, _) => (16.0, f32::MAX),
        (false, true) => (56.0, 960.0),
        (false, false) => (28.0, 1120.0),
    };
    let body = if let Some(reason) = &s.crew.unavailable {
        member_view::unavailable(s, t, reason, phone)
    } else if !s.crew.loaded {
        quiet(t, "Loading crew…", phone)
    } else if s.crew.members.is_empty() {
        first_run(s, t, s.crew_ui.code_tabs.pick, phone || width < WIDE_ROWS, phone)
    } else {
        members(s, t, width, phone)
    };
    let mut column = col().w_full().px(side).pt(top).pb(24.0);
    if !phone {
        column = column.max_w(max).self_center();
    }
    col()
        .key("code-crew-home-page")
        .role("region")
        .label("Crew")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(member_view::banner(s, t, phone))
        .child(
            super::card_places::scrolls(col(), approval_card::TODAY)
                .key("code-crew-home-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(column.child(body))
                .thin_bar(t),
        )
}

pub(super) fn small(phone: bool) -> f32 {
    if phone { 15.0 } else { 12.0 }
}

fn quiet(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    text(words.into()).font(sans(small(phone), 400.0, 20.0)).color(t.colors.muted_foreground).wrap()
}

/// A phone's bar has the title already.
fn heading(t: &Tokens, about: String, phone: bool) -> El {
    let title = text("Crew").font(sans(22.0, 500.0, 28.0)).color(t.colors.foreground).role("heading");
    col().gap(4.0).children((!phone).then_some(title)).child(quiet(t, about, phone).key("code-crew-home-about"))
}

fn workspace_button(s: &State, t: &'static Tokens, words: &'static str, variant: ButtonVariant, phone: bool) -> El {
    let mut button = Button::new(words)
        .variant(variant)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm });
    if !phone {
        button = button.trailing(
            text(crew_shortcut(s)).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).a11y_hidden(),
        );
    }
    button
        .build(t)
        .label(words)
        .key("code-crew-open-workspace")
        .on_press(|s: &mut State| s.switch_workspace(model::crew::WorkspaceMode::Crew))
}

const COPIES: &str = "Copies the agent, model and options, but not what it may do without asking.";

/// How many profiles run on an agent that the host cannot set to ask, so a new teammate on it
/// would be sent nothing.
fn cannot_ask(s: &State, profiles: &[Profile]) -> String {
    let never = |p: &&Profile| {
        let reach = s.crew.asks.as_ref().and_then(|asks| asks.agent(&p.agent_id));
        reach.is_some_and(|reach| reach.level == Level::Never)
    };
    let mut cannot = profiles.iter().filter(never);
    match (cannot.next(), cannot.count()) {
        (None, _) => String::new(),
        (Some(one), 0) => format!(" The agent of {} can't ask you first.", one.id),
        (Some(_), more) => format!(" The agents of {} of them can't ask you first.", more + 1),
    }
}

/// Nobody is hired: three ways to start.
fn first_run(s: &State, t: &'static Tokens, pick: Start, stacked: bool, phone: bool) -> El {
    let c = &t.colors;
    let faces = model::crew::JOBS.into_iter().take(3).map(|(_, face, _)| {
        s.crew_faces.view(face, model::crew_face::FaceState::Idle, 32.0, Motion::Still)
    });
    let glyph = |glyph| icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden();
    let chip = |mark: El, words: String| {
        row()
            .h(32.0)
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .fill(c.muted)
            .child(mark)
            .child(text(words).font(sans(small(phone), 400.0, 16.0)).color(c.foreground).single_line())
    };
    let profiles = s.crew_ui.profiles.list();
    let (count, about) = if profiles.is_empty() {
        let about = match &s.crew_ui.profiles {
            Profiles::Ready(_) => "None on this computer yet. Settings has a page to add them.",
            _ => COPIES,
        };
        ("Profiles".to_owned(), about.to_owned())
    } else {
        let count = format!("{} profile{}", profiles.len(), if profiles.len() == 1 { "" } else { "s" });
        let names = model::crew_profile::names(profiles);
        (count, format!("{names}. {COPIES}{}", cannot_ask(s, profiles)))
    };
    let mut cards = vec![start_card(
        t,
        Start::Job,
        pick,
        row().gap(4.0).children(faces),
        "From a job",
        "Writer, Scheduler, Orders and more. The role is filled in.".to_owned(),
        phone,
    )];
    if s.crew_ui.profiles != Profiles::Hidden {
        cards.push(start_card(t, Start::Profile, pick, chip(glyph(&i::GIT_BRANCH), count), "From a sub-agent profile", about, phone));
    }
    cards.push(start_card(
        t,
        Start::Blank,
        pick,
        row().h(32.0).items_center().child(icon(&i::EDIT, 20.0).color(c.muted_foreground).a11y_hidden()),
        "Blank",
        "Name it and write the role yourself.".to_owned(),
        phone,
    ));
    let cards = if stacked {
        col().gap(12.0).children(cards)
    } else {
        row().gap(12.0).items_stretch().children(cards.into_iter().map(|card| card.grow(1.0).flex_basis(0.0).min_w(0.0)))
    };
    let blocked = s.crew.hire_blocked();
    let go = Button::new("Hire someone")
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
        .disabled(blocked.is_some() || s.crew_ui.mutation_pending)
        .build(t)
        .key("code-crew-continue")
        .on_press(|s: &mut State| s.open_code_hire(s.crew_ui.code_tabs.pick));
    let go = match blocked {
        Some(reason) => go.help(reason),
        None => go,
    };
    let look = workspace_button(s, t, "Have a look at the Crew workspace", ButtonVariant::Ghost, phone);
    let ways = if super::page::is_tight(s, phone) {
        // On a line of its own its words begin where everything else does.
        col().w_full().gap(12.0).items_start().child(go).child(look.ml(if phone { -16.0 } else { -12.0 }))
    } else {
        row().w_full().gap(12.0).items_center().child(go).child(look)
    };
    col()
        .key("code-crew-first-run")
        .w_full()
        .gap(20.0)
        .child(heading(t, "Hire teammates. Each has a job, its own apps and a memory.".to_owned(), phone))
        .child(cards.key("code-crew-starts").w_full())
        .child(ways)
}

fn start_card(t: &'static Tokens, start: Start, pick: Start, mark: El, title: &str, about: String, phone: bool) -> El {
    let c = &t.colors;
    let picked = start == pick;
    col()
        .key(match start {
            Start::Job => "code-crew-start-job",
            Start::Profile => "code-crew-start-profile",
            Start::Blank => "code-crew-start-blank",
        })
        .role("button")
        .label(format!("{title}. {about}"))
        .checked(picked)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .padding(20.0)
        .gap(14.0)
        .items_start()
        .radius(12.0)
        .fill(c.card)
        .border(if picked { 1.5 } else { 1.0 }, if picked { c.foreground } else { c.border })
        .hover(c.row_hover)
        .child(mark)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(title.to_owned())
                        .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, 20.0))
                        .color(c.foreground)
                        .wrap(),
                )
                .child(text(about).font(sans(small(phone), 400.0, if phone { 20.0 } else { 16.0 })).color(c.muted_foreground).wrap()),
        )
        .on_press(move |s: &mut State| s.crew_ui.code_tabs.pick = start)
}

/// What a member is doing, from what this client already knows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Paused,
    NeedsYou,
    Working,
    Free,
}

fn doing(s: &State, m: &CrewMemberView) -> Doing {
    if m.paused || s.crew.paused_at(now_ms() as u64) {
        Doing::Paused
    } else if rail::member_waiting(s, m) > 0 {
        Doing::NeedsYou
    } else if s.member_works(m) {
        Doing::Working
    } else {
        Doing::Free
    }
}

fn members(s: &State, t: &'static Tokens, width: f32, phone: bool) -> El {
    let working = s.crew.members.iter().filter(|m| doing(s, m) == Doing::Working).count();
    let waiting = today::counted_waiting(s).unwrap_or(0);
    let count = s.crew.members.len();
    let mut words = vec![format!("{count} teammate{}", if count == 1 { "" } else { "s" })];
    if waiting > 0 {
        words.push(format!("{waiting} need{} you", if waiting == 1 { "s" } else { "" }));
    }
    if working > 0 {
        words.push(format!("{working} working"));
    }
    let split = !phone && width >= SPLIT;
    let name = heading(t, words.join(" · "), phone).grow(1.0).flex_basis(0.0).min_w(180.0);
    let ways = [workspace_button(s, t, "Open Crew workspace", ButtonVariant::Secondary, phone), code_home_parts::more_button(s, t, phone)];
    let head = row().w_full().gap(12.0).items_center().child(name);
    let head = if split {
        // Over the cards that stand beside the table.
        head.child(row().w(NEXT).shrink_by(0.0).items_center().justify_between().children(ways))
    } else {
        head.flex_wrap().children(ways)
    };
    let room = width.min(1120.0) - 2.0 * SIDE - if split { NEXT + GAP } else { 0.0 };
    let asks = approval_card::today_group(s, t, phone);
    let nothing = asks.is_none();
    let left = col()
        .min_w(0.0)
        .gap(20.0)
        .children(if phone { super::code_rail::opening(s, t, true) } else { Vec::new() })
        .children(asks)
        .children(nothing.then(|| today::not_known(s, t, phone).unwrap_or_else(|| quiet(t, "Nothing needs you right now.", phone))))
        .child(table(s, t, !phone && room >= WIDE_ROWS, phone))
        .children(code_home_parts::groups(s, t, phone))
        .children(code_home_parts::latest(s, t, phone));
    let next = boxed(t, "code-crew-coming-up").child(card_title(t, "Coming up", phone)).children(
        today_routines::coming_up_rows(s, t, phone)
            .into_iter()
            .map(|line| row().w_full().px(16.0).py(4.0).border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border).child(line.grow(1.0).min_w(0.0))),
    );
    let projects = super::projects::code_card(s, t, phone).map(El::w_full);
    let beside = col().gap(GAP).child(next.w_full()).children(projects).children(plan_usage::card(s, t, phone).map(El::w_full));
    let columns = if split {
        row().gap(GAP).items_start().child(left.grow(1.0)).child(beside.w(NEXT))
    } else {
        col().gap(GAP).child(left.w_full()).child(beside.w_full())
    };
    col().key("code-crew-members").w_full().gap(20.0).child(head).child(columns.w_full())
}

pub(super) fn boxed(t: &Tokens, key: &str) -> El {
    col().key(key.to_owned()).radius(12.0).fill(t.colors.card).border(1.0, t.colors.border)
}

pub(super) fn card_title(t: &Tokens, title: &str, phone: bool) -> El {
    row().w_full().h(44.0).px(16.0).items_center().child(
        text(title.to_owned())
            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
            .color(t.colors.foreground)
            .role("heading")
            .grow(1.0),
    )
}

/// How many jobs a routine of `member` started today. Chat turns are not counted anywhere. None
/// until the runs are read; "3+" when the host's list may not reach back to midnight.
fn jobs_today(s: &State, member: &str) -> Option<String> {
    let runs = s.crew_ui.routines.runs(&RunsOf::Today).filter(|runs| runs.loaded)?;
    let midnight = crate::ids::day_start(now_ms()) as i64;
    let count = runs
        .rows
        .iter()
        .filter(|run| run.whose.member() == Some(member) && run.started_at >= midnight && run.status != RunStatus::Skipped)
        .count();
    Some(match (runs_cut(&runs.rows, midnight), count) {
        (true, count) => format!("{count}+ jobs"),
        (false, 1) => "1 job".to_owned(),
        (false, count) => format!("{count} jobs"),
    })
}

fn table(s: &State, t: &'static Tokens, wide: bool, phone: bool) -> El {
    let c = &t.colors;
    let rule = |e: El| e.border_sides([1.0, 0.0, 0.0, 0.0], c.border);
    let title = card_title(t, "Teammates", phone).child(
        Button::new("Settings in Crew")
            .variant(ButtonVariant::Ghost)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .label("Crew settings, in the Crew workspace")
            .key("code-crew-settings")
            // Its words end where the rows do.
            .mr(if phone { -16.0 } else { -8.0 })
            .on_press(|s: &mut State| s.leave_code_for(model::crew::CrewPage::Settings)),
    );
    let head = wide.then(|| {
        let word = |words: &str| text(words.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line();
        rule(row().w_full().h(32.0).px(16.0).gap(10.0).items_center())
            .child(el().w(24.0))
            .child(word("Name").grow(1.0).flex_basis(0.0))
            .child(word("Thinks with").w(RUNS_ON))
            .child(word("Today").w(TODAY).align(rune::Align::End).mr(APART))
            .child(word("Status").grow(1.2).flex_basis(0.0).align(rune::Align::End))
    });
    // The column names stand on the first row with no rule between.
    let rows = s.crew.members.iter().enumerate().map(|(n, m)| {
        let line = member_row(s, t, m, wide, phone);
        if wide && n == 0 { line } else { rule(line) }
    });
    boxed(t, "code-crew-table").w_full().clip_rounded(12.0).child(title).children(head).children(rows)
}

fn member_row(s: &State, t: &'static Tokens, m: &CrewMemberView, wide: bool, phone: bool) -> El {
    let c = &t.colors;
    let line = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(small(phone), weight, if phone { 20.0 } else { 16.0 })).color(ink).single_line().truncate()
    };
    let doing = doing(s, m);
    let now = happening(s, m, doing);
    // A narrow row has no column for what a free teammate did, so it stands under the name.
    let under = if wide || doing != Doing::Free { m.job.clone() } else { now.clone() };
    let name = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .child(line(m.name.clone(), 500.0, c.foreground))
        .children((!under.is_empty()).then(|| line(under, 400.0, c.muted_foreground)));
    let state = match status(t, m, doing, phone) {
        Some(state) if wide => Some(row().grow(1.2).flex_basis(0.0).min_w(0.0).justify_end().child(state.key(format!("code-crew-status-{}", m.id)))),
        Some(state) => Some(state.shrink_by(0.0)),
        None => wide.then(|| line(now.clone(), 400.0, c.muted_foreground).grow(1.2).flex_basis(0.0).min_w(0.0).align(rune::Align::End)),
    };
    let id = m.id.clone();
    row()
        .key(format!("code-crew-row-{}", m.id))
        .role("button")
        .label(format!("Open {}'s chat. {now}", m.name))
        .w_full()
        .min_h(if phone { 60.0 } else { 48.0 })
        .px(16.0)
        .py(4.0)
        .gap(10.0)
        .items_center()
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .child(member_view::avatar(s, m, if phone { 32.0 } else { 24.0 }, Motion::Ambient))
        .child(name)
        .children(wide.then(|| {
            let words = line(runs_on(s, m), 400.0, c.muted_foreground).min_w(0.0).key(format!("code-crew-ai-{}", m.id));
            row().w(RUNS_ON).shrink_by(0.0).gap(6.0).items_center().children(mark(s, t, m)).child(words)
        }))
        .children(wide.then(|| {
            let jobs = jobs_today(s, &m.id).unwrap_or_default();
            line(jobs, 400.0, c.muted_foreground).w(TODAY).align(rune::Align::End).mr(APART).key(format!("code-crew-runs-{}", m.id))
        }))
        .children(state)
        .on_press(move |s: &mut State| s.open_code_crew_member(&id))
}

fn ai<'a>(s: &'a State, m: &CrewMemberView) -> Option<&'a crate::composer::AgentConfig> {
    s.session.composer.agents.iter().find(|a| a.id == brain_agent(m))
}

/// The computer does not have the AI. Until its list is read nothing is said of it.
fn not_set_up(s: &State, m: &CrewMemberView) -> bool {
    s.session.composer.agents_read && ai(s, m).is_none()
}

/// The model a teammate thinks with, else the name of the AI, as its user knows it.
fn runs_on(s: &State, m: &CrewMemberView) -> String {
    if not_set_up(s, m) {
        return "Not set up".to_owned();
    }
    let brain = m.rest.get("brain").unwrap_or(&serde_json::Value::Null);
    if brain.get("model").and_then(serde_json::Value::as_str).is_some_and(|model| !model.is_empty()) {
        return model_label(s, m);
    }
    model::setup::agents::crew_name(brain_agent(m), ai(s, m).map_or("", |a| a.name.as_str()))
}

/// The AI's mark, before its name.
fn mark(s: &State, t: &'static Tokens, m: &CrewMemberView) -> Option<El> {
    if not_set_up(s, m) || runs_on(s, m).is_empty() {
        return None;
    }
    let data = crate::agent_icons::agent_ref_data(s, brain_agent(m), ai(s, m).map(|a| a.name.as_str()));
    Some(crate::agent_icons::glyph(s, t, &data, 14.0))
}

/// The last routine they finished this week: "Finished “Weekly report”, 2 h ago".
fn finished(s: &State, member: &str) -> Option<String> {
    let runs = s.crew_ui.routines.runs(&RunsOf::Week)?;
    let done = runs.rows.iter().filter(|run| run.whose.member() == Some(member) && run.status == RunStatus::Succeeded);
    let last = done.max_by_key(|run| run.at()).filter(|run| !run.routine_name.is_empty())?;
    let age = model::crew_requests::age(last.at().max(0) as u64, now_ms() as u64);
    Some(format!("Finished “{}”, {age}", last.routine_name))
}

/// One line on what happens now: what they ask, that they are at work, or what they did last.
fn happening(s: &State, m: &CrewMemberView, doing: Doing) -> String {
    match doing {
        Doing::Paused => "Starts nothing while paused".to_owned(),
        Doing::Working => match s.job_running(Whose::Member(&m.id)) {
            Some(work) => format!("Working on {}", how_far(work)),
            None => "Working in the chat".to_owned(),
        },
        Doing::NeedsYou => s
            .crew_ui
            .approvals
            .pending()
            .find(|r| s.asks_in_own_chat(r, m))
            .map_or_else(|| "Waiting for your answer".to_owned(), |r| r.title.clone()),
        Doing::Free if rail_marks::just_hired(s, m) => "Just joined".to_owned(),
        Doing::Free => finished(s, &m.id).unwrap_or_else(|| "Free".to_owned()),
    }
}

/// None while they are free: [`happening`] has words for that.
fn status(t: &Tokens, m: &CrewMemberView, doing: Doing, phone: bool) -> Option<El> {
    let c = &t.colors;
    let word = |words: &str, ink: rune::Color, weight: f32| {
        text(words.to_owned()).font(sans(small(phone), weight, 16.0)).color(ink).single_line()
    };
    Some(match doing {
        Doing::Free => return None,
        Doing::Paused => word("Paused", c.muted_foreground, 400.0),
        Doing::Working => row()
            .gap(6.0)
            .items_center()
            .child(
                ui::Spinner::new()
                    .size(12.0)
                    .label(format!("{} is working", m.name))
                    .build(c.muted_foreground, false),
            )
            .child(word("Working", c.muted_foreground, 400.0)),
        Doing::NeedsYou => amber_mark(t, "Needs you", phone),
    })
}

/// The one amber mark of the crew: "Needs you", and "Always asks" on a request.
pub(super) fn amber_mark(t: &Tokens, words: &str, phone: bool) -> El {
    let ink = t.colors.warning;
    row()
        .h(if phone { 24.0 } else { 18.0 })
        .px(6.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(ink.alpha(0.10))
        .child(el().size(6.0, 6.0).radius(3.0).fill(ink))
        .child(text(words.to_owned()).font(sans(small(phone), 500.0, 16.0)).color(ink).single_line())
}
