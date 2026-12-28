//! Under the table on Crew's page in Code: the groups, the latest of what the crew did, and the ⋯
//! of the page.

use model::crew_activity::{self as activity, Filter, Row};
use model::crew_requests::ApprovalRequest;
use model::crew_routines::RoutineRun;
use model::workspace::CrewTab;
use rune::{col, row, text, Color, El};
use theme::icons as i;
use theme::Tokens;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::code_home_view::{boxed, card_title, small};
use super::routines::RunsOf;
use super::{activity_rows, group_faces, group_rail, today};
use crate::State;

/// How many rows of Activity the page has.
const LATEST: usize = 5;
/// Overlay key of the page's ⋯.
const MORE: &str = "code-crew-home-menu";
const MORE_BUTTON: &str = "code-crew-home-more";

fn line(phone: bool, words: String, weight: f32, ink: Color) -> El {
    text(words)
        .font(sans(small(phone), weight, if phone { 20.0 } else { 16.0 }))
        .color(ink)
        .single_line()
        .truncate()
}

fn ghost(t: &'static Tokens, words: &str, phone: bool) -> El {
    Button::new(words)
        .variant(ButtonVariant::Ghost)
        .size(if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Xs
        })
        .build(t)
}

/// The crew's groups, with a way to the archived ones. None before the first one.
pub(super) fn groups(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let c = &t.colors;
    let groups = group_rail::listed(s);
    let archived = s.any_archived();
    if groups.is_empty() && !archived {
        return None;
    }
    let rows = groups.into_iter().map(|group| {
        let about = group.summary(&s.crew.members);
        let working = s.group_works(&group.id);
        let id = group.id.clone();
        row()
            .key(format!("code-crew-group-{}", group.id))
            .role("button")
            .label(format!("Open {}. {about}", group.name))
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
            .child(group_faces::faces(
                s,
                &group,
                if phone { 32.0 } else { 24.0 },
                c.card,
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(line(phone, group.name.clone(), 500.0, c.foreground))
                    .child(line(phone, about, 400.0, c.muted_foreground)),
            )
            .children(working.then(|| line(phone, "Working".to_owned(), 400.0, c.muted_foreground)))
            .on_press(move |s: &mut State| s.open_group_here(&id))
    });
    let old = archived.then(|| {
        ghost(t, "Archived", phone)
            .label("Archived groups")
            .key("code-crew-groups-archived")
            .on_press(|s: &mut State| s.crew_ui.groups.archived_open = true)
    });
    let size = if phone {
        ButtonSize::IconLg
    } else {
        ButtonSize::IconXs
    };
    let blocked = s.new_group_blocked();
    let add = Button::icon_only(&i::PLUS, "New group", size)
        .variant(ButtonVariant::Ghost)
        .disabled(blocked.is_some())
        .build(t)
        .key("code-crew-groups-add")
        .on_press(State::new_group);
    let add = match blocked {
        Some(reason) => add.help(reason),
        None => add,
    };
    Some(
        boxed(t, "code-crew-groups")
            .w_full()
            .clip_rounded(12.0)
            .child(card_title(t, "Groups", phone).children(old).child(add))
            .children(rows),
    )
}

/// The last things the crew did. What waits for the user is above it.
pub(super) fn latest(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let runs = s.crew_ui.routines.runs(&RunsOf::Week);
    let runs: &[RoutineRun] = runs.map_or(&[][..], |runs| runs.rows.as_slice());
    let approvals = &s.crew_ui.approvals;
    let asked: &[ApprovalRequest] = if approvals.unsupported {
        &[][..]
    } else {
        approvals.requests.as_slice()
    };
    let hand_offs = s.crew_hand_offs();
    let owner = |r: &ApprovalRequest| s.crew_approval_member(r).map(|m| m.id.as_str());
    let now = crate::ids::now_ms() as i64;
    let rows: Vec<Row> = activity::feed(asked, runs, &hand_offs, now, None, owner);
    let mut rows = s.activity_with_jobs(rows, now, None);
    rows.retain(|row| !Filter::NeedsYou.takes(row));
    if rows.is_empty() {
        return None;
    }
    let all = ghost(t, "Show all", phone)
        .label("Show all activity")
        .key("code-crew-latest-all")
        .on_press(|s: &mut State| s.open_code_page(CrewTab::Activity));
    let rows = rows.iter().take(LATEST).map(|entry| {
        row()
            .w_full()
            .px(16.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border)
            .child(activity_rows::brief(s, t, entry, phone))
    });
    Some(
        boxed(t, "code-crew-latest")
            .w_full()
            .clip_rounded(12.0)
            .child(card_title(t, "Activity", phone).child(all))
            .children(rows),
    )
}

/// The ⋯ beside the page's name.
pub(super) fn more_button(s: &State, t: &'static Tokens, phone: bool) -> El {
    let size = if phone {
        ButtonSize::IconLg
    } else {
        ButtonSize::IconSm
    };
    Button::icon_only(&i::MORE_HORIZONTAL, "More for your crew", size)
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(MORE_BUTTON)
        .expanded(s.overlays.is_open(MORE))
        .on_press(|s: &mut State| s.overlays.open(MORE))
}

/// The list that ⋯ opens. A crew that is paused has its banner, with the way to resume.
pub(super) fn more_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let mut menu = Menu::new(MORE)
        .name("Your crew")
        .open(s.overlays.is_open(MORE))
        .touch(phone)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.close(MORE))
        .item(
            MenuItem::new("Activity")
                .icon(&i::HISTORY)
                .on_select(|s: &mut State| {
                    s.close(MORE);
                    s.open_code_page(CrewTab::Activity);
                }),
        );
    if today::can_pause(s) {
        menu = menu.item(
            MenuItem::new("Pause crew")
                .icon(&i::PAUSE)
                .on_select(|s: &mut State| {
                    s.close(MORE);
                    s.crew_ui.pause_all = true;
                }),
        );
    }
    menu.overlay(t, layer, MORE_BUTTON);
}
