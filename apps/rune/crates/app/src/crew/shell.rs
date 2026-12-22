//! Crew desktop frame (rail | main) and the phone frame whose rail is the existing drawer.

use rune::{El, col, row, text};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::overlay::ModalSurface;
use ui::shell::{self, COLLAPSED_RAIL};
use ui::type_::sans;

use super::rail;
use super::today;
use crate::State;

/// Desktop Crew: left rail and main pane. No Code side panel or tool strip.
pub fn desktop_frame(s: &State, t: &'static Tokens, window: f32, lights: f32, layer: &mut Vec<El>) -> Vec<El> {
    super::editor::layer(s, t, false, layer);
    super::routine_panel::layer(s, t, None, layer);
    let width = s.layout.record.rail_width as f32;
    let expanded = s.layout.record.rail_expanded;
    let rail_w = if expanded { width } else { COLLAPSED_RAIL };
    s.crew_ui.pane_width.set((window - rail_w).max(0.0));
    let toggle = shell::rail_button(
        t,
        if expanded {
            &theme::icons::PANEL_LEFT_COLLAPSE
        } else {
            &theme::icons::PANEL_LEFT_EXPAND
        },
        "Expand or collapse Crew",
        28.0,
        14.0,
        false,
    )
    .key("crew-rail-toggle")
    .on_press(move |s: &mut State| {
        s.layout_step(model::shell_layout::Event::SetRailExpanded(
            serde_json::json!(!expanded),
        ));
    });
    let nav = col()
        .key("crew-rail")
        .role("navigation")
        .label("Crew")
        .w(rail_w)
        .h_full()
        .fill(t.colors.rail_ground)
        .child(rail::body(
            s,
            t,
            !expanded,
            lights,
            Some(toggle),
            layer,
            false,
        ));
    let main = col()
        .key("crew-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(super::member_view::banner(s, t, false))
        .child(today::main_pane(s, t, false, layer));
    let shell_row = row()
        .key("crew-shell-row")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .pl(1.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .child(main);
    vec![nav, shell_row]
}

/// Phone Crew: header, Today or chat, and the rail as the drawer.
pub fn phone_frame(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) -> El {
    let title = phone_title(s);
    let header = row()
        .key("crew-phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .px(8.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            mobile::icon_button(
                t,
                theme::icons::named("Menu").unwrap_or(&theme::icons::SLIDERS),
                "Open Crew",
            )
            .key("crew-phone-menu")
            .on_press(|s: &mut State| s.open_drawer()),
        )
        .child(
            text(title)
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .grow(1.0)
                .single_line()
                .truncate(),
        );
    let mut frame = col()
        .key("crew-phone")
        .w_full()
        .h_full()
        .child(header)
        .child(super::member_view::banner(s, t, true))
        .child(today::main_pane(s, t, true, layer))
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .px(16.0)
                .py(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border)
                .child(
                    ui::Button::new("Today")
                        .variant(ui::ButtonVariant::Ghost)
                        .build(t)
                        .min_h(44.0)
                        .on_press(|s: &mut State| s.open_crew_page(model::crew::CrewPage::Today)),
                )
                .child(
                    ui::Button::new("Crew")
                        .variant(ui::ButtonVariant::Ghost)
                        .build(t)
                        .min_h(44.0)
                        .on_press(|s: &mut State| s.open_drawer()),
                )
                .child(
                    ui::Button::new("Schedule")
                        .variant(ui::ButtonVariant::Ghost)
                        .build(t)
                        .min_h(44.0)
                        .on_press(|s: &mut State| {
                            s.open_crew_page(model::crew::CrewPage::Schedule)
                        }),
                ),
        );
    if s.overlays.is_open(crate::DRAWER) {
        frame = frame.child(phone_drawer(s, t, layer));
    }
    super::editor::layer(s, t, true, layer);
    super::routine_panel::layer(s, t, Some(window), layer);
    frame
}

fn phone_drawer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    col()
        .key("crew-drawer")
        .role("dialog")
        .label("Crew")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.colors.background)
        .child(rail::body(s, t, false, 0.0, None, layer, true))
        .modal_surface(true, |s: &mut State| s.close(crate::DRAWER))
}

fn phone_title(s: &State) -> String {
    match &s.crew.crew_page {
        model::crew::CrewPage::Chat { session_id } => {
            let tab = today::chat_tab(session_id);
            crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Chat".to_owned())
        }
        model::crew::CrewPage::Settings => "Settings".to_owned(),
        model::crew::CrewPage::Member { id } => s
            .crew
            .members
            .iter()
            .find(|m| &m.id == id)
            .map_or_else(|| "Teammate".to_owned(), |m| m.name.clone()),
        model::crew::CrewPage::Group { id } => id.clone(),
        model::crew::CrewPage::Today => "Today".to_owned(),
        model::crew::CrewPage::Schedule => "Schedule".to_owned(),
        model::crew::CrewPage::Activity => "Activity".to_owned(),
    }
}

/// A Code / Crew row for the Code phone drawer, so a phone can switch without a keyboard.
pub fn phone_code_switch_row(_s: &State, t: &'static Tokens) -> El {
    row()
        .key("phone-open-crew")
        .role("button")
        .label("Open Crew")
        .w_full()
        .h(TOUCH)
        .px(16.0)
        .items_center()
        .gap(8.0)
        .child(
            text("Crew")
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .grow(1.0),
        )
        .child(
            text("Your helpers")
                .font(sans(14.0, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        )
        .on_press(|s: &mut State| s.switch_workspace(model::crew::WorkspaceMode::Crew))
}
