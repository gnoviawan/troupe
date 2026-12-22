//! Crew Today: Needs you and Working now from chat activity, then the empty-state copy.
//! A row opens that chat inside the Crew shell.

use model::crew::{self, CrewPage, TodayRow};
use model::workspace::Tab;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

use crate::State;

/// The synthetic tab `chat_view::tab_body` needs to draw a chat outside the Code tabs.
#[must_use]
pub fn chat_tab(session_id: &str) -> Tab {
    Tab::AgentChat {
        id: format!("crew-{session_id}"),
        session_id: session_id.to_owned(),
        mount_key: None,
    }
}

/// Today, a chat, or the Settings placeholder.
pub fn main_pane(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    if s.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none()) {
        return super::hire::page(s, t, phone);
    }
    match &s.crew.crew_page {
        CrewPage::Chat { session_id } => chat_pane(s, t, session_id, phone),
        CrewPage::Settings => settings_pane(t, phone),
        CrewPage::Member { id } => super::member_view::pane(s, t, id, phone, layer),
        CrewPage::Group { id } => placeholder(
            t,
            phone,
            &format!("Group {id}"),
            "No group conversations yet.",
        ),
        CrewPage::Schedule => placeholder(
            t,
            phone,
            "Schedule",
            "Nothing scheduled yet. Routines will appear here when available.",
        ),
        CrewPage::Activity => placeholder(
            t,
            phone,
            "Activity",
            "Nothing finished yet. What your crew finishes shows up here.",
        ),
        CrewPage::Today => today_pane(s, t, phone),
    }
}

fn chat_pane(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> El {
    let tab = chat_tab(session_id);
    let place = if phone {
        ui::composer::view::Place::Phone
    } else {
        ui::composer::view::Place::Chat
    };
    let title = crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Chat".to_owned());
    let mut pane = col().key("crew-chat").grow(1.0).w_full().min_h(0.0);
    if !phone {
        pane = pane.child(top_bar(t, &title, Some(session_id)));
    }
    pane.children(crate::chat_view::tab_body(s, t, &tab, place))
}

/// The chats that need the user and have no request in "Waiting on you", plus every waiting
/// request: Today's heading, the rail and the phone header all show this count.
pub(super) fn things_waiting(s: &State) -> usize {
    let approvals = &s.crew_ui.approvals;
    let asked = |chat: &str| approvals.pending().any(|r| r.session_id == chat);
    crew::needs_you(&s.rail.live.activity, |chat| !asked(chat)) + approvals.pending_count()
}

fn today_pane(s: &State, t: &'static Tokens, phone: bool) -> El {
    let mut board = crew::today_board(&s.rail.live.activity, |id| chat_title(s, id));
    // A chat whose request shows in "Waiting on you" is not listed twice.
    let waiting: std::collections::BTreeSet<&str> = s
        .crew_ui
        .approvals
        .pending()
        .map(|r| r.session_id.as_str())
        .collect();
    board.needs_you.retain(|r| !waiting.contains(r.session_id.as_str()));
    let waiting_group = super::approval_card::today_group(s, t, phone);
    let things = things_waiting(s);
    let pad = if phone { 16.0 } else { 72.0 };
    let title_size = 22.0;
    let body_size = if phone { 15.0 } else { 14.0 };
    let mut body = col()
        .key("crew-today-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(pad)
        .pt(if phone { 16.0 } else { 36.0 })
        .gap(20.0);
    body = body.child(
        text(if things == 0 {
            "Your crew is settling in".to_owned()
        } else {
            model::crew::needs_you_title(things)
        })
        .font(sans(title_size, 500.0, 28.0))
        .color(t.colors.foreground)
        .role("heading"),
    );

    if s.crew.members.is_empty()
        && board.needs_you.is_empty()
        && board.working.is_empty()
        && waiting_group.is_none()
    {
        return col()
            .key("crew-today")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(if phone { col() } else { today_bar(s, t) })
            .child(
                zero_members(s, t, phone, pad)
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    }),
            );
    }

    body = body.child(team_prompt(s, t, phone));
    if let Some(reason) = &s.crew.unavailable {
        body = body.child(super::member_view::unavailable(t, reason, phone));
    }
    let has_waiting = waiting_group.is_some();
    if let Some(group) = waiting_group {
        body = body.child(group);
    }
    if !board.needs_you.is_empty() {
        body = body.child(section(
            s,
            t,
            "Needs you",
            &board.needs_you,
            phone,
            body_size,
        ));
    }
    if !board.working.is_empty() {
        body = body.child(section(
            s,
            t,
            "Working now",
            &board.working,
            phone,
            body_size,
        ));
    }
    if board.needs_you.is_empty() && board.working.is_empty() && !has_waiting {
        body = body.child(
            text("Nothing needs you right now.")
                .font(sans(body_size, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        );
    }
    col()
        .key("crew-today")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(if phone { col() } else { today_bar(s, t) })
        .child(if phone {
            body.scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
        } else {
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body.scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }))
                .child(
                    col()
                        .w(280.0)
                        .pr(48.0)
                        .pt(140.0)
                        .gap(16.0)
                        .child(
                            text("Coming up")
                                .font(sans(14.0, 500.0, 20.0))
                                .color(t.colors.foreground),
                        )
                        .child(
                            text("Nothing scheduled yet.")
                                .font(sans(12.0, 400.0, 20.0))
                                .color(t.colors.muted_foreground),
                        )
                        .child(
                            text("Done today")
                                .font(sans(14.0, 500.0, 20.0))
                                .color(t.colors.foreground),
                        )
                        .child(
                            text("Nothing yet. What your crew finishes shows up here.")
                                .font(sans(12.0, 400.0, 20.0))
                                .color(t.colors.muted_foreground)
                                .wrap(),
                        ),
                )
        })
}

fn zero_members(s: &State, t: &'static Tokens, phone: bool, pad: f32) -> El {
    let body = if phone { 15.0 } else { 14.0 };
    if let Some(reason) = &s.crew.unavailable {
        return col()
            .key("crew-today-zero")
            .w_full()
            .px(pad)
            .pt(if phone { 24.0 } else { 36.0 })
            .child(super::member_view::unavailable(t, reason, phone));
    }
    let mut jobs = row().w_full().gap(16.0).flex_wrap();
    for (job, face, _) in model::crew::JOBS {
        jobs = jobs.child(
            col()
                .w(112.0)
                .gap(8.0)
                .role("button")
                .label(job)
                .focusable(s.crew.hire_blocked().is_none())
                .child(s.crew_faces.view(
                    face,
                    model::crew_face::FaceState::Idle,
                    108.0,
                    ui::crew_face::Motion::Still,
                ))
                .child(
                    text(job)
                        .font(sans(15.0, 500.0, 24.0))
                        .color(t.colors.foreground),
                )
                .on_press(move |s: &mut State| {
                    s.edit_crew_member(None);
                    s.crew_job(job);
                }),
        );
    }
    col()
        .key("crew-today-zero")
        .w_full()
        .px(pad)
        .pt(if phone { 24.0 } else { 36.0 })
        .gap(16.0)
        .child(
            text("No one on your crew yet")
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .child(
            text("Hire your first teammate to start handing work off.")
                .font(sans(body, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        )
        .child(
            text("Pick a job")
                .font(sans(15.0, 500.0, 24.0))
                .color(t.colors.foreground),
        )
        .child(jobs)
        .child(super::rail::hire_help(
            s,
            ui::Button::new("Hire your first teammate")
                .disabled(s.crew.hire_blocked().is_some())
                .build(t)
                .key("crew-hire-first")
                .on_press(|s: &mut State| s.edit_crew_member(None)),
        ))
}

fn section(
    s: &State,
    t: &'static Tokens,
    title: &str,
    rows: &[TodayRow],
    phone: bool,
    body: f32,
) -> El {
    let mut list = col()
        .key(format!(
            "crew-today-{}",
            title.to_lowercase().replace(' ', "-")
        ))
        .w_full()
        .gap(4.0);
    list = list.child(
        text(title.to_owned())
            .font(sans(12.0, 500.0, 16.0))
            .color(t.colors.muted_foreground),
    );
    for row_data in rows {
        list = list.child(today_row(s, t, row_data, phone, body));
    }
    list
}

fn today_row(s: &State, t: &'static Tokens, row_data: &TodayRow, phone: bool, body: f32) -> El {
    let id = row_data.session_id.clone();
    let h = if phone { 44.0 } else { 36.0 };
    let side = if phone { 28.0 } else { 24.0 };
    // A teammate's home chat shows the teammate; any other chat keeps its initials.
    let mark = s
        .crew
        .members
        .iter()
        .find(|m| m.chat_id.as_deref() == Some(id.as_str()))
        .map_or_else(
            || initials(t, &row_data.title, side),
            |m| super::member_view::avatar(s, m, side, ui::crew_face::Motion::Ambient),
        );
    row()
        .key(format!("crew-today-row-{}", row_data.session_id))
        .role("button")
        .label(row_data.title.clone())
        .w_full()
        .h(h)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .press(t.colors.row_hover)
        .focusable(true)
        .child(mark)
        .child(
            text(row_data.title.clone())
                .font(sans(body, 400.0, 20.0))
                .color(t.colors.foreground)
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .truncate(),
        )
        .on_press(move |s: &mut State| s.open_crew_chat(&id))
}

fn settings_pane(t: &'static Tokens, phone: bool) -> El {
    placeholder(
        t,
        phone,
        "Settings",
        "Open Settings to manage your workspace preferences.",
    )
}

fn placeholder(t: &'static Tokens, phone: bool, title: &str, copy: &str) -> El {
    col()
        .key("crew-placeholder")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(if phone {
            col()
        } else {
            top_bar(t, title, None)
        })
        .child(
            col()
                .px(if phone { 16.0 } else { 48.0 })
                .pt(24.0)
                .gap(8.0)
                .child(
                    text(title.to_owned())
                        .font(sans(22.0, 500.0, 28.0))
                        .color(t.colors.foreground)
                        .role("heading"),
                )
                .child(
                    text(copy.to_owned())
                        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        )
}

fn top_bar(t: &'static Tokens, title: &str, session: Option<&str>) -> El {
    let mut bar = row()
        .key("crew-top")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(16.0)
        .items_center()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            text(title.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground),
        );
    if session.is_some() {
        bar = bar.child(
            ui::Button::new("Today")
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::Sm)
                .build(t)
                .key("crew-back-today")
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today)),
        );
    }
    bar.child(el_drag())
}

fn el_drag() -> El {
    rune::el().grow(1.0).h_full().window_drag()
}

/// Initials circle for a chat that is no teammate's home chat.
pub fn initials(t: &Tokens, name: &str, side: f32) -> El {
    ui::settings::letter_tile(t, name, side).radius(side / 2.0)
}

fn chat_title(s: &State, session_id: &str) -> String {
    let tab = chat_tab(session_id);
    crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| session_id.to_owned())
}

fn today_bar(s: &State, t: &'static Tokens) -> El {
    row()
        .w_full()
        .h(44.0)
        .px(16.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            text("Today")
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .grow(1.0),
        )
        .child(
            ui::Button::new("Pause crew")
                .variant(ui::ButtonVariant::Ghost)
                .disabled(s.crew.read_only || s.crew_ui.mutation_pending)
                .build(t)
                .key("crew-pause-all-open")
                .on_press(|s: &mut State| s.crew_ui.pause_all = true),
        )
}

fn team_prompt(s: &State, t: &'static Tokens, phone: bool) -> El {
    let coordinator = s
        .crew
        .members
        .iter()
        .find(|m| m.job.to_lowercase().contains("chief of staff"));
    let id = coordinator.map(|m| m.id.clone());
    col()
        .w_full()
        .radius(20.0)
        .fill(t.colors.card)
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .child(
            text("Ask your crew to do something")
                .font(sans(16.0, 400.0, 24.0))
                .color(t.colors.muted_foreground),
        )
        .child(
            ui::Button::new(if id.is_some() {
                "Message your chief of staff"
            } else {
                "Pick a teammate in Crew to get started"
            })
            .variant(ui::ButtonVariant::Ghost)
            .disabled(id.is_none())
            .build(t)
            .min_h(if phone { 44.0 } else { 32.0 })
            .on_press(move |s: &mut State| {
                if let Some(id) = &id {
                    s.open_crew_member(id);
                }
            }),
        )
}
