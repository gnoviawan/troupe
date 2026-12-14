//! The rail's body (`RailBody`, `ProjectSidebar`): navigation, the Projects section with its
//! groups, project rows and each project's chats, the Quick chats section, and the footer
//! actions. Rows open their context menus on a secondary press; the overlays themselves live in
//! `rail_menus`, `rail_forms`, `theme_picker` and `keys`.

use client::link::Status;
use model::chats::Chat;
use model::projects::{Event as ProjectEvent, Group, GroupUpdates, Project};
use model::rail_peek::Target;
use rune::{El, PointerPress, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::shell;
use ui::type_::sans;

use crate::rail::{Paint, Rename};
use crate::rail_forms::rename_field;
use crate::rail_live::RailIndex;
use crate::{State, keys, rail_menus, theme_picker};

/// How many chats a list shows before its "Show N more" row (`RAIL_CHAT_LIMIT`).
const CHAT_LIMIT: usize = 5;
/// The `shown_all` key of the Quick chats list (project lists use the project id).
const QUICK_LIST: &str = "quick-chats";
/// `RailChatCollapse`: a chat list unfolds over 200 ms and folds over 150 ms, its rows lifting
/// 4 px as they fade.
pub(crate) const FOLD_OPEN: f32 = 0.2;
pub(crate) const FOLD_CLOSE: f32 = 0.15;
const FOLD_LIFT: f32 = 4.0;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&i::X)
}

/// The rail's body. `toggle` is false in the phone drawer, which has its own close button;
/// `still` is Reduce Motion; `lights` is the macOS traffic lights' reach (`shell::rail_header`).
pub fn body(
    s: &State,
    t: &'static Tokens,
    collapsed: bool,
    still: bool,
    toggle: Option<El>,
    lights: f32,
    layer: &mut Vec<El>,
) -> El {
    let active = s.active_project();
    let has_project = active.is_some();
    let can_canvas = active.is_some_and(|p| p.path.is_some());
    let nav = col()
        .w_full()
        .pt(8.0)
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0)
        .child(
            // With no project, New chat opens a quick chat (`newChatKind`).
            shell::nav_row(t, &i::CHAT_EDIT, "New chat", collapsed, false)
                .key("rail-new-chat")
                .on_press(|s: &mut State| s.open_new_chat(None, None, "rail")),
        )
        .child(
            shell::nav_row(t, &i::SEARCH_LIST, "Search", collapsed, false)
                .key("rail-search")
                .on_press(|s: &mut State| s.open_palette(false)),
        )
        .child(
            shell::nav_row(t, &i::CANVAS, "Canvas", collapsed, !can_canvas)
                .key("rail-canvas")
                .label("Open canvas")
                .on_press(|s: &mut State| {
                    s.drawer_end_rename(true);
                    s.close_drawer_raw();
                    s.open_project_canvas();
                }),
        )
        .child(
            shell::nav_row(
                t,
                &i::CALENDAR_CLOCK,
                "Automations",
                collapsed,
                !has_project,
            )
            .key("rail-automations")
            .label("Open automations")
            .on_press(|s: &mut State| s.open_automations()),
        );

    // The overlays the rail opens go on the layer every build; only the lists below are cached.
    crate::worktree_switcher::layer(s, t, collapsed, layer);
    crate::rail_peek_view::layer(s, t, layer);
    let add = (!collapsed).then(|| {
        let add = shell::rail_button(
            t,
            &i::PLUS,
            "Add project or folder group",
            20.0,
            12.0,
            s.overlays.is_open(crate::rail::ADD_MENU),
        )
        .key("rail-add-project");
        rail_menus::add_menu(s, t, layer, add)
    });
    // A commit that changes nothing the lists read (typing, a streamed reply, a toast) reuses
    // them whole; `rail_stamp::inputs` names everything they read.
    let inputs = crate::rail_stamp::inputs(s, t, collapsed, still);
    // The lists follow their undecoded agent glyphs, so a decode builds them again.
    let build = move || s.agent_icons.following(|| lists(s, t, collapsed, still, add));
    #[cfg(test)]
    let cached = if PLAIN_MEMO.with(std::cell::Cell::get) { rune::memo(LISTS, inputs, build) } else { rune::region_with(LISTS, inputs, build) };
    #[cfg(not(test))]
    let cached = rune::region_with(LISTS, inputs, build);
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(nav)
        .child(cached);
    if !collapsed {
        body = body.children(crate::ssh_view::rail_section(s, t));
    }
    let footer_items = [
        shell::rail_button(t, &i::SLIDERS, "Settings", 28.0, 14.0, false)
            .key("rail-settings")
            .on_press(|s: &mut State| s.open_settings(None)),
        shell::rail_button(t, &i::BUG, "Report a bug", 28.0, 14.0, false)
            .key("rail-report-bug")
            .on_press(|s: &mut State| s.open_bug_report()),
        shell::rail_button(
            t,
            &i::PALETTE,
            "Color themes",
            28.0,
            14.0,
            s.overlays.is_open(theme_picker::KEY),
        )
        .key("rail-color-themes")
        .on_press(|s: &mut State| s.open_theme_picker()),
        shell::rail_button(
            t,
            &i::KEYBOARD,
            "Open keyboard shortcuts menu",
            28.0,
            14.0,
            s.overlays.is_open(keys::MENU),
        )
        .key("rail-shortcuts")
        .on_press(|s: &mut State| s.overlays.open(keys::MENU)),
    ];
    let footer = if collapsed {
        // `flex-col-reverse` (`RailFooter`): Settings sits in the bottom corner, the shortcuts
        // menu on top.
        col()
            .w_full()
            .items_center()
            .gap(6.0)
            .pb(10.0)
            .children(footer_items.into_iter().rev())
    } else {
        row()
            .w_full()
            .px(14.0)
            .gap(6.0)
            .pb(10.0)
            .children(footer_items)
    };
    col()
        .w_full()
        .h_full()
        .child(shell::rail_header(t, collapsed, toggle, lights))
        .child(body.scroll(rune::ScrollSpec {
            stick_bottom: false,
        }).on_layout_tx(crate::rail_project_drag::watch_rail))
        .child(footer)
}

/// The region key of the rail's cached lists.
const LISTS: &str = "rail-lists";

#[cfg(test)]
thread_local! {
    /// How many times the lists' closure ran.
    pub(crate) static LIST_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Key the lists by a plain memo with the same inputs. Debug builds build every reused
    /// region again to check it, which a build count would read as a miss; a memo hits and
    /// misses on the same inputs as the region (the app reads no `Tracked` state).
    pub(crate) static PLAIN_MEMO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The rail's lists under the navigation: the Groups, Projects and Quick chats sections with
/// their headers, or the collapsed rail's project icons. `add` is the Projects header's `+`
/// with its menu, which the caller builds (the menu goes on the layer).
fn lists(s: &State, t: &'static Tokens, collapsed: bool, still: bool, add: Option<El>) -> El {
    #[cfg(test)]
    LIST_BUILDS.with(|n| n.set(n.get() + 1));
    let ix = &RailIndex::new(s);
    let mut projects = col()
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0)
        .role("list")
        .label("Projects");
    let (groups, ungrouped) = layout(&s.session.projects.store.projects, &s.session.projects.store.groups);
    let drag_preview = crate::rail_project_drag::preview_ids(s);
    let mut grouped = col().w_full().px(8.0).gap(4.0).role("list").label("Groups");
    let has_groups = !groups.is_empty();
    for (group, members) in groups {
        let folded = group.is_collapsed == Some(true);
        if collapsed {
            for project in members {
                projects = projects.child(crate::rail_project_drag::project_frame(
                    s,
                    t,
                    &project.id,
                    project_rows(ix, t, project, true, still),
                    &drag_preview,
                ));
            }
            continue;
        }
        // An open group sits on a faint block that spans its member rows.
        let mut block = col()
            .key(format!("rail-group-block-{}", group.id))
            .w_full()
            .mx(-4.0)
            .px(4.0)
            .gap(1.0)
            .radius(10.0)
            .child(group_row(s, t, group, folded));
        if !folded {
            block = block.pb(4.0).fill(t.colors.row_hover);
            for project in members {
                block = block.child(crate::rail_project_drag::project_frame(
                        s,
                        t,
                        &project.id,
                        project_rows(ix, t, project, false, still),
                        &drag_preview,
                    ));
            }
        }
        grouped = grouped.child(crate::rail_project_drag::group_frame(s, &group.id, block, &drag_preview));
    }
    for project in ungrouped {
        projects = projects.child(crate::rail_project_drag::project_frame(
                s,
                t,
                &project.id,
                project_rows(ix, t, project, collapsed, still),
                &drag_preview,
            ));
    }
    if !collapsed {
        projects = projects.child(crate::rail_archive::projects_tail(s, t));
    }

    let mut body = col().w_full();
    if collapsed {
        // The Projects header becomes `RailSectionDivider`, whose 12 px top pad stands in for
        // 12 of the 22 px over the expanded header, so the project rows keep their y.
        body = body
            .child(el().h(10.0))
            .child(shell::section_divider(t))
            .child(el().h(2.0))
            .child(crate::rail_hosts_view::sections(s, t, projects, true));
    } else {
        body = body.child(el().h(22.0));
        let quick = col()
            .w_full()
            .px(8.0)
            .gap(1.0)
            .role("list")
            .label("Quick chats")
            .children(chat_list(ix, t, QUICK_LIST, s.session.chats.quick().collect(), false, false));
        // With more than one computer, the shown computer's groups go in its own
        // section, as a parked computer's projects do, so folding it hides them and
        // switching computers does not move them. New folder group stays in the
        // Projects `+` menu.
        let groups_in_section = has_groups && !s.fleet.parked.is_empty();
        let (grouped, shown_rows) = if groups_in_section {
            (None, col().w_full().gap(4.0).child(grouped).child(projects))
        } else {
            (Some(grouped), projects)
        };
        if let Some(grouped) = grouped.filter(|_| has_groups) {
            let new_group = shell::rail_button(
                t,
                glyph("FolderPlus"),
                "New folder group",
                20.0,
                12.0,
                false,
            )
            .key("rail-new-group")
            .on_press(|s: &mut State| s.overlays.open(crate::rail::NEW_GROUP));
            body = body
                .child(shell::section_header(t, "Groups", Some(new_group)))
                .child(el().h(2.0))
                .child(grouped)
                .child(el().h(14.0));
        }
        body = body
            .child(shell::section_header(t, "Projects", add))
            .child(el().h(2.0))
            .child(crate::rail_hosts_view::sections(s, t, shown_rows, false))
            .child(el().h(12.0))
            .child(shell::section_header(
                t,
                "Quick chats",
                Some(
                    shell::rail_button(t, &i::PLUS, "New quick chat", 20.0, 12.0, false)
                        .key("rail-new-quick-chat")
                        .on_press(|s: &mut State| s.open_new_quick_chat("quick-chats-header")),
                ),
            ))
            .child(quick);
    }
    body
}

/// `layoutRailProjects`: groups in group order with their open projects, then the open
/// projects no group holds.
pub fn layout<'a>(
    projects: &'a [Project],
    groups: &'a [Group],
) -> (Vec<(&'a Group, Vec<&'a Project>)>, Vec<&'a Project>) {
    let open = || projects.iter().filter(|p| p.is_archived != Some(true));
    let laid = groups
        .iter()
        .map(|g| {
            (
                g,
                g.project_ids
                    .iter()
                    .filter_map(|id| open().find(|p| p.id == *id))
                    .collect(),
            )
        })
        .collect();
    let ungrouped = open()
        .filter(|p| !groups.iter().any(|g| g.project_ids.contains(&p.id)))
        .collect();
    (laid, ungrouped)
}

/// The projects the lists draw a row (and a logo) for: every open project on the collapsed
/// rail; expanded, those outside a folded group, and the archived ones while the Archived
/// section is open.
pub(crate) fn drawn_projects(s: &State, collapsed: bool) -> Vec<&Project> {
    let store = &s.session.projects.store;
    let (groups, mut drawn) = layout(&store.projects, &store.groups);
    for (group, members) in groups {
        if collapsed || group.is_collapsed != Some(true) {
            drawn.extend(members);
        }
    }
    if !collapsed && s.rail.show_archived && s.session.status == Status::Live && store.is_loaded {
        drawn.extend(store.projects.iter().filter(|p| p.is_archived == Some(true)));
    }
    drawn
}

fn renaming<'a>(s: &'a State, target: &Paint) -> Option<&'a Rename> {
    s.rail.rename.as_ref().filter(|r| r.target == *target)
}

/// A group row (`RailGroupRow`): the folder in the group's colour (or the chevron when open),
/// the name, and a press that folds it.
fn group_row(s: &State, t: &'static Tokens, group: &Group, folded: bool) -> El {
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
    e.child(
        text(group.name.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(c.foreground)
            .single_line()
            .truncate()
            .min_w(0.0)
            .grow(1.0),
    )
    .on_press(move |s: &mut State| {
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
fn project_rows(ix: &RailIndex, t: &'static Tokens, project: &Project, collapsed: bool, still: bool) -> Vec<El> {
    let s = ix.s;
    let is_active = s.active_project().is_some_and(|a| a.id == project.id);
    // `useProjectChats`: scoped by the project's worktree pick.
    let folded = ix.project_chats(project);
    let chats: Vec<&Chat> = folded.iter().map(|c| &**c).collect();
    let hidden = s.layout.record.chats_hidden_by_project.get(&project.id) == Some(&true);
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
            let lead = if collapsed || chats.is_empty() {
                icon
            } else {
                chats_toggle(t, project, icon, !hidden, shown)
            };
            let status = crate::rail_live_view::row_status(ix, project, &chats, hidden);
            let marks = crate::rail_live_view::status_marks(t, project, &status);
            let row_label = crate::rail_live_view::project_label(project, is_active, status.crashed);
            let trailing = (!collapsed).then(|| row_actions(s, t, project, is_active, shown, marks));
            let pick = s.layout.record.worktree_pick_by_project.get(&project.id).map(String::as_str);
            let worktree = model::worktrees::active_worktree(project, pick).map(model::worktrees::worktree_label);
            let switch = project.id.clone();
            let focus_id = project.id.clone();
            let card_id = project.id.clone();
            let drag_id = project.id.clone();
            // A press on the open project's row also folds or unfolds its chats.
            let toggles = is_active && !chats.is_empty() && !collapsed;
            let mut project_row = shell::project_row(
                t,
                &project.name,
                lead,
                is_active,
                collapsed,
                trailing,
                worktree,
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
            project_row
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
    if hidden || chats.is_empty() {
        return out;
    }
    if collapsed {
        out.push(crate::rail_peek_view::collapsed_chats(ix, t, project, &chats, still));
        return out;
    }
    out.push(
        col()
            .key(format!("rail-chats-collapse-{}", project.id))
            .role("list")
            .label(format!("Chats in {}", project.name))
            .w_full()
            .gap(1.0)
            // The chat list's `pb-1` under its last row.
            .pb(4.0)
            .children(chat_list(ix, t, &project.id, chats, true, false))
            .transition(fold_transition(still)),
    );
    out
}

/// The fold's (open, close) seconds; None under Reduce Motion, where nothing moves.
pub(crate) fn fold_motion(still: bool) -> Option<(f32, f32)> {
    (!still).then_some((FOLD_OPEN, FOLD_CLOSE))
}

/// `RailChatCollapse`: the list fades in lifting 4 px over [`FOLD_OPEN`] and out over
/// [`FOLD_CLOSE`], its slot closing as it goes; no motion under Reduce Motion.
fn fold_transition(still: bool) -> Transition {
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

/// The icon box of a project with chats: the project icon at rest; hovered, the chevron that
/// folds or unfolds its chat list (right when folded, turned down when open). The chevron is
/// always in the tree, so keyboards and screen readers reach it.
fn chats_toggle(t: &'static Tokens, project: &Project, lead: El, open: bool, shown: bool) -> El {
    let rest = if shown { 1.0 } else { 0.0 };
    let c = &t.colors;
    let id = project.id.clone();
    let chevron = row()
        .key(format!("project-chats-toggle-{}", project.id))
        .role("button")
        .label(format!("{} chats in {}", if open { "Hide" } else { "Show" }, project.name))
        .expanded(open)
        .absolute(-2.0, -2.0)
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .hover(c.row_hover)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .group_opacity(rest, 1.0)
        .child(
            icon(glyph("ChevronRight"), 14.0)
                .color(c.muted_foreground)
                .key(format!("project-chats-chevron-{}", project.id))
                .icon_rotation(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        )
        .on_press(move |s: &mut State| s.toggle_project_chats(&id));
    row()
        .size(16.0, 16.0)
        .child(lead.group_opacity(1.0 - rest, 0.0))
        .child(chevron)
}

/// A 20 px icon action at the end of a project row.
/// It shows at `rest` and fully while the row's hover group is lit.
fn row_action(t: &'static Tokens, key: String, glyph_name: &str, label: String, rest: f32) -> El {
    let c = &t.colors;
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .size(20.0, 20.0)
        .shrink()
        .center()
        .radius(4.0)
        .hover(c.row_hover)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .group_opacity(rest, 1.0)
        .child(icon(glyph(glyph_name), 12.0).color(c.muted_foreground).a11y_hidden())
}

/// A project row's trailing actions (`ProjectItem`): "More actions" and "Project settings"
/// while hovered, the status marks (always shown), then the new-chat `+`, which the open
/// project keeps at rest. As in React, the hover actions sit over the name's end (`absolute
/// inset-y-0 right-0` on the name box) on a wash the name fades into, so nothing reflows and
/// the pointer's hover needs no commit: they hang from a zero-size anchor at the marks' left.
fn row_actions(s: &State, t: &'static Tokens, project: &Project, is_active: bool, shown: bool, marks: Option<El>) -> El {
    let (more_id, settings_id, chat_in) = (project.id.clone(), project.id.clone(), project.id.clone());
    let more_key = if menu_open_on(s, &project.id) {
        crate::rail::PROJECT_MENU_TRIGGER.to_owned()
    } else {
        format!("project-more-{}", project.id)
    };
    let rest = if shown { 1.0 } else { 0.0 };
    let wash = t.colors.rail_row_hover_solid;
    let hover_actions = row()
        .key(format!("project-row-actions-{}", project.id))
        .gap(4.0)
        .items_center()
        .pin(None, Some(0.0), Some(0.0), None)
        .pl(16.0)
        .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, wash.alpha(0.0)), (0.25, wash), (1.0, wash)])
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
    actions.child(
        row_action(
            t,
            format!("rail-new-chat-in-{}", project.id),
            "Plus",
            format!("New chat in {}", project.name),
            if is_active || shown { 1.0 } else { 0.0 },
        )
        .on_press(move |s: &mut State| s.open_new_chat(Some(&chat_in), None, "project-row")),
    )
}

/// `isRailChatRowShown`: a row shows when the list is opened past its first rows, it is one of
/// the first [`CHAT_LIMIT`], or it is the open chat.
pub(crate) fn row_shown(index: usize, pinned: Option<usize>, all: bool) -> bool {
    all || index < CHAT_LIMIT || Some(index) == pinned
}

/// How many chats "Show N more" names: those past the limit, less the open chat it already
/// shows (`RailShowMore`).
pub(crate) fn hidden_count(total: usize, pinned: Option<usize>) -> usize {
    let pinned_past = usize::from(pinned.is_some_and(|i| i >= CHAT_LIMIT));
    total.saturating_sub(CHAT_LIMIT + pinned_past)
}

/// One chat list (`RailChatGroup`): its shown rows, then "Show N more" / "Show less" when
/// some chats do not fit. `key` names the list in `shown_all`; `nested` lists sit under a
/// project row; `peek` draws the collapsed rail's chat peek, whose keys start `rail-peek-`.
pub(crate) fn chat_list(ix: &RailIndex, t: &'static Tokens, key: &str, chats: Vec<&Chat>, nested: bool, peek: bool) -> Vec<El> {
    let s = ix.s;
    let open = crate::view::active_chat_session(s);
    let pinned = open.as_deref().and_then(|id| chats.iter().position(|c| c.shows(id)));
    // The peek's list keeps its own "Show more", which goes with the peek (no `expandedKey`).
    let all = if peek { s.rail.peek.shown_all() || s.rail.drag.peek_shows_all() } else { s.rail.shown_all.contains(key) };
    let hidden = hidden_count(chats.len(), pinned);
    let mut out: Vec<El> = chats
        .iter()
        .enumerate()
        // A row being renamed stays, past the limit too (React's `keepShown`).
        .filter(|(i, chat)| row_shown(*i, pinned, all) || renaming(s, &Paint::Chat(chat.session_id.clone())).is_some())
        .map(|(i, chat)| chat_row(ix, t, chat, Some(i) == pinned, peek))
        .collect();
    if hidden > 0 || all {
        out.push(show_more(t, key, hidden, all, nested, peek));
    }
    out
}

/// `RailShowMore`: a 30 px row whose muted words sit on the title column.
fn show_more(t: &'static Tokens, key: &str, hidden: usize, all: bool, nested: bool, peek: bool) -> El {
    let c = &t.colors;
    let list = key.to_owned();
    let words = if all { "Show less".to_owned() } else { format!("Show {hidden} more") };
    row()
        .key(format!("rail-{}show-more-{key}", if peek { "peek-" } else { "" }))
        .role("button")
        .label(words.clone())
        .expanded(all)
        .w_full()
        .h(30.0)
        .pl(if nested { 34.0 } else { 56.0 })
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(words)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .single_line(),
        )
        .on_press(move |s: &mut State| {
            if peek {
                s.rail.peek.toggle_shown_all();
            } else if !s.rail.shown_all.remove(&list) {
                s.rail.shown_all.insert(list.clone());
            }
        })
}

/// A chat row (`RailProjectChatRow`): the agent glyph (or a multi-agent stack) on the label
/// column, the title, and the live trail (`ChatRowTrail`: running spinner, needs-you or
/// finished dot, else the age); hovered or focused, a "More actions" button takes the trail's
/// place. The tooltip and accessible name say the live state.
///
/// The pointer's hover is drawn, not stored (`hover_group`), as React's `group-hover/rail-chat`
/// is CSS: moving over the rail commits nothing, so the whole view is not built again for it.
/// Keyboard focus, an open menu, and in the peek the pointer on the chat's rail icon show the
/// actions from state.
fn chat_row(ix: &RailIndex, t: &'static Tokens, chat: &Chat, open: bool, peek: bool) -> El {
    let s = ix.s;
    let c = &t.colors;
    if let Some(r) = renaming(s, &Paint::Chat(chat.session_id.clone())) {
        return crate::rail_forms::chat_rename_field(t, &r.edit, chat.label());
    }
    let shown = (peek && s.rail.hovered_chat.as_deref() == Some(chat.session_id.as_str()))
        || s.rail.focused_chat.as_deref() == Some(chat.session_id.as_str())
        || s.rail.chat.as_deref() == Some(&chat.session_id);
    let (rest, trail_rest) = if shown { (1.0, 0.0) } else { (0.0, 1.0) };
    // The menu acts on this row as the list rendered it (folded or not).
    let (hover_id, focus_id, open_id, menu_row, more_row) = (chat.session_id.clone(), chat.session_id.clone(), chat.session_id.clone(), chat.clone(), chat.clone());
    // F2 renames the focused row (`isRenameKey`), for chats the menu offers Rename on.
    let rename_id = rail_menus::can_rename(chat).then(|| (chat.session_id.clone(), chat.label().to_owned()));
    let menu_open = s.overlays.is_open(crate::rail::CHAT_MENU)
        && s.rail.chat.as_deref() == Some(&chat.session_id);
    // The "More actions" button is always there for keyboards and screen readers; it shows,
    // in place of the age, while the row is hovered or its menu is open.
    let more = row()
        .key(if menu_open && s.rail.at.is_none() {
            "chat-menu-trigger"
        } else {
            "more"
        })
        .role("button")
        .label(format!("More actions for {}", chat.label()))
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .hover(c.row_hover)
        // Reachable by Tab like React's `<button>`; the row keeps its actions shown while it
        // or they have focus (`on_focus_within_change`). Only the glyph hides: Tab skips a
        // control whose own opacity is 0, as React's `opacity-0` button is not skipped.
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph("MoreHorizontal"), 14.0).color(c.muted_foreground))
        .on_press(move |s: &mut State| s.open_chat_dropdown(&more_row));
    let facts = crate::rail_live_view::chat_facts_in(ix, chat);
    // The stack's cutouts take the row's surface: the keycap, the hover wash, or the rail.
    // An open chat's cutouts take its keycap (`CUTOUT_CLASS`). The peek sits on the popover
    // (`RAIL_HOVER_PANEL_GROUND_CLASS`), so its ground and flattened wash are popover-based.
    let surface = |hovered: bool| match (peek, open, hovered) {
        (false, true, _) => c.rail_keycap_fill,
        (true, true, _) => c.keycap_fill,
        (false, false, true) => c.rail_row_hover_solid,
        (false, false, false) => c.rail_ground,
        (true, false, true) => peek_row_hover_solid(t),
        (true, false, false) => c.popover,
    };
    // The trail keeps its place and goes invisible (`RailChatTrailSlot`), and the actions sit
    // over its right end (`RailChatRowMore`, `right-3`). The same elements in both states keep
    // the focused "More actions" button's path, so focus stays on it. Over the title, the
    // pop-out sits on the hover wash, which the title's end fades into.
    // The fade sits on this container, under the row's group: a control with its own `hover`
    // is a hover group itself, so a glyph inside one would follow that control, not the row.
    // `group_opacity` leaves the controls' own opacity alone, so Tab still reaches them.
    let mut hover_actions =
        row().key("rail-chat-hover-actions").gap(4.0).items_center().pin(None, Some(-2.0), Some(0.0), None).group_opacity(rest, 1.0);
    if let Some(popout) = crate::thread_window::popout_button(t, &chat.session_id, chat.label()) {
        let wash = surface(true);
        hover_actions = hover_actions
            .pl(16.0)
            .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, wash.alpha(0.0)), (0.25, wash), (1.0, wash)])
            .child(popout);
    }
    let trailing = row()
        .key("rail-chat-actions")
        .gap(4.0)
        .items_center()
        .child(ui::shell::rail_chat_trail(t, facts.state, &facts.age).key("rail-chat-trail").group_opacity(trail_rest, 0.0))
        .child(hover_actions.child(more));
    // The open chat sits on the keycap (`RailChatRow` `open`): the Rail keycap on the Rail,
    // the plain one in the peek. In the peek, the chat whose rail icon the pointer is on takes
    // the hover fill too.
    let (keycap_fill, keycap_shadow) =
        if peek { (c.keycap_fill, &t.shadows.keycap_shadow) } else { (c.rail_keycap_fill, &t.shadows.rail_keycap_shadow) };
    let e = row()
        .fill(if open {
            keycap_fill
        } else if peek && shown {
            c.row_hover
        } else {
            rune::Color::TRANSPARENT
        })
        .key(format!("rail-{}chat-{}", if peek { "peek-" } else { "" }, chat.session_id))
        .role("button")
        .label(crate::rail_live_view::chat_label(chat, &facts))
        .w_full()
        .h(30.0)
        .pl(34.0)
        .pr(12.0)
        // The 14 px icon box and an 8 px gap keep the title on x 56.
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(if open { keycap_fill } else { c.row_hover })
        // Focusable, so Shift+F10 and the Menu key open its menu.
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover_group()
        .child(crate::rail_live_view::chat_icon_in(ix, t, chat, ui::shell::Cutout { rest: surface(shown), hovered: Some(surface(true)) }, 12.0, false))
        .child(
            // `fade-end` (`menus.md`): a long title fades over its last 24 px instead of
            // ending in "…", so two similar titles stay readable.
            text(chat.label().to_owned())
                .key("rail-chat-title")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.secondary_foreground)
                .single_line()
                .truncate_fade_width(2.0)
                .min_w(0.0)
                .grow(1.0),
        )
        .child(trailing);
    // The peek links its rows to the collapsed rail's icons through the stored hover.
    let e = if peek {
        e.on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            if on {
                s.rail.hovered_chat = Some(hover_id.clone());
            } else if s.rail.hovered_chat.as_deref() == Some(&hover_id) {
                s.rail.hovered_chat = None;
            }
        })
    } else {
        e
    };
    let e = e
        // React's row is `group/rail-chat` + `focus-within`: its "More actions" and pop-out
        // show while the row or one of them has keyboard focus, not only under the pointer.
        .on_focus_within_change(move |s: &mut State, within: bool, _tx: &mut Tx| {
            if within {
                s.rail.focused_chat = Some(focus_id.clone());
            } else if s.rail.focused_chat.as_deref() == Some(&focus_id) {
                s.rail.focused_chat = None;
            }
        })
        .on_key(move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| {
            let Some((id, shown)) = rename_id.as_ref() else { return false };
            if key.key != rune::Key::Function(2) || key.mods != rune::Mods::default() {
                return false;
            }
            s.start_chat_rename(id, shown, tx);
            true
        })
        .on_press(move |s: &mut State| {
            s.open_chat(&open_id);
            // A chat opened from the peek closes it.
            if peek {
                s.rail.peek.close();
            }
        })
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
            s.open_chat_menu(&menu_row, at)
        });
    let e = if open { ui::paint::shadows(e, keycap_shadow) } else { e };
    let e = crate::rail_drag::draggable(s, chat, peek, e);
    crate::rail_live_view::with_tooltip(e, chat, &facts)
}

/// The peek's `--rail-row-hover-solid` (`RAIL_HOVER_PANEL_GROUND_CLASS`): the row wash flattened
/// on the popover, mixed in OKLab like CSS `color-mix(in oklab, …)`.
fn peek_row_hover_solid(t: &Tokens) -> rune::Color {
    let (base, ink) = (t.colors.popover.to_oklab(), t.colors.foreground.to_oklab());
    let k = t.numbers.row_hover_strength;
    rune::Color::from_oklab(std::array::from_fn(|i| base[i] + (ink[i] - base[i]) * k))
}

#[cfg(test)]
#[path = "rail_view_tests.rs"]
mod tests;
