//! Crew desktop frame (rail | main) and the phone frame whose rail is the existing drawer.

use model::crew::CrewPage;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::overlay::ModalSurface;
use ui::shell::{self, COLLAPSED_RAIL};
use ui::type_::sans;

use super::apps::SettingsPage;
use super::rail;
use super::today;
use crate::State;
use crate::window_caption::Caption;

/// Desktop Crew: left rail and main pane. No Code side panel or tool strip, so nothing but the
/// page's own bar reaches the window's buttons (`Page::desktop`).
pub(crate) fn desktop_frame(s: &State, t: &'static Tokens, window: f32, caption: Caption, layer: &mut Vec<El>) -> Vec<El> {
    super::editor::layer(s, t, false, layer);
    super::routine_panel::layer(s, t, None, layer);
    super::today_ideas::layer(s, t, None, layer);
    super::done_alone_view::layer(s, t, false, layer);
    super::look_dialog::layer(s, t, None, layer);
    s.group_layer(t, None, layer);
    let width = s.layout.record.rail_width as f32;
    let expanded = s.layout.record.rail_expanded;
    let rail_w = if expanded { width } else { COLLAPSED_RAIL };
    let pane_w = (window - rail_w).max(0.0);
    s.crew_ui.pane_width.set(pane_w);
    s.crew_ui.bar_width.set((pane_w - caption.width).max(0.0));
    let curve = ui::motion::panel_layout(t, true);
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
    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
        tx.motion_curve(curve);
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
            caption.lights,
            Some(toggle),
            layer,
            false,
        ));
    let main = col()
        .key("crew-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(today::main_pane(s, t, false, layer).desktop(s, t, caption.width));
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

/// Phone Crew: one header, the page, the tab bar, and the rail as the drawer. A chat and the
/// hire form take the whole screen: they have a way back in the header and no tab bar.
pub fn phone_frame(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) -> El {
    let chat = in_chat(s);
    let header = phone_header(s, t, layer);
    // A page with its own header draws the banner under it.
    let banner = header.is_some().then(|| super::member_view::banner(s, t, true));
    let mut frame = col()
        .key("crew-phone")
        .w_full()
        .h_full()
        .children(header)
        .children(banner)
        .child(today::main_pane(s, t, true, layer).phone(s, t));
    if !chat && !hiring(s) {
        frame = frame.child(phone_tabs(s, t));
    }
    if s.overlays.is_open(crate::DRAWER) {
        frame = frame.child(phone_drawer(s, t, layer));
    }
    super::editor::layer(s, t, true, layer);
    super::routine_panel::layer(s, t, Some(window), layer);
    super::today_ideas::layer(s, t, Some(window), layer);
    super::done_alone_view::layer(s, t, true, layer);
    super::look_dialog::layer(s, t, Some(window), layer);
    s.group_layer(t, Some(window), layer);
    frame
}

/// The hire page covers whichever page is open under it.
pub(super) fn hiring(s: &State) -> bool {
    s.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none())
}

/// The open member, when the crew still has them.
fn open_member(s: &State) -> Option<&model::crew::CrewMemberView> {
    let CrewPage::Member { id } = &s.crew.crew_page else {
        return None;
    };
    s.crew.members.iter().find(|m| &m.id == id)
}

/// A conversation is on screen, and not a member's About page.
fn in_chat(s: &State) -> bool {
    match &s.crew.crew_page {
        CrewPage::Chat { .. } => true,
        CrewPage::Member { .. } => !(s.crew_ui.about && open_member(s).is_some()),
        CrewPage::Group { id } => s.crew_ui.groups.about.as_ref() != Some(id) && s.open_group().is_some(),
        _ => false,
    }
}

/// The phone's header, or none where the page draws its own (a member's or a group's).
fn phone_header(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    if hiring(s) {
        let close = mobile::icon_button(t, &theme::icons::X, "Close")
            .key("crew-phone-hire-close")
            .on_press(|s: &mut State| {
                if s.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
                    super::editor::close_editor(s);
                }
            });
        return Some(phone_bar(t, "Hire someone", Some(close), false));
    }
    if open_member(s).is_some() || s.open_group().is_some() {
        return None;
    }
    if in_chat(s) {
        let back = mobile::icon_button(t, &theme::icons::CHEVRON_LEFT, "Back to Today")
            .key("crew-phone-back")
            .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today));
        return Some(phone_bar(t, &phone_title(s), Some(back), true));
    }
    if s.crew.crew_page == CrewPage::Today && s.crew_ui.done.page {
        let back = mobile::icon_button(t, &theme::icons::CHEVRON_LEFT, "Back to Today")
            .key("crew-done-back")
            .on_press(|s: &mut State| s.show_done_page(false));
        return Some(phone_bar(t, super::done_alone_view::TITLE, Some(back), true));
    }
    if s.crew.crew_page != CrewPage::Today {
        return Some(phone_bar(t, &phone_title(s), None, true));
    }
    // The drawer over this page has the workspace menu while it is open.
    let mark = if s.overlays.is_open(crate::DRAWER) {
        el().size(TOUCH, TOUCH)
    } else {
        rail::mark_button(s, t, layer, true)
    };
    let waiting = today::things_waiting(s);
    Some(
        row()
            .key("crew-phone-header")
            .w_full()
            .h(mobile::HEADER)
            .items_center()
            .pl(8.0)
            .pr(16.0)
            .child(mark)
            .child(rail::switch_name(t, "Crew", true))
            .child(el().grow(1.0))
            .children(
                (waiting > 0).then(|| rail::count_pill(t, waiting, "crew-phone-count", true)),
            ),
    )
}

fn phone_bar(t: &'static Tokens, title: &str, lead: Option<El>, line: bool) -> El {
    row()
        .key("crew-phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .pl(if lead.is_some() { 8.0 } else { 16.0 })
        .pr(16.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, if line { 1.0 } else { 0.0 }, 0.0], t.colors.border)
        .children(lead)
        .child(
            text(title.to_owned())
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .truncate(),
        )
}

/// Today, Crew and Schedule. Crew opens the member list, which is the drawer, so it is also the
/// current tab on every page reached from there.
fn phone_tabs(s: &State, t: &'static Tokens) -> El {
    let page = &s.crew.crew_page;
    let today = *page == CrewPage::Today;
    let schedule = *page == CrewPage::Schedule;
    let tab = |label: &str, glyph: &'static rune::Icon, on: bool| {
        let ink = if on {
            t.colors.foreground
        } else {
            t.colors.muted_foreground
        };
        col()
            .key(format!("crew-phone-tab-{label}"))
            .role("tab")
            .label(label.to_owned())
            .focus_selected(on)
            .a11y_selected(on)
            .focusable(true)
            .w(80.0)
            .gap(4.0)
            .items_center()
            .radius(8.0)
            .child(icon(glyph, 24.0).color(ink).a11y_hidden())
            .child(
                text(label.to_owned())
                    .font(sans(15.0, 400.0, 20.0))
                    .color(ink),
            )
    };
    row()
        .key("crew-phone-tabs")
        .role("tablist")
        .label("Crew")
        .focus_group()
        .w_full()
        .items_center()
        .justify_around()
        .py(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border)
        .child(
            tab("Today", &theme::icons::SUN, today)
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today)),
        )
        .child(
            tab("Crew", &theme::icons::USERS, !today && !schedule)
                .on_press(|s: &mut State| s.open_drawer()),
        )
        .child(
            tab("Schedule", &theme::icons::CALENDAR_CLOCK, schedule)
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Schedule)),
        )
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
        .children(shell::caption_band())
        .child(rail::body(s, t, false, 0.0, None, layer, true))
        .modal_surface(true, |s: &mut State| s.close(crate::DRAWER))
}

fn phone_title(s: &State) -> String {
    match &s.crew.crew_page {
        model::crew::CrewPage::Chat { session_id } => {
            let tab = today::chat_tab(session_id);
            crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Chat".to_owned())
        }
        model::crew::CrewPage::Settings => match s.crew_apps.page {
            SettingsPage::Approvals => "Approvals",
            SettingsPage::Apps => "Apps",
            SettingsPage::Initiative => "Initiative",
        }
        .to_owned(),
        model::crew::CrewPage::Member { id } => s
            .crew
            .members
            .iter()
            .find(|m| &m.id == id)
            .map_or_else(|| "Teammate".to_owned(), |m| m.name.clone()),
        model::crew::CrewPage::Group { .. } => s.open_group().map_or_else(|| "Group".to_owned(), |group| group.name),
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
