//! The collapsed rail's chats and hover panels (`RailProjectChats` collapsed, `RailHoverPanel`,
//! `ProjectIconItem`): one agent icon per chat with its status dot, "···" for Show more, the
//! chat peek beside the rail with the project row and its chats drawn expanded, and the project
//! icon's card with the worktree, the uncommitted diff stat and a terminal crash.

use model::chats::Chat;
use model::projects::Project;
use model::rail_peek::Target;
use rune::{Align, El, PointerPress, Side, Tx, col, el, icon, row, text};
use theme::Tokens;
use ui::shell;
use ui::type_::{mono, sans};

use crate::State;
use crate::rail_view::{hidden_count, row_shown};

/// The panels' width (`w-60`).
pub(crate) const PANEL_WIDTH: f32 = 240.0;
/// `RAIL_HOVER_PANEL_SIDE_OFFSET`: from the collapsed row's edge (x 43) to the panel (x 60).
pub(crate) const SIDE_OFFSET: f32 = 17.0;
/// `RAIL_HOVER_PANEL_PADDING`: the panel's inset, which it opens above the project row so its
/// first row lines up with it.
pub(crate) const PANEL_PADDING: f32 = 4.0;
/// The collapsed row's 30 px square starts 13 px into the 56 px rail.
const COLLAPSED_INSET: f32 = 13.0;

fn square(t: &'static Tokens) -> El {
    let c = &t.colors;
    row()
        .role("button")
        .w(30.0)
        .h(30.0)
        .ml(COLLAPSED_INSET)
        .center()
        .radius(8.0)
        .hover(c.row_hover)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
}

/// A project's chats on the collapsed rail: an agent icon per shown chat at its expanded y,
/// then "···" when some do not fit. Resting on the list opens the chat peek.
pub(crate) fn collapsed_chats(
    s: &State,
    t: &'static Tokens,
    project: &Project,
    chats: &[&Chat],
    still: bool,
) -> El {
    let open = crate::view::active_chat_session(s);
    let pinned = open
        .as_deref()
        .and_then(|id| chats.iter().position(|c| c.session_id == id));
    let all = s.rail.shown_all.contains(&project.id);
    let hidden = hidden_count(chats.len(), pinned);
    let pid = project.id.clone();
    let mut list = col()
        .key(format!("rail-chats-{}", project.id))
        .role("list")
        .label(format!("Chats in {}", project.name))
        .w_full()
        .gap(1.0)
        .pb(4.0)
        .on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            s.peek_hover(Target::Chats(pid.clone()), on)
        });
    for (i, chat) in chats
        .iter()
        .enumerate()
        .filter(|(i, _)| row_shown(*i, pinned, all))
    {
        list = list.child(chat_icon_row(s, t, chat, Some(i) == pinned, still));
    }
    if hidden > 0 || all {
        let key = project.id.clone();
        list = list.child(
            square(t)
                .key(format!("rail-show-more-{}", project.id))
                .label(if all {
                    "Show fewer chats".to_owned()
                } else {
                    format!("Show {hidden} more chats")
                })
                .expanded(all)
                .child(
                    text("···")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut State| {
                    if !s.rail.shown_all.remove(&key) {
                        s.rail.shown_all.insert(key.clone());
                    }
                }),
        );
    }
    list
}

/// One chat on the collapsed rail: its agent icon with the status dot on its corner; the title,
/// agents, started-by and state stay in the accessible name.
fn chat_icon_row(s: &State, t: &'static Tokens, chat: &Chat, open: bool, still: bool) -> El {
    let c = &t.colors;
    let facts = crate::rail_live_view::chat_facts(s, chat);
    let hovered = s.rail.hovered_chat.as_deref() == Some(chat.session_id.as_str());
    // An open chat sits on the Rail keycap (`RailChatRow` `open`), and its cutouts take it.
    let surface = if open {
        c.rail_keycap_fill
    } else if hovered {
        c.rail_row_hover_solid
    } else {
        c.rail_ground
    };
    let mut boxed = el()
        .size(14.0, 14.0)
        .child(crate::rail_live_view::chat_icon_in(
            s, t, chat, surface, 12.0, false, true,
        ));
    if let Some(dot) = shell::chat_status_dot(t, facts.state, still) {
        boxed = boxed.child(dot);
    }
    let (hover_id, open_id, menu_id) = (
        chat.session_id.clone(),
        chat.session_id.clone(),
        chat.session_id.clone(),
    );
    let icon_row = square(t)
        .key(format!("rail-chat-{}", chat.session_id))
        .label(crate::rail_live_view::chat_label(chat, &facts))
        .fill(if open {
            c.rail_keycap_fill
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(if open {
            c.rail_keycap_fill
        } else {
            c.row_hover
        })
        .child(boxed)
        .on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            if on {
                s.rail.hovered_chat = Some(hover_id.clone());
            } else if s.rail.hovered_chat.as_deref() == Some(&hover_id) {
                s.rail.hovered_chat = None;
            }
        })
        .on_press(move |s: &mut State| {
            s.open_chat(&open_id);
            // A chat opened from the collapsed rail closes its peek, as the peek's rows do.
            s.rail.peek.close();
        })
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
            s.open_chat_menu(&menu_id, at)
        });
    let icon_row = if open {
        ui::paint::shadows(icon_row, &t.shadows.rail_keycap_shadow)
    } else {
        icon_row
    };
    crate::rail_drag::draggable(s, chat, false, icon_row)
}

/// The panel surface (`RailHoverPanelContent`): beside `project`'s collapsed row, 4 px above
/// it, so its first row lines up with the row. The pointer resting on it keeps it open.
fn panel(t: &'static Tokens, key: &str, project: &Project) -> El {
    let c = &t.colors;
    col()
        .key(key.to_owned())
        .anchored(
            format!("project-item-{}", project.id),
            Side::Right,
            Align::Start,
            SIDE_OFFSET,
        )
        .offset(0.0, -PANEL_PADDING)
        .w(PANEL_WIDTH)
        .padding(PANEL_PADDING)
        .gap(1.0)
        .radius(10.0)
        .fill(c.popover)
        .border(0.5, c.popover_edge)
        .shadow(4.0, 16.0, rune::Color::BLACK.alpha(0.16))
        .on_hover_change(|s: &mut State, on: bool, _tx: &mut Tx| s.peek_panel_hover(on))
}

/// `RailHoverPanelProjectRow`: 30 px, the 16 px icon, the name in medium secondary ink, then
/// `trail`.
fn panel_project_row(s: &State, t: &'static Tokens, project: &Project, trail: Vec<El>) -> El {
    row()
        .key("rail-panel-project")
        .w_full()
        .h(30.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(
            row()
                .size(16.0, 16.0)
                .shrink()
                .center()
                .child(crate::project_icons::view(s, t, project, 16.0)),
        )
        .child(
            text(project.name.clone())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.secondary_foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .children(trail)
}

/// The picked worktree's branch, not interactive (`RailWorktreeBranch interactive={false}`).
fn worktree_branch(s: &State, t: &'static Tokens, project: &Project) -> Option<El> {
    let pick = s
        .layout
        .record
        .worktree_pick_by_project
        .get(&project.id)
        .map(String::as_str);
    let branch =
        model::worktrees::active_worktree(project, pick).map(model::worktrees::worktree_label)?;
    let c = &t.colors;
    Some(
        row()
            .key("rail-panel-worktree")
            .shrink()
            .min_w(0.0)
            .gap(4.0)
            .items_center()
            .label(format!("Worktree: {branch}"))
            .child(
                icon(&theme::icons::GIT_BRANCH, 10.0)
                    .color(c.muted_foreground)
                    .a11y_hidden(),
            )
            .child(
                text(branch.to_owned())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .single_line()
                    .truncate()
                    .min_w(0.0),
            ),
    )
}

/// The project's uncommitted line stat (`ProjectDiffStat`); None while unknown or clean.
pub(crate) fn diff_stat(s: &State, project: &Project) -> Option<(u64, u64)> {
    let path = project
        .path
        .as_deref()
        .filter(|_| project.client.is_git_repo != Some(false))?;
    let stat = s.git.cache.diff_stat(path)?;
    (stat.added > 0 || stat.removed > 0).then_some((u64::from(stat.added), u64::from(stat.removed)))
}

/// Draws the shown hover panel, if any, on `layer`.
pub(crate) fn layer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.rail.collapsed_drawn.get() {
        return;
    }
    // A drag that started in the chat peek keeps its panel mounted, unseen, until it ends.
    let dragged_from = s
        .rail
        .drag
        .from_peek
        .as_ref()
        .filter(|_| s.workspace.chat_drag.is_some())
        .map(|id| Target::Chats(id.clone()));
    let hidden_drag_source = dragged_from.is_some();
    match dragged_from.as_ref().or(s.rail.peek.shown()) {
        Some(Target::Chats(id)) => {
            let Some(project) = s.projects.store.projects.iter().find(|p| p.id == *id) else {
                return;
            };
            let chats = s.rail_project_chats(project);
            let hidden = s.layout.record.chats_hidden_by_project.get(&project.id) == Some(&true);
            if chats.is_empty() || hidden {
                return;
            }
            let trail = worktree_branch(s, t, project).into_iter().collect();
            let panel = panel(t, "rail-chat-peek", project)
                .child(panel_project_row(s, t, project, trail))
                .children(crate::rail_view::chat_list(
                    s,
                    t,
                    &project.id,
                    chats,
                    true,
                    true,
                ));
            layer.push(if hidden_drag_source {
                panel.opacity(0.0).a11y_hidden()
            } else {
                panel
            });
        }
        Some(Target::Card(id)) => {
            let Some(project) = s.projects.store.projects.iter().find(|p| p.id == *id) else {
                return;
            };
            let c = &t.colors;
            let mut trail: Vec<El> = worktree_branch(s, t, project).into_iter().collect();
            if let Some((added, removed)) = diff_stat(s, project)
                && let Some(counts) = ui::diff_stat_counts::diff_stat_counts(
                    t,
                    added,
                    removed,
                    true,
                    mono(12.0, 400.0, 16.0),
                )
            {
                trail.push(
                    row()
                        .key("project-diff-stat")
                        .shrink()
                        .label(format!(
                            "Uncommitted changes: {added} added, {removed} removed"
                        ))
                        .help("Uncommitted changes")
                        .child(counts.a11y_hidden()),
                );
            }
            if s.project_status(&project.id).crashed {
                trail.push(
                    text("Terminal crashed")
                        .key("rail-project-card-crashed")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.destructive)
                        .single_line(),
                );
            }
            layer.push(
                panel(t, "rail-project-card", project)
                    .child(panel_project_row(s, t, project, trail)),
            );
        }
        None => {}
    }
}

#[cfg(test)]
#[path = "rail_peek_view_tests.rs"]
mod tests;
