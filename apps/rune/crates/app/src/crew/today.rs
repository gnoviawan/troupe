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
pub fn main_pane(s: &State, t: &'static Tokens, phone: bool) -> El {
    match &s.crew.crew_page {
        CrewPage::Chat { session_id } => chat_pane(s, t, session_id, phone),
        CrewPage::Settings => settings_pane(t, phone),
        CrewPage::Member { id } => super::member_view::pane(s, t, id, phone),
        CrewPage::Group { id } => placeholder(
            t,
            phone,
            &format!("Group {id}"),
            "Group pages land in a later unit.",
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

fn today_pane(s: &State, t: &'static Tokens, phone: bool) -> El {
    let board = crew::today_board(&s.rail.live.activity, |id| chat_title(s, id));
    let pad = if phone { 16.0 } else { 48.0 };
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
        text("Today")
            .font(sans(title_size, 500.0, 28.0))
            .color(t.colors.foreground)
            .role("heading"),
    );

    if s.crew.members.is_empty() && board.needs_you.is_empty() && board.working.is_empty() {
        return col()
            .key("crew-today")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(if phone {
                col()
            } else {
                top_bar(t, "Today", None)
            })
            .child(zero_members(s, t, phone, pad));
    }

    if let Some(reason) = &s.crew.unavailable {
        body = body.child(super::member_view::unavailable(t, reason, phone));
    }
    if !board.needs_you.is_empty() {
        body = body.child(section(t, "Needs you", &board.needs_you, phone, body_size));
    }
    if !board.working.is_empty() {
        body = body.child(section(t, "Working now", &board.working, phone, body_size));
    }
    if board.needs_you.is_empty() && board.working.is_empty() {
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
        .child(if phone {
            col()
        } else {
            top_bar(t, "Today", None)
        })
        .child(body.scroll(rune::ScrollSpec {
            stick_bottom: false,
        }))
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
        .child(super::rail::hire_help(
            s,
            ui::Button::new("Hire your first teammate")
                .disabled(s.crew.hire_blocked().is_some())
                .build(t)
                .key("crew-hire-first")
                .on_press(|s: &mut State| s.edit_crew_member(None)),
        ))
}

fn section(t: &'static Tokens, title: &str, rows: &[TodayRow], phone: bool, body: f32) -> El {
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
        list = list.child(today_row(t, row_data, phone, body));
    }
    list
}

fn today_row(t: &'static Tokens, row_data: &TodayRow, phone: bool, body: f32) -> El {
    let id = row_data.session_id.clone();
    let h = if phone { 44.0 } else { 36.0 };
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
        .child(initials(
            t,
            &row_data.title,
            if phone { 28.0 } else { 24.0 },
        ))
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
        "Crew settings open from this row. Workspace defaults land later.",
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

/// Initials circle until unit U1 lands a dedicated avatar.
pub fn initials(t: &Tokens, name: &str, side: f32) -> El {
    ui::settings::letter_tile(t, name, side).radius(side / 2.0)
}

fn chat_title(s: &State, session_id: &str) -> String {
    let tab = chat_tab(session_id);
    crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| session_id.to_owned())
}
