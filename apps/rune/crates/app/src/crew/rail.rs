//! Crew rail: Today, members, groups, Settings. Empty sections show their zero state.
//! The Troupe mark opens the Code / Crew menu on both workspaces.

use model::crew::{CrewPage, WorkspaceMode};
use model::shortcuts::format_key_for_display;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::{Menu, MenuItem};
use ui::shell::{self, COLLAPSED_RAIL, TOP_ROW};
use ui::type_::sans;

use super::SWITCH_MENU;
use crate::State;

pub(super) fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&i::X)
}

/// Code's rail header, with the mark opening the workspace menu.
pub fn code_rail_header(
    s: &State,
    t: &'static Tokens,
    collapsed: bool,
    toggle: Option<El>,
    lights: f32,
    layer: &mut Vec<El>,
) -> El {
    if collapsed && lights <= 0.0 {
        return shell::rail_header(t, collapsed, toggle, lights);
    }
    header_with_mark(s, t, collapsed, toggle, lights, layer, "Code")
}

/// The scrolled part of Crew's rails. Folded to icons it shows no bar, as Code's rail does.
pub(super) fn rail_bar(nav: El, t: &Tokens, folded: bool) -> El {
    let nav = nav.grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false });
    if folded { nav.no_bar() } else { nav.thin_bar(t) }
}

/// Crew's rail body.
pub fn body(
    s: &State,
    t: &'static Tokens,
    collapsed: bool,
    lights: f32,
    toggle: Option<El>,
    layer: &mut Vec<El>,
    phone: bool,
) -> El {
    // The hire page is none of the rail's places: only its "+" shows as on. It stays open over
    // Settings while its save runs.
    let hiring = super::shell::hiring(s);
    if s.crew.crew_page == CrewPage::Settings && !hiring {
        let head = phone.then(|| phone_header(s, t, layer));
        return super::settings_rail::body(s, t, collapsed && !phone, lights, head);
    }
    let header = if phone {
        phone_header(s, t, layer)
    } else {
        header_with_mark(s, t, collapsed, toggle, lights, layer, "Crew")
    };
    let open = (!hiring).then_some(&s.crew.crew_page);
    let side = if phone { 44.0 } else { 28.0 };
    let cell = if phone { 44.0 } else { 32.0 };
    let mut nav = col()
        .w_full()
        .pt(8.0)
        .px(if collapsed && !phone { 0.0 } else { 8.0 })
        .gap(1.0);
    let mut today = nav_item(
        phone,
        t,
        &i::SUN,
        "Today",
        open == Some(&CrewPage::Today),
        collapsed && !phone,
        CrewPage::Today,
    );
    let waiting = super::today::things_waiting(s);
    if waiting > 0 && !(collapsed && !phone) {
        today = today.child(count_pill(t, waiting, "crew-nav-Today-count", phone));
    }
    nav = nav.child(today);
    for (label, page, glyph_name) in [
        ("Schedule", CrewPage::Schedule, "CalendarClock"),
        ("Activity", CrewPage::Activity, "History"),
    ] {
        nav = nav.child(nav_item(
            phone,
            t,
            glyph(glyph_name),
            label,
            open == Some(&page),
            collapsed && !phone,
            page,
        ));
    }
    nav = nav.children(super::group_rail::rows(s, t, collapsed && !phone, side, phone));
    let blocked = s.crew.hire_blocked().is_some();
    let add = shell::rail_button(t, &i::PLUS, "Hire a teammate", side, 14.0, hiring)
        .key("crew-hire-add")
        .disabled(blocked);
    let add = if blocked {
        add.focusable(false).opacity(0.4)
    } else {
        add.on_press(|s: &mut State| s.edit_crew_member(None))
    };
    nav = nav.child(section(t, "Crew", hire_help(s, add), phone));
    if s.crew.members.is_empty() {
        nav = nav.child(hire_row(s, t, collapsed && !phone, phone));
    } else {
        for member in &s.crew.members {
            let id = member.id.clone();
            let selected =
                matches!(open, Some(CrewPage::Member { id: shown }) if shown == &member.id);
            nav = nav.child(member_row(
                s,
                t,
                member,
                selected,
                collapsed && !phone,
                phone,
                move |s: &mut State| {
                    s.open_crew_member(&id);
                },
            ));
        }
    }
    let settings_on = open == Some(&CrewPage::Settings);
    let footer = nav_item(
        phone,
        t,
        &i::SLIDERS,
        "Settings",
        settings_on,
        collapsed && !phone,
        CrewPage::Settings,
    );
    col()
        .w_full()
        .h_full()
        .child(header)
        .child(rail_bar(nav, t, collapsed && !phone))
        .child(
            col()
                .w_full()
                .px(if collapsed && !phone { 0.0 } else { 8.0 })
                .pb(if collapsed && !phone { 10.0 } else { 8.0 })
                .child(if collapsed && !phone {
                    footer
                } else {
                    row()
                        .w_full()
                        .items_center()
                        .gap(4.0)
                        .child(
                            shell::rail_button(t, &i::SLIDERS, "Settings", cell, 14.0, settings_on)
                                .key("crew-settings")
                                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Settings)),
                        )
                        .child(
                            shell::rail_button(t, &i::HELP_CIRCLE, "Help", cell, 14.0, false)
                                .disabled(true)
                                .focusable(false)
                                .opacity(0.4)
                                .help("Help is coming soon"),
                        )
                        .child(
                            text(
                                s.active_project()
                                    .map_or("Workspace", |p| p.name.as_str())
                                    .to_owned(),
                            )
                            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                            .color(t.colors.secondary_foreground)
                            .single_line()
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0)
                            .align(rune::Align::End)
                            .pr(8.0),
                        )
                }),
        )
}

/// A rail section's label and its action: the label sits 18 px from the rail's edge and the
/// action's glyph lines up with the badges below it (mockup `.rsec`).
pub(super) fn section(t: &'static Tokens, title: &str, action: El, phone: bool) -> El {
    let size = if phone { 15.0 } else { 12.0 };
    row()
        .w_full()
        .h(if phone { 56.0 } else { 40.0 })
        .pt(12.0)
        .pl(10.0)
        .pr(2.0)
        .items_center()
        .child(
            text(title.to_owned())
                .font(sans(size, 500.0, 20.0))
                .color(t.colors.muted_foreground)
                .role("heading")
                .grow(1.0),
        )
        .child(action)
}

fn phone_header(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let mark = mark_button(s, t, layer, true);
    row()
        .key("crew-phone-rail-head")
        .w_full()
        .h(56.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(mark)
        .child(
            text("Crew")
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .grow(1.0),
        )
        .child(
            ui::mobile::icon_button(t, glyph("X"), "Close navigation")
                .key("crew-drawer-close")
                .on_press(|s: &mut State| s.close(crate::DRAWER)),
        )
}

fn header_with_mark(
    s: &State,
    t: &'static Tokens,
    collapsed: bool,
    toggle: Option<El>,
    lights: f32,
    layer: &mut Vec<El>,
    workspace: &str,
) -> El {
    let clear = !collapsed && lights > 0.0;
    let mark = mark_button(s, t, layer, false);
    let mut header = row().key("rail-header").w_full().h(TOP_ROW).items_center();
    if clear {
        header = header.child(
            el().key("rail-traffic-lights")
                .w(lights + 4.0)
                .h_full()
                .window_drag(),
        );
    }
    header = header.child(
        row()
            .key("rail-header-mark")
            .w(if clear { 28.0 } else { COLLAPSED_RAIL })
            .h_full()
            .center()
            .child(mark),
    );
    if !collapsed {
        header = header.child(switch_name(t, workspace, false));
    }
    match (collapsed, toggle) {
        (false, Some(toggle)) => header
            .child(el().grow(1.0).h_full().window_drag())
            .child(row().mr(16.0).child(toggle)),
        _ => header.child(el().grow(1.0).h_full().window_drag()),
    }
}

/// The workspace's name beside the mark, which opens the same menu.
pub(super) fn switch_name(t: &Tokens, workspace: &str, phone: bool) -> El {
    let (size, line) = if phone { (16.0, 24.0) } else { (12.0, 16.0) };
    let chevron = if phone {
        &i::CHEVRON_DOWN
    } else {
        &i::CHEVRONS_UP_DOWN
    };
    row()
        .key("workspace-switch-name")
        .role("button")
        .label("Switch workspace")
        .focusable(true)
        .h(if phone { 44.0 } else { 28.0 })
        .px(4.0)
        .gap(if phone { 8.0 } else { 6.0 })
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .child(
            text(workspace.to_owned())
                .font(sans(size, 500.0, line))
                .color(t.colors.foreground),
        )
        .child(icon(chevron, 14.0).color(t.colors.muted_foreground))
        .on_press(|s: &mut State| s.overlays.open(SWITCH_MENU))
}

pub(super) fn mark_button(s: &State, t: &'static Tokens, layer: &mut Vec<El>, phone: bool) -> El {
    let side = if phone { 44.0 } else { 28.0 };
    let open = s.overlays.is_open(SWITCH_MENU);
    let trigger = row()
        .key("workspace-switch-mark")
        .role("button")
        .label("Switch workspace")
        .size(side, side)
        .center()
        .radius(6.0)
        .hover(t.colors.row_hover)
        .focusable(true)
        .child(
            icon(&ui::shell::TROUPE_MARK, 18.0)
                .color(t.colors.foreground)
                .a11y_hidden(),
        )
        .on_press(|s: &mut State| {
            if s.overlays.is_open(SWITCH_MENU) {
                s.close(SWITCH_MENU);
            } else {
                s.overlays.open(SWITCH_MENU);
            }
        });
    switch_menu(s, t, layer, trigger, open)
}

/// The Code / Crew menu. `trigger` is the mark (or another control) the menu hangs from.
fn switch_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>, trigger: El, open: bool) -> El {
    let platform = s.shortcuts.platform;
    let code_key = format_key_for_display("ctrl+shift+1", platform);
    let crew_key = format_key_for_display("ctrl+shift+2", platform);
    let menu = Menu::new(SWITCH_MENU)
        .name("Switch workspace")
        .width(260.0)
        .open(open)
        .item(
            MenuItem::new("Code")
                .description("Projects, agents and terminals")
                .shortcut(code_key)
                .checked(s.crew.mode == WorkspaceMode::Code)
                .on_select(|s: &mut State| s.switch_workspace(WorkspaceMode::Code)),
        )
        .item(
            MenuItem::new("Crew")
                .description("Your helpers, in plain words")
                .shortcut(crew_key)
                .checked(s.crew.mode == WorkspaceMode::Crew)
                .on_select(|s: &mut State| s.switch_workspace(WorkspaceMode::Crew)),
        )
        .on_close(|s: &mut State| s.close(SWITCH_MENU));
    menu.build(t, layer, trigger)
}

fn nav_item(
    phone: bool,
    t: &'static Tokens,
    glyph: &'static rune::Icon,
    label: &str,
    selected: bool,
    collapsed: bool,
    page: CrewPage,
) -> El {
    let mut row = if phone {
        phone_nav_row(t, glyph, label)
    } else {
        shell::nav_row(t, glyph, label, collapsed, false)
    }
    .key(format!("crew-nav-{label}"));
    if selected {
        row = row.fill(t.colors.foreground.alpha(0.10));
    }
    row.on_press(move |s: &mut State| s.open_crew_page(page.clone()))
}

/// `shell::nav_row` at the phone's 44 px touch row and 15 px text floor.
fn phone_nav_row(t: &Tokens, glyph: &'static rune::Icon, label: &str) -> El {
    row()
        .role("button")
        .label(label.to_owned())
        .w_full()
        .h(44.0)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .focusable(true)
        .child(
            icon(glyph, 18.0)
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text(label.to_owned())
                .font(sans(15.0, 500.0, 24.0))
                .color(t.colors.secondary_foreground)
                .single_line()
                .truncate()
                .grow(1.0),
        )
}

/// The height of a member or group row in Code's desktop rail, and the side of its face.
pub(super) const CODE_ROW: f32 = 30.0;
pub(super) const CODE_FACE: f32 = 20.0;

pub(super) fn member_row(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    selected: bool,
    collapsed: bool,
    phone: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let mut e = row()
        .key(format!("crew-member-{}", member.id))
        .role("button")
        .label(member.name.clone())
        .h(if phone { 64.0 } else { 44.0 })
        .px(if collapsed { 0.0 } else { 12.0 })
        .gap(9.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .focusable(true)
        .child(super::member_view::avatar(
            s,
            member,
            32.0,
            ui::crew_face::Motion::Ambient,
        ));
    if !collapsed {
        e = e.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(member.name.clone())
                        .font(sans(
                            if phone { 15.0 } else { 12.0 },
                            500.0,
                            if phone { 20.0 } else { 16.0 },
                        ))
                        .color(t.colors.foreground)
                        .single_line()
                        .truncate(),
                )
                .children((!member.job.is_empty()).then(|| {
                    text(member.job.clone())
                        .font(sans(
                            if phone { 15.0 } else { 12.0 },
                            400.0,
                            if phone { 20.0 } else { 16.0 },
                        ))
                        .color(t.colors.muted_foreground)
                        .single_line()
                        .truncate()
                })),
        );
    }
    if !collapsed {
        e = e.children(member_badge(s, t, member, phone));
    }
    if selected {
        e = e.fill(t.colors.foreground.alpha(0.10));
    }
    e.on_press(on_press)
}

/// A member in Code's desktop rail: one line, in step with the chat rows below it.
pub(super) fn code_member_row(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    selected: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(format!("crew-member-{}", member.id))
        .role("button")
        .label(member.name.clone())
        .w_full()
        .h(CODE_ROW)
        .pl(10.0)
        .pr(12.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .focusable(true)
        .fill(if selected { t.colors.foreground.alpha(0.10) } else { rune::Color::TRANSPARENT })
        .child(super::member_view::avatar(s, member, CODE_FACE, ui::crew_face::Motion::Ambient))
        .child(
            text(member.name.clone())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(member_badge(s, t, member, false))
        .on_press(on_press)
}

/// The right side of a member row: Paused, how many things need you, a busy spinner, or New.
fn member_badge(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    phone: bool,
) -> Option<El> {
    if member.paused || s.crew.paused_at(crate::ids::now_ms() as u64) {
        return Some(
            text("Paused")
                .key(format!("crew-member-{}-paused", member.id))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        );
    }
    let waiting = member_waiting(s, member);
    if waiting > 0 {
        return Some(count_pill(
            t,
            waiting,
            &format!("crew-member-{}-count", member.id),
            phone,
        ));
    }
    let activity = &s.rail.live.activity;
    if member.chat_id.as_deref().and_then(|chat| activity.get(chat)).is_some_and(|a| a.busy) {
        return Some(
            ui::Spinner::new()
                .size(12.0)
                .label(format!("{} is working", member.name))
                .build(t.colors.muted_foreground, false)
                .key(format!("crew-member-{}-busy", member.id)),
        );
    }
    model::crew_intro::is_new(member, activity, crate::ids::now_ms() as u64).then(|| {
        text("New")
            .key(format!("crew-member-{}-new", member.id))
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
            .color(t.colors.muted_foreground)
    })
}

/// This member's share of [`super::today::things_waiting`]: their requests, plus their home
/// chat when it needs the user for something else.
pub(super) fn member_waiting(s: &State, member: &model::crew::CrewMemberView) -> usize {
    let approvals = &s.crew_ui.approvals;
    let asked = approvals
        .pending()
        .filter(|r| s.crew_approval_member(r).is_some_and(|m| m.id == member.id))
        .count();
    let chat = member.chat_id.as_deref().is_some_and(|chat| {
        !approvals.pending().any(|r| r.session_id == chat)
            && s.rail
                .live
                .activity
                .get(chat)
                .is_some_and(|record| model::chat_activity::chat_needs_you(Some(record), None))
    });
    asked + usize::from(chat)
}

/// The amber "● n" pill the design puts beside Today and a member who needs you.
pub(super) fn count_pill(t: &Tokens, count: usize, key: &str, phone: bool) -> El {
    row()
        .key(key.to_owned())
        .label(model::crew::needs_you_title(count))
        .h(if phone { 24.0 } else { 18.0 })
        .px(if phone { 8.0 } else { 6.0 })
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(t.colors.warning.alpha(0.10))
        .child(el().size(6.0, 6.0).radius(3.0).fill(t.colors.warning))
        .child(
            text(count.to_string())
                .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0))
                .color(t.colors.warning),
        )
}

/// Hover help naming why Hire is off.
pub(super) fn hire_help(s: &State, hire: El) -> El {
    match s.crew.hire_blocked() {
        Some(reason) => hire.help(reason),
        None => hire,
    }
}

/// The empty Members row opens the hire sheet, as "+" does.
fn hire_row(s: &State, t: &Tokens, collapsed: bool, phone: bool) -> El {
    if collapsed {
        return el().h(8.0);
    }
    let row = row()
        .key("crew-zero-Hire someone")
        .role("button")
        .label("Hire a teammate")
        .w_full()
        .h(if phone { 44.0 } else { 36.0 })
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .child(
            icon(&i::USER_PLUS, if phone { 18.0 } else { 14.0 })
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .child(zero_text(t, "Hire someone", phone));
    if s.crew.hire_blocked().is_some() {
        return hire_help(s, row);
    }
    row.hover(t.colors.row_hover)
        .focusable(true)
        .on_press(|s: &mut State| s.edit_crew_member(None))
}

pub(super) fn zero_row(t: &Tokens, label: &str, collapsed: bool, phone: bool) -> El {
    if collapsed {
        return el().h(8.0);
    }
    row()
        .key(format!("crew-zero-{label}"))
        .w_full()
        .h(if phone { 44.0 } else { 32.0 })
        .px(12.0)
        .items_center()
        .child(zero_text(t, label, phone))
}

fn zero_text(t: &Tokens, label: &str, phone: bool) -> El {
    text(label.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
        .color(t.colors.muted_foreground)
}
