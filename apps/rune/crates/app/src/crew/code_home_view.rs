//! What Crew's page in Code draws: how to start a crew (mockup 46), or who is on it, what needs
//! the user and what runs next (mockup 47). The live parts are Today's own.

use model::crew::CrewMemberView;
use model::crew_asks::Level;
use model::crew_profile::Profile;
use model::crew_routines::{RunStatus, runs_cut};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::code_hire::{Profiles, Start};
use super::code_home::{CodePage, crew_shortcut};
use super::routines::RunsOf;
use super::{approval_card, local_time, member_view, rail, today, today_routines};
use crate::State;
use crate::ids::now_ms;

/// From here "Coming up" stands beside the members.
const SPLIT: f32 = 860.0;
/// Under this the table keeps only the name and the status.
const WIDE_ROWS: f32 = 620.0;
const RUNS_ON: f32 = 150.0;
const TODAY: f32 = 70.0;
const STATUS: f32 = 110.0;

pub(super) fn page(s: &State, t: &'static Tokens, page: &CodePage, phone: bool) -> El {
    let width = s.crew_ui.pane_width.get();
    let (side, top, max) = match (phone, s.crew.members.is_empty()) {
        (true, _) => (16.0, 8.0, f32::MAX),
        (false, true) => (40.0, 56.0, 960.0),
        (false, false) => (40.0, 28.0, 1120.0),
    };
    let body = if let Some(reason) = &s.crew.unavailable {
        member_view::unavailable(t, reason, phone)
    } else if !s.crew.loaded {
        quiet(t, "Loading crew…", phone)
    } else if s.crew.members.is_empty() {
        first_run(s, t, page.pick, phone || width < WIDE_ROWS, phone)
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
            col()
                .key("code-crew-home-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(column.child(body))
                .thin_bar(t),
        )
}

fn small(phone: bool) -> f32 {
    if phone { 15.0 } else { 12.0 }
}

fn quiet(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    text(words.into()).font(sans(small(phone), 400.0, 20.0)).color(t.colors.muted_foreground).wrap()
}

fn heading(t: &Tokens, about: String, phone: bool) -> El {
    col()
        .gap(4.0)
        .child(text("Crew").font(sans(22.0, 500.0, 28.0)).color(t.colors.foreground).role("heading"))
        .child(quiet(t, about, phone).key("code-crew-home-about"))
}

fn workspace_button(s: &State, t: &'static Tokens, phone: bool) -> El {
    let mut button = Button::new("Open Crew workspace")
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm });
    if !phone {
        button = button.trailing(
            text(crew_shortcut(s)).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).a11y_hidden(),
        );
    }
    button
        .build(t)
        .label("Open Crew workspace")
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
        chip(glyph(&i::FILE_TEXT), "ROLE.md".to_owned()),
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
    let go = Button::new("Continue")
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
        .disabled(blocked.is_some() || s.crew_ui.mutation_pending)
        .build(t)
        .key("code-crew-continue")
        .on_press(|s: &mut State| {
            if let Some(pick) = s.code_page_on().map(|page| page.pick) {
                s.open_code_hire(pick);
            }
        });
    let go = match blocked {
        Some(reason) => go.help(reason),
        None => go,
    };
    col()
        .key("code-crew-first-run")
        .w_full()
        .gap(20.0)
        .child(heading(t, "Named helpers with a role, their own apps, memory and routines.".to_owned(), phone))
        .child(cards.key("code-crew-starts").w_full())
        .child(
            row()
                .w_full()
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .child(
                    quiet(t, "Your crew has a workspace of its own, in plain words.", phone)
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(200.0),
                )
                .child(workspace_button(s, t, phone))
                .child(go),
        )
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
                .child(text(about).font(sans(small(phone), 400.0, 16.0)).color(c.muted_foreground).wrap()),
        )
        .on_press(move |s: &mut State| {
            if let Some(page) = &mut s.crew_ui.code_page {
                page.pick = start;
            }
        })
}

/// What a member is doing, from what this client already knows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Paused,
    NeedsYou,
    Working,
    Idle,
}

fn doing(s: &State, m: &CrewMemberView) -> Doing {
    let busy = m.chat_id.as_deref().and_then(|chat| s.rail.live.activity.get(chat)).is_some_and(|a| a.busy);
    if m.paused || s.crew.paused_at(now_ms() as u64) {
        Doing::Paused
    } else if rail::member_waiting(s, m) > 0 {
        Doing::NeedsYou
    } else if busy {
        Doing::Working
    } else {
        Doing::Idle
    }
}

fn members(s: &State, t: &'static Tokens, width: f32, phone: bool) -> El {
    let working = s.crew.members.iter().filter(|m| doing(s, m) == Doing::Working).count();
    let waiting = today::things_waiting(s);
    let count = s.crew.members.len();
    let mut words = vec![format!("{count} member{}", if count == 1 { "" } else { "s" })];
    if waiting > 0 {
        words.push(format!("{waiting} need{} you", if waiting == 1 { "s" } else { "" }));
    }
    if working > 0 {
        words.push(format!("{working} working"));
    }
    let head = row()
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .child(heading(t, words.join(" · "), phone).grow(1.0).flex_basis(0.0).min_w(180.0))
        .child(workspace_button(s, t, phone));
    let body = if phone { 15.0 } else { 14.0 };
    let asks = approval_card::today_group(s, t, phone);
    let needs = today::board(s).needs_you;
    let nothing = asks.is_none() && needs.is_empty();
    let left = col()
        .min_w(0.0)
        .gap(20.0)
        .children(if phone { super::code_rail::opening(s, t, true) } else { Vec::new() })
        .children(asks)
        .children((!needs.is_empty()).then(|| today::section(s, t, "Needs you", &needs, phone, body)))
        .children(nothing.then(|| quiet(t, "Nothing needs you right now.", phone)))
        .child(table(s, t, !phone && width >= WIDE_ROWS, phone))
        .children(groups(s, t, phone));
    let next = boxed(t, "code-crew-coming-up").child(card_title(t, "Coming up", phone)).children(
        today_routines::coming_up_rows(s, t, phone)
            .into_iter()
            .map(|line| row().w_full().px(16.0).py(4.0).border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border).child(line.grow(1.0).min_w(0.0))),
    );
    let columns = if !phone && width >= SPLIT {
        row().gap(20.0).items_start().child(left.grow(1.0)).child(next.w(300.0))
    } else {
        col().gap(20.0).child(left.w_full()).child(next.w_full())
    };
    col().key("code-crew-members").w_full().gap(20.0).child(head).child(columns.w_full())
}

fn boxed(t: &Tokens, key: &str) -> El {
    col().key(key.to_owned()).radius(12.0).fill(t.colors.card).border(1.0, t.colors.border)
}

fn card_title(t: &Tokens, title: &str, phone: bool) -> El {
    row().w_full().h(44.0).px(16.0).items_center().child(
        text(title.to_owned())
            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
            .color(t.colors.foreground)
            .role("heading")
            .grow(1.0),
    )
}

/// How many routine runs `member` started today. Chat turns are not counted anywhere. None
/// until the runs are read; "3+" when the host's list may not reach back to midnight.
fn runs_today(s: &State, member: &str) -> Option<String> {
    let runs = s.crew_ui.routines.runs(&RunsOf::Today).filter(|runs| runs.loaded)?;
    let midnight = crate::ids::day_start(now_ms()) as i64;
    let count = runs
        .rows
        .iter()
        .filter(|run| run.member_id == member && run.started_at >= midnight && run.status != RunStatus::Skipped)
        .count();
    Some(match (runs_cut(&runs.rows, midnight), count) {
        (true, count) => format!("{count}+ runs"),
        (false, 1) => "1 run".to_owned(),
        (false, count) => format!("{count} runs"),
    })
}

fn table(s: &State, t: &'static Tokens, wide: bool, phone: bool) -> El {
    let c = &t.colors;
    let rule = |e: El| e.border_sides([1.0, 0.0, 0.0, 0.0], c.border);
    let title = card_title(t, "Members", phone).child(
        Button::new("Settings")
            .variant(ButtonVariant::Ghost)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .label("Crew settings, in the Crew workspace")
            .key("code-crew-settings")
            .on_press(|s: &mut State| s.leave_code_for(model::crew::CrewPage::Settings)),
    );
    let head = wide.then(|| {
        let word = |words: &str| text(words.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line();
        rule(row().w_full().h(32.0).px(16.0).gap(10.0).items_center())
            .child(el().w(24.0))
            .child(word("Name").grow(1.0).flex_basis(0.0))
            .child(word("Runs on").w(RUNS_ON))
            .child(word("Today").w(TODAY).align(rune::Align::End))
            .child(word("Status").w(STATUS).align(rune::Align::End))
    });
    // The column names stand on the first row with no rule between.
    let rows = s.crew.members.iter().enumerate().map(|(n, m)| {
        let line = member_row(s, t, m, wide, phone);
        if wide && n == 0 { line } else { rule(line) }
    });
    boxed(t, "code-crew-table").w_full().clip_rounded(12.0).child(title).children(head).children(rows)
}

/// The crew's groups. None before the first one.
fn groups(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let c = &t.colors;
    let groups = super::group_rail::listed(s);
    if groups.is_empty() {
        return None;
    }
    let line = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(small(phone), weight, if phone { 20.0 } else { 16.0 })).color(ink).single_line().truncate()
    };
    let rows = groups.into_iter().map(|group| {
        let about = group.summary(&s.crew.members);
        let working = s.crew_ui.rooms.running(&group.id) > 0;
        let id = group.id.clone();
        row()
            .key(format!("code-crew-group-{}", group.id))
            .role("button")
            .label(format!("Open {} in the Crew workspace. {about}", group.name))
            .w_full()
            .min_h(if phone { 60.0 } else { 48.0 })
            .px(16.0)
            .py(4.0)
            .gap(10.0)
            .items_center()
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
            .focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .child(super::group_faces::faces(s, &group, if phone { 32.0 } else { 24.0 }, c.card))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(line(group.name.clone(), 500.0, c.foreground))
                    .child(line(about, 400.0, c.muted_foreground)),
            )
            .children(working.then(|| line("Working".to_owned(), 400.0, c.muted_foreground)))
            .on_press(move |s: &mut State| s.open_group_from_code(&id))
    });
    Some(boxed(t, "code-crew-groups").w_full().clip_rounded(12.0).child(card_title(t, "Groups", phone)).children(rows))
}

fn member_row(s: &State, t: &'static Tokens, m: &CrewMemberView, wide: bool, phone: bool) -> El {
    let c = &t.colors;
    let line = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(small(phone), weight, if phone { 20.0 } else { 16.0 })).color(ink).single_line().truncate()
    };
    let doing = doing(s, m);
    let now = happening(s, m, doing);
    let name = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .child(line(m.name.clone(), 500.0, c.foreground))
        .children((!m.job.is_empty()).then(|| line(m.job.clone(), 400.0, c.muted_foreground)));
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
        .children(wide.then(|| row().w(RUNS_ON).child(super::code_chat::member_runs(s, t, m, false).fill(c.card).px(0.0))))
        .children(wide.then(|| {
            let runs = runs_today(s, &m.id).unwrap_or_default();
            line(runs, 400.0, c.muted_foreground).w(TODAY).align(rune::Align::End).key(format!("code-crew-runs-{}", m.id))
        }))
        .child(row().w(STATUS).justify_end().child(status(t, m, doing, phone)))
        .on_press(move |s: &mut State| s.open_code_crew_member(&id))
}

/// One line on what happens now: what they ask, that they are at work, or what runs next.
fn happening(s: &State, m: &CrewMemberView, doing: Doing) -> String {
    match doing {
        Doing::Paused => "Starts nothing while paused".to_owned(),
        Doing::Working => "Working in the chat".to_owned(),
        Doing::NeedsYou => s
            .crew_ui
            .approvals
            .pending()
            .find(|r| s.crew_approval_member(r).is_some_and(|x| x.id == m.id))
            .map_or_else(|| "Waiting for your answer".to_owned(), |r| r.title.clone()),
        Doing::Idle => {
            let now = now_ms() as i64;
            let next = s.crew_ui.routines.list.coming_up(now, 1, |id, at| id != m.id || super::routine_parts::held(s, id, at));
            match next.first() {
                Some((at, routine)) => format!("{}, {}", routine.name, local_time::slot(*at, now)),
                None if model::crew_intro::is_new(m, &s.rail.live.activity, now_ms() as u64) => "Just hired".to_owned(),
                None => "Nothing right now".to_owned(),
            }
        }
    }
}

fn status(t: &Tokens, m: &CrewMemberView, doing: Doing, phone: bool) -> El {
    let c = &t.colors;
    let word = |words: &str, ink: rune::Color, weight: f32| {
        text(words.to_owned()).font(sans(small(phone), weight, 16.0)).color(ink).single_line()
    };
    match doing {
        Doing::Paused => word("Paused", c.muted_foreground, 400.0),
        Doing::Idle => word("Idle", c.muted_foreground, 400.0),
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
        Doing::NeedsYou => row()
            .h(if phone { 24.0 } else { 18.0 })
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .fill(c.warning.alpha(0.10))
            .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
            .child(word("Needs you", c.warning, 500.0)),
    }
}
