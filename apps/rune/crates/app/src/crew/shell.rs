//! Crew desktop frame (rail | main) and the phone frame, whose rail is the Crew tab's page.

use model::crew::CrewPage;
use model::crew_route::Place;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::shell::{self, COLLAPSED_RAIL};
use ui::type_::sans;

use super::rail;
use super::today;
use crate::State;
use crate::window_caption::Caption;

/// Desktop Crew: left rail and main pane. No Code side panel or tool strip, so nothing but the
/// page's own bar reaches the window's buttons (`Page::desktop`).
pub(crate) fn desktop_frame(s: &State, t: &'static Tokens, window: f32, caption: Caption, layer: &mut Vec<El>) -> Vec<El> {
    super::editor::layer(s, t, None, layer);
    super::routine_panel::layer(s, t, None, layer);
    super::today_ideas::layer(s, t, None, layer);
    super::done_alone_view::layer(s, t, false, layer);
    super::works::layer(s, t, false, layer);
    super::made::layer(s, t, None, layer);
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

/// Phone Crew: a header, the page, and on Today, Crew and Schedule the tab bar. Every other page
/// has a way back in its header.
pub fn phone_frame(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) -> El {
    let header = phone_header(s, t, layer);
    // A page with its own header draws the banner under it.
    let banner = header.is_some().then(|| super::member_view::banner(s, t, true));
    let page = match s.crew_ui.phone_list.filter(|_| !hiring(s)) {
        Some(list) => super::phone_lists::page(s, t, list, layer),
        None => today::main_pane(s, t, true, layer),
    };
    let tabs = matches!(s.crew_place(), Place::Today | Place::People | Place::Schedule);
    super::editor::layer(s, t, Some(window), layer);
    super::routine_panel::layer(s, t, Some(window), layer);
    super::today_ideas::layer(s, t, Some(window), layer);
    super::done_alone_view::layer(s, t, true, layer);
    super::works::layer(s, t, true, layer);
    super::made::layer(s, t, Some(window), layer);
    super::look_dialog::layer(s, t, Some(window), layer);
    s.group_layer(t, Some(window), layer);
    col()
        .key("crew-phone")
        .w_full()
        .h_full()
        .children(header)
        .children(banner)
        .child(page.phone(s, t))
        .children(tabs.then(|| phone_tabs(s, t)))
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

/// The phone's header, or none where the page draws its own: a chat, a teammate, a group, the hire
/// form and the lists of `phone_lists`.
fn phone_header(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    let (title, key) = match s.crew_place() {
        Place::Today => return Some(today_header(s, t, layer)),
        Place::Schedule => return Some(phone_bar(t, "Schedule", None, true)),
        Place::Hire | Place::People | Place::Settings | Place::Chat(_) => return None,
        Place::Member { .. } if open_member(s).is_some() => return None,
        Place::Group { .. } if s.open_group().is_some() => return None,
        Place::Member { .. } => ("Teammate", "crew-phone-back"),
        Place::Group { .. } => ("Group", "crew-phone-back"),
        Place::Done => (super::done_alone_view::TITLE, "crew-done-back"),
        Place::Activity => ("Activity", "crew-phone-back"),
        Place::Approvals => ("Approvals", "crew-phone-back"),
        Place::Apps => ("Apps", "crew-phone-back"),
        Place::Initiative => ("Initiative", "crew-phone-back"),
        Place::Projects => ("Projects", "crew-phone-back"),
        Place::YourPhone => ("Your phone", "crew-phone-back"),
    };
    Some(phone_bar(t, title, Some(super::member_view::back_button(s, t, key)), true))
}

fn today_header(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let waiting = today::things_waiting(s);
    row()
        .key("crew-phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .pl(8.0)
        .pr(16.0)
        .child(rail::mark_button(s, t, layer, true))
        .child(rail::switch_name(t, "Crew", true))
        .child(el().grow(1.0))
        .children((waiting > 0).then(|| rail::count_pill(t, waiting, "crew-phone-count", true)))
}

/// `lead` is an icon button of 44 px. Its glyph of 16 starts with the page's words, and the title
/// stands 6 px behind the glyph, over the button's empty edge, as on About a teammate.
pub(super) fn phone_bar(t: &'static Tokens, title: &str, lead: Option<El>, line: bool) -> El {
    let (start, back) = if lead.is_some() { (super::member_view::BACK_AT, -12.0) } else { (16.0, 0.0) };
    row()
        .key("crew-phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .pl(start)
        .pr(16.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, if line { 1.0 } else { 0.0 }, 0.0], t.colors.border)
        .children(lead)
        .child(
            text(title.to_owned())
                .role("heading")
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .ml(back)
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .truncate(),
        )
}

/// Today, Crew and Schedule.
fn phone_tabs(s: &State, t: &'static Tokens) -> El {
    let here = s.crew_place();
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
            tab("Today", &theme::icons::SUN, here == Place::Today)
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today)),
        )
        .child(
            tab("Crew", &theme::icons::USERS, here == Place::People).on_press(|s: &mut State| s.open_phone_people()),
        )
        .child(
            tab("Schedule", &theme::icons::CALENDAR_CLOCK, here == Place::Schedule)
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Schedule)),
        )
}

/// Hugeicons ArrowUpRight01, which the generated catalog lacks: the row leaves this workspace.
static ARROW_UP_RIGHT: rune::Icon = rune::Icon {
    name: "ArrowUpRight",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M17 7L6 18"></path><path d="M11 6.5H17.5V13"></path></g>"##,
};

/// The Crew row of the Code phone drawer, so a phone can switch without a keyboard.
pub fn phone_code_switch_row(_s: &State, t: &'static Tokens) -> El {
    const WORDS: &str = "Open the Crew workspace";
    let c = &t.colors;
    row()
        .key("phone-open-crew")
        .role("button")
        .label(WORDS)
        .w_full()
        .h(TOUCH)
        .px(16.0)
        .items_center()
        .gap(8.0)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .press(c.row_hover)
        .child(text(WORDS).font(sans(15.0, 500.0, 24.0)).color(c.foreground).grow(1.0).min_w(0.0).single_line().truncate())
        .child(icon(&ARROW_UP_RIGHT, 16.0).color(c.muted_foreground).a11y_hidden())
        .on_press(|s: &mut State| s.switch_workspace(model::crew::WorkspaceMode::Crew))
}
