//! Group and project rows of the rail (`RailGroupRow`, `RailProjectItem`): the fold motion,
//! the chats toggle and the hover row actions.

use model::chats::Chat;
use model::projects::{Event as ProjectEvent, Group, GroupUpdates, Project};
use model::rail_peek::Target;
use rune::{El, PointerPress, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;
use ui::shell;
use ui::type_::sans;

use crate::rail::Paint;
use crate::rail_arrange::ListRow;
use crate::rail_forms::rename_field;
use crate::rail_live::RailIndex;
use crate::State;

use super::chat_row::chat_list;
use super::{FOLD_CLOSE, FOLD_LIFT, FOLD_OPEN, glyph, renaming};

/// The rail row's gap between the name box and its trailing actions (`gap-2`).
const ROW_GAP: f32 = 8.0;

/// A group row (`RailGroupRow`): the folder in the group's colour (or the chevron when open),
/// the name, and a press that folds it. `forced`: the filter holds it open, so a press folds
/// nothing (and saves no fold to find once the filter clears).
pub(super) fn group_row(s: &State, t: &'static Tokens, group: &Group, folded: bool, forced: bool) -> El {
    let c = &t.colors;
    let lead = if folded {
        let ink = group
            .color
            .as_deref()
            .map_or(c.muted_foreground, |n| shell::project_color(t, n));
        icon(glyph("Folder"), 14.0).color(ink)
    } else {
        icon(glyph("ChevronDown"), 12.0).color(c.muted_foreground)
    };
    let id = group.id.clone();
    let drag_id = group.id.clone();
    let e = row()
        .key(format!("rail-group-{}", group.id))
        .role("button")
        .label(group.name.clone())
        .expanded(!folded)
        .w_full()
        .h(32.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        // Focusable, so Shift+F10 and the Menu key open its menu.
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(row().w(16.0).h(16.0).center().a11y_hidden().child(lead));
    if let Some(r) = renaming(s, &Paint::Group(group.id.clone())) {
        return e.child(rename_field(t, &r.edit));
    }
    let menu_id = id.clone();
    let row_key = format!("rail-group-{}", group.id);
    s.rail.rows.drew(row_key.clone());
    e.child(
        text(group.name.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(c.foreground)
            .single_line()
            .truncate()
            .min_w(0.0)
            .grow(1.0),
    )
    .on_key({
        let id = id.clone();
        move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| {
            // Up and Down move between the rows, Left and Right fold and unfold the group
            // (`rail_keys`).
            let fold = match crate::rail_keys::row_key(key) {
                Some(step @ (crate::rail_keys::RowKey::Up | crate::rail_keys::RowKey::Down)) => {
                    return crate::rail_keys::step(s, &row_key, step == crate::rail_keys::RowKey::Up, tx);
                }
                // Held open by the filter, a fold would show only once the filter clears.
                Some(crate::rail_keys::RowKey::Fold) if !folded && !forced => true,
                Some(crate::rail_keys::RowKey::Unfold) if folded && !forced => false,
                _ => return false,
            };
            s.group_step(ProjectEvent::UpdateGroup(id.clone(), GroupUpdates { is_collapsed: Some(fold), ..Default::default() }));
            true
        }
    })
    .on_press(move |s: &mut State| {
        if forced {
            return;
        }
        s.group_step(ProjectEvent::UpdateGroup(
            id.clone(),
            GroupUpdates {
                is_collapsed: Some(!folded),
                ..Default::default()
            },
        ));
    })
    .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
        s.open_group_menu(&menu_id, at)
    })
    .on_drag(crate::rail_project_drag::group_drag(drag_id))
}

/// A project row and, expanded, its chats under it unless the user folded them.
/// A list row's key: its chat's id, or its folder's.
fn row_key(row: &ListRow<'_>) -> String {
    match row {
        ListRow::Chat(chat) => chat.session_id.clone(),
        ListRow::Folder { id, .. } => format!("folder:{id}"),
    }
}

/// `rows` in the order `list` drew them last while the order is held.
fn held_rows<'a>(s: &State, list: &str, rows: Vec<ListRow<'a>>) -> Vec<ListRow<'a>> {
    let order = s.held_order(list, rows.iter().map(row_key).collect());
    let mut rest: Vec<Option<ListRow<'a>>> = rows.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|key| rest.iter_mut().find(|r| r.as_ref().is_some_and(|r| row_key(r) == *key)).and_then(Option::take))
        .collect()
}

pub(super) fn project_rows(
    ix: &RailIndex,
    t: &'static Tokens,
    project: &Project,
    collapsed: bool,
    still: bool,
    filter_hit: Option<&model::sidebar_layout::filter::FilterHit>,
) -> Vec<El> {
    let s = ix.s;
    let is_active = s.active_project().is_some_and(|a| a.id == project.id);
    // `useProjectChats`: scoped by the project's worktree pick.
    let folded = ix.project_chats(project);
    // The filter: a project kept for some of its chats lists only those, unfolded and in full,
    // with no Archived shelf. Kept by its own (or its group's) name, it lists as it is.
    let narrowed = filter_hit.filter(|hit| !hit.all);
    let chats: Vec<&Chat> =
        folded.iter().map(|c| &**c).filter(|c| narrowed.is_none_or(|hit| hit.chat_ids.contains(&c.session_id))).collect();
    // A folder of this project being named keeps the list open, so its field shows.
    let naming_folder_id = match s.rail.rename.as_ref().map(|r| &r.target) {
        Some(Paint::Folder(folder))
            if s.session.sidebar.shown().and_then(|l| l.folders.get(folder)).is_some_and(|f| f.project_id == project.id) =>
        {
            Some(folder)
        }
        _ => None,
    };
    let naming_folder = naming_folder_id.is_some();
    let hidden = !s.project_chats_expanded(&project.id) && !naming_folder && narrowed.is_none();
    // The collapsed rail draws no folder rows: its chats stand in a flat column.
    // While the filter narrows the list, a folder shows when it holds a match, its own name
    // matched (empty or not), or it is being named (a new folder is empty).
    let kept_folders: Option<Vec<String>> =
        narrowed.map(|hit| hit.folder_ids.iter().chain(naming_folder_id).cloned().collect());
    // The chat being renamed stays under a folded folder, so its field shows.
    let rows = crate::rail_arrange::list_rows(
        &chats,
        s.session.sidebar.shown(),
        &project.id,
        collapsed,
        kept_folders.as_deref(),
        super::renaming_chat(s),
    );
    // While the pointer is on the rail, activity does not move rows under it (the order hold).
    let rows = held_rows(s, &format!("chats:{}:{collapsed}", project.id), rows);
    // The expanded rail's Archived shelf (none on the collapsed rail, as React's, nor while the
    // filter narrows the list).
    let archived_rows = if collapsed || narrowed.is_some() { Vec::new() } else { ix.project_archived(project) };
    let archived: Vec<&Chat> = archived_rows.iter().map(|c| &**c).collect();
    // The list folds when it draws anything: chats, a folder (even an empty one), or the shelf.
    let has_rows = !rows.is_empty() || !archived.is_empty();
    let id = project.id.clone();
    let menu_id = project.id.clone();
    let key = format!("project-item-{}", project.id);
    let icon = crate::project_icons::view(s, t, project, 16.0);
    let row_el = match renaming(s, &Paint::Project(project.id.clone())).filter(|_| !collapsed) {
        Some(r) => row()
            .key(key)
            .w_full()
            .h(30.0)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .child(icon)
            .child(rename_field(t, &r.edit)),
        None => {
            // The pointer's hover is drawn (`hover_group`), as React's `group-hover` is CSS;
            // keyboard focus and an open menu show the row's controls from state.
            let shown = s.rail.focused_project.as_deref() == Some(project.id.as_str()) || menu_open_on(s, &project.id);
            // The project icon stays; the fold chevron sits at the row's end (`fold_toggle`).
            let lead = icon;
            // While the filter holds the list open, the chevron shows it open and folds nothing.
            let forced = narrowed.is_some();
            let fold = (!collapsed && has_rows).then_some((!hidden, chats.len(), forced));
            let status = crate::rail_live_view::row_status(ix, project, &rows, hidden);
            let marks = crate::rail_live_view::status_marks(t, project, &status);
            let row_label = crate::rail_live_view::project_label(project, is_active, status.crashed);
            let trailing = (!collapsed).then(|| row_actions(s, t, project, is_active, shown, marks, fold));
            let pick = s.layout.record.worktree_pick_by_project.get(&project.id).map(String::as_str);
            let worktree = model::worktrees::active_worktree(project, pick).map(model::worktrees::worktree_label);
            let switch = project.id.clone();
            let focus_id = project.id.clone();
            let card_id = project.id.clone();
            let drag_id = project.id.clone();
            // A press on the open project's row also folds or unfolds its chats.
            let toggles = is_active && has_rows && !collapsed && !forced;
            let mut project_row = shell::project_row(
                t,
                &project.name,
                lead,
                is_active,
                collapsed,
                trailing,
                worktree,
                (!collapsed).then_some(shown),
                move |s: &mut State| s.open_worktree_switcher(&switch),
            )
            .key(key)
            .label(row_label)
            .hover_group()
            // React's row is `group` + `focus-within`: its chevron and row actions show while
            // the row or one of them has keyboard focus, not only under the pointer.
            .on_focus_within_change(move |s: &mut State, within: bool, _tx: &mut Tx| {
                if within {
                    s.rail.focused_project = Some(focus_id.clone());
                } else if s.rail.focused_project.as_deref() == Some(&focus_id) {
                    s.rail.focused_project = None;
                }
            });
            // Collapsed, the project card stands in for the name's tooltip.
            if collapsed {
                project_row.set_help("");
            }
            // Collapsed, hovering the icon opens the project card, which is state.
            if collapsed {
                project_row = project_row.on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
                    s.peek_hover(Target::Card(card_id.clone()), on);
                });
            }
            let key_id = project.id.clone();
            let expanded = !hidden;
            // Left and Right fold what the chevron folds, and not while the filter holds it open.
            let folds = has_rows && !forced;
            let row_key = format!("project-item-{}", project.id);
            s.rail.rows.drew(row_key.clone());
            project_row
            .on_key(move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| {
                // Up and Down move between the rows, Left and Right fold and unfold the
                // project's chats (`rail_keys`).
                match crate::rail_keys::row_key(key) {
                    Some(step @ (crate::rail_keys::RowKey::Up | crate::rail_keys::RowKey::Down)) => {
                        return crate::rail_keys::step(s, &row_key, step == crate::rail_keys::RowKey::Up, tx);
                    }
                    Some(crate::rail_keys::RowKey::Fold) if folds && expanded => s.toggle_project_chats(&key_id),
                    Some(crate::rail_keys::RowKey::Unfold) if folds && !expanded => s.toggle_project_chats(&key_id),
                    _ => return false,
                }
                true
            })
            .on_press(move |s: &mut State| {
                if toggles {
                    s.toggle_project_chats(&id);
                }
                s.select_project(&id);
            })
            .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
                s.open_project_menu(&menu_id, at)
            })
            .on_drag(crate::rail_project_drag::project_drag(drag_id))
        }
    };
    let mut out = vec![row_el];
    // The collapsed rail has no chevron: a folded list is simply not drawn.
    if hidden || !has_rows {
        return out;
    }
    if collapsed {
        out.push(crate::rail_peek_view::collapsed_chats(ix, t, project, &chats, still));
        return out;
    }
    let mut list = col()
        .key(format!("rail-chats-collapse-{}", project.id))
        .role("list")
        .label(format!("Chats in {}", project.name))
        .w_full()
        .gap(1.0)
        // The chat list's `pb-1` under its last row.
        .pb(4.0)
        .children(chat_list(ix, t, &project.id, rows, true, false, false, narrowed.is_some()));
    if let Some(shelf) = super::chat_row::archived_shelf(ix, t, &project.id, &archived) {
        list = list.child(shelf);
    }
    out.push(list.transition(fold_transition(still)));
    out
}

/// The fold's (open, close) seconds; None under Reduce Motion, where nothing moves.
pub(crate) fn fold_motion(still: bool) -> Option<(f32, f32)> {
    (!still).then_some((FOLD_OPEN, FOLD_CLOSE))
}

/// `RailChatCollapse`: the list fades in lifting 4 px over [`FOLD_OPEN`] and out over
/// [`FOLD_CLOSE`], its slot closing as it goes; no motion under Reduce Motion.
pub(super) fn fold_transition(still: bool) -> Transition {
    match fold_motion(still) {
        None => Transition::none(),
        Some((open, close)) => Transition::offset(0.0, -FOLD_LIFT)
            .combined(Transition::opacity())
            .hold_layout()
            .springs(SpringPair::new(Spring::smooth(open, 0.0), Spring::smooth(close, 0.0))),
    }
}

/// Whether the project menu, or the colour picker it opened, is up for `project` as the row's
/// "More actions" dropdown (no press point): the row keeps its actions showing meanwhile.
fn menu_open_on(s: &State, project: &str) -> bool {
    s.rail.at.is_none()
        && s.rail.project.as_deref() == Some(project)
        && (s.overlays.is_open(crate::rail::PROJECT_MENU) || s.overlays.is_open(crate::rail::COLOUR))
}

/// The fold chevron at the end of a project row with chats, always visible: right when
/// folded, turned down when open; a folded list shows its chat count before it. `forced`: the
/// filter holds the list open, so the chevron is disabled.
fn fold_toggle(t: &'static Tokens, project: &Project, open: bool, count: usize, forced: bool) -> El {
    let c = &t.colors;
    let id = project.id.clone();
    let chevron = action_hit(
        t,
        icon(glyph("ChevronRight"), 12.0)
            .color(c.muted_foreground)
            .key(format!("project-chats-chevron-{}", project.id))
            .icon_rotation(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }),
        !forced,
    )
    .key(format!("project-chats-toggle-{}", project.id))
    .label(format!("{} chats in {}", if open { "Hide" } else { "Show" }, project.name))
    .expanded(open)
    .disabled(forced);
    let chevron = if forced { chevron } else { chevron.on_press(move |s: &mut State| s.toggle_project_chats(&id)) };
    let mut out = row().gap(4.0).items_center().shrink();
    if !open && count > 0 {
        out = out.child(
            text(count.to_string())
                .key(format!("project-chats-count-{}", project.id))
                .font(sans(11.0, 400.0, 14.0))
                .color(c.muted_foreground)
                .single_line(),
        );
    }
    out.child(chevron)
}

/// How far a row action's hit area reaches past its 20 px face: 2 points to each side, which
/// meets the next action across their 4 px gap without overlapping it, and 4 above and below,
/// 28 points in all inside the 30 px row. Negative margins keep the layout at 20 px.
const HIT_X: f32 = 2.0;
const HIT_Y: f32 = 4.0;

/// A row action's button: a 24 x 28 hit area around its 20 px face (`ROW_ACTION_CLASS` and
/// its `after:` hit area), which lights while the pointer is anywhere in it. The glyph turns
/// from muted to foreground ink on hover (`hover:text-foreground`).
fn action_hit(t: &'static Tokens, glyph: El, enabled: bool) -> El {
    let c = &t.colors;
    let glyph = if enabled { glyph.group_color(c.foreground) } else { glyph };
    let face = row()
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .group_fill(c.row_hover)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(glyph.a11y_hidden());
    let hit = row()
        .role("button")
        .size(20.0 + 2.0 * HIT_X, 20.0 + 2.0 * HIT_Y)
        .mx(-HIT_X)
        .my(-HIT_Y)
        .shrink()
        .center()
        .focusable(enabled)
        .child(face);
    if enabled { hit.hover_group() } else { hit }
}

/// A 20 px icon action at the end of a project row.
/// It shows at `rest` and fully while the row's hover group is lit.
fn row_action(t: &'static Tokens, key: String, glyph_name: &str, label: String, rest: f32) -> El {
    // The wrapper follows the row's hover; the button inside is a hover group of its own.
    row()
        .key(format!("{key}-slot"))
        .shrink()
        .group_opacity(rest, 1.0)
        .child(action_hit(t, icon(glyph(glyph_name), 12.0).color(t.colors.muted_foreground), true).key(key).label(label.clone()).help(label))
}

/// A project row's trailing actions (`ProjectItem`): "More actions" and "Project settings"
/// while hovered, the status marks (always shown), then the new-chat `+`, which the open
/// project keeps at rest (the others keep its room, so nothing moves on hover). As in React,
/// the hover actions sit over the name box's end (`absolute inset-y-0 right-0`) with no
/// backdrop: the name fades out before them (`shell::project_row`), so nothing reflows, a
/// translucent rail shows no patch, and the pointer's hover needs no commit. They hang from a
/// zero-size anchor at the marks' left, the row's 8 px gap after the name box.
fn row_actions(
    s: &State,
    t: &'static Tokens,
    project: &Project,
    is_active: bool,
    shown: bool,
    marks: Option<El>,
    fold: Option<(bool, usize, bool)>,
) -> El {
    let (more_id, settings_id, chat_in) = (project.id.clone(), project.id.clone(), project.id.clone());
    let more_key = if menu_open_on(s, &project.id) {
        crate::rail::PROJECT_MENU_TRIGGER.to_owned()
    } else {
        format!("project-more-{}", project.id)
    };
    let rest = if shown { 1.0 } else { 0.0 };
    let hover_actions = row()
        .key(format!("project-row-actions-{}", project.id))
        .gap(4.0)
        .items_center()
        .pin(None, Some(0.0), Some(ROW_GAP), None)
        .group_opacity(rest, 1.0)
        .child(
            row_action(t, more_key, "MoreHorizontal", format!("More actions for {}", project.name), 1.0)
                .on_press(move |s: &mut State| s.open_project_dropdown(&more_id)),
        )
        .child(
            row_action(t, format!("project-settings-{}", project.id), "Settings", format!("Settings for {}", project.name), 1.0)
                .on_press(move |s: &mut State| s.open_project_settings(Some(&settings_id), None)),
        );
    let mut actions = row().gap(4.0).items_center().shrink().child(el().absolute(0.0, 0.0).size(0.0, 20.0).child(hover_actions));
    if let Some(marks) = marks {
        actions = actions.child(marks);
    }
    actions = actions.child(
        row_action(
            t,
            format!("rail-new-chat-in-{}", project.id),
            "Plus",
            format!("New chat in {}", project.name),
            if is_active || shown { 1.0 } else { 0.0 },
        )
        .on_press(move |s: &mut State| s.open_new_chat(Some(&chat_in), None, "project-row")),
    );
    match fold {
        Some((open, count, forced)) => actions.child(fold_toggle(t, project, open, count, forced)),
        None => actions,
    }
}
