//! The rail's Groups section, and the list of archived groups it opens.

use model::crew::CrewPage;
use model::crew_groups::{CrewGroupView, split_archived};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, MobileSheet};
use ui::settings::card;
use ui::shell;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_faces::faces;
use super::rail::{CODE_FACE, CODE_ROW, count_pill, section, zero_row};
use crate::State;

const ARCHIVED: &str = "Archived groups";

/// `side` is the "+" button's.
pub(super) fn rows(s: &State, t: &'static Tokens, collapsed: bool, side: f32, phone: bool) -> Vec<El> {
    let blocked = s.new_group_blocked();
    let add = shell::rail_button(t, &i::PLUS, "New group", side, 14.0, false)
        .key("crew-group-new")
        .disabled(blocked.is_some());
    let add = match blocked {
        Some(why) => add.focusable(false).opacity(0.4).help(why),
        None => add.on_press(|s: &mut State| s.new_group()),
    };
    let mut out = vec![section(t, "Groups", add, phone)];
    let groups = shown(s);
    let (listed, archived) = split_archived(&groups);
    if listed.is_empty() {
        out.push(zero_row(t, "No groups yet", collapsed, phone));
    }
    out.extend(listed.into_iter().map(|group| {
        let open = !super::shell::hiring(s) && matches!(&s.crew.crew_page, CrewPage::Group { id } if *id == group.id);
        let id = group.id.clone();
        group_row(s, t, group, open, 0, collapsed, phone, false)
            .on_press(move |s: &mut State| s.open_crew_page(CrewPage::Group { id: id.clone() }))
    }));
    if !archived.is_empty() && !collapsed {
        out.push(archived_row(t, archived.len(), phone));
    }
    out
}

/// The groups that are not archived, as the user left them.
pub(super) fn listed(s: &State) -> Vec<CrewGroupView> {
    shown(s).into_iter().filter(|group| !group.archived).collect()
}

fn shown(s: &State) -> Vec<CrewGroupView> {
    s.crew.groups.iter().filter_map(|group| s.shown_group(&group.id)).collect()
}

fn line(t: &Tokens, label: &str, collapsed: bool, phone: bool) -> El {
    let out = row()
        .role("button")
        .label(label.to_owned())
        .w_full()
        .h(if phone { 44.0 } else { 32.0 })
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(t.colors.row_hover)
        .focusable(true);
    if collapsed { out.justify_center() } else { out.px(12.0) }
}

fn words(label: &str, weight: f32, ink: rune::Color, phone: bool) -> El {
    text(label.to_owned())
        .font(if phone { sans(15.0, weight, 24.0) } else { sans(12.0, weight, 16.0) })
        .color(ink)
        .single_line()
        .truncate()
        .grow(1.0)
        .min_w(0.0)
}

/// One group with its faces, and how many things in it wait for the user. `code` is a row of Code's
/// desktop rail, in step with its members.
#[allow(clippy::too_many_arguments)]
pub(super) fn group_row(
    s: &State,
    t: &'static Tokens,
    group: &CrewGroupView,
    open: bool,
    waiting: usize,
    collapsed: bool,
    phone: bool,
    code: bool,
) -> El {
    let mut out = line(t, &group.name, collapsed, phone);
    if code {
        out = out.h(CODE_ROW).px(10.0).gap(6.0);
    }
    let mut out = out
        .key(format!("crew-rail-group-{}", group.id))
        .child(faces(s, group, if code { CODE_FACE } else { 24.0 }, if phone { t.colors.background } else { t.colors.rail_ground }));
    if !collapsed {
        out = out.child(words(&group.name, 500.0, t.colors.foreground, phone));
    }
    if !collapsed && waiting > 0 {
        out = out.child(count_pill(t, waiting, &format!("crew-rail-group-{}-count", group.id), phone));
    } else if !collapsed && s.crew_ui.rooms.running(&group.id) > 0 {
        out = out.child(
            ui::Spinner::new()
                .size(12.0)
                .label(format!("{} is working", group.name))
                .build(t.colors.muted_foreground, false)
                .key(format!("crew-rail-group-{}-busy", group.id)),
        );
    }
    if open { out.fill(t.colors.foreground.alpha(0.10)) } else { out }
}

fn archived_row(t: &'static Tokens, count: usize, phone: bool) -> El {
    let label = format!("Archived {count}");
    line(t, &label, false, phone)
        .key("crew-groups-archived")
        .child(
            row()
                .w(24.0)
                .justify_center()
                .child(icon(&i::ARCHIVE, 14.0).color(t.colors.muted_foreground))
                .a11y_hidden(),
        )
        .child(words(&label, 400.0, t.colors.muted_foreground, phone))
        .on_press(|s: &mut State| {
            s.close_drawer_raw();
            s.crew_ui.groups.archived_open = true;
        })
}

/// The archived groups, each with a way back into the rail.
pub(super) fn archived(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    if !s.crew_ui.groups.archived_open {
        return;
    }
    let touch = phone.is_some();
    let groups = shown(s);
    let rows: Vec<El> = split_archived(&groups).1.into_iter().map(|group| archived_group(s, t, group, touch)).collect();
    if rows.is_empty() {
        return;
    }
    let list = card(t, "crew-groups-archived-card", rows);
    let close = |s: &mut State| s.crew_ui.groups.archived_open = false;
    match phone {
        Some(window) => MobileSheet::new("crew-groups-archived-list", ARCHIVED)
            .open(true)
            .child(col().w_full().px(16.0).pb(16.0).child(list))
            .on_close(close)
            .build(t, window, layer),
        None => Dialog::new("crew-groups-archived-list", ARCHIVED)
            .width(480.0)
            .child(list)
            .open(true)
            .on_close(close)
            .build(t, layer),
    }
}

fn archived_group(s: &State, t: &'static Tokens, group: &CrewGroupView, touch: bool) -> El {
    let c = &t.colors;
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    let id = group.id.clone();
    row()
        .key(format!("crew-group-archived-{id}"))
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(faces(s, group, 28.0, c.card))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(group.name.clone()).font(sans(size, 500.0, line)).color(c.foreground).single_line().truncate())
                .child(
                    text(group.summary(&s.crew.members))
                        .font(sans(size, 400.0, line))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(
            Button::new("Bring back")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(s.groups_locked().is_some() || s.group_deleting(&id))
                .build(t)
                .label(format!("Bring back {}", group.name))
                .key(format!("crew-group-restore-{id}"))
                .min_h(if touch { 44.0 } else { 28.0 })
                .on_press(move |s: &mut State| s.archive_group(&id, false)),
        )
}
