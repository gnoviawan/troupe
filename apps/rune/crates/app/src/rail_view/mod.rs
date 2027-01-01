//! The rail's body (`RailBody`, `ProjectSidebar`): navigation, the Projects section with its
//! groups, project rows and each project's chats, the Quick chats section, and the footer
//! actions. Rows open their context menus on a secondary press; the overlays themselves live in
//! `rail_menus`, `rail_forms`, `theme_picker` and `keys`.

use client::link::Status;
use model::projects::{Group, Project};
use rune::{El, col, el, row};
use theme::Tokens;
use ui::ThinBar as _;
use theme::icons as i;
use ui::shell;

use crate::rail::{Paint, Rename};
use crate::rail_live::RailIndex;
use crate::{State, keys, rail_menus, theme_picker};

mod chat_row;
mod project_row;

pub(crate) use chat_row::{chat_list, hidden_count, open_row, row_shown};
pub(crate) use project_row::fold_motion;
pub(crate) use project_row::fold_transition;
use project_row::{group_row, project_rows};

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
        let add = rail_menus::add_menu(s, t, layer, add);
        // With no project there is no list to filter, and no field (React draws it in the list).
        let filter = (!s.session.projects.store.projects.is_empty()).then(|| shell::rail_button(
            t,
            glyph("Search"),
            "Filter projects and chats",
            20.0,
            12.0,
            s.rail.filter.is_some(),
        )
        .key(crate::rail_filter::FILTER_TOGGLE)
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.toggle_rail_filter(tx)));
        let view = crate::rail_view_options::view_menu(s, t, layer);
        row().gap(2.0).items_center().children(filter).children(view).child(add)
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
        .children(crate::crew::code_rail_section(s, t, collapsed, false))
        .child(cached);
    if !collapsed {
        body = body.children(crate::ssh_view::rail_section(s, t, still));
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
    let body = body
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .on_layout_tx(crate::rail_project_drag::watch_rail);
    let footer = if collapsed {
        // The column keeps the expanded row's order, top to bottom (React's `RailFooter` uses
        // `flex-col-reverse`): collapsing the rail moves no icon to the other end of the list.
        col()
            .w_full()
            .items_center()
            .gap(6.0)
            .pb(10.0)
            .children(footer_items)
    } else {
        row()
            .w_full()
            .pl(14.0)
            .pr(4.0)
            .gap(6.0)
            .pb(10.0)
            .children(footer_items)
            .child(collapse_sections(s, t))
    };
    col()
        .w_full()
        .h_full()
        .child(crate::crew::code_rail_header(s, t, collapsed, toggle, lights, layer))
        // The rail scrolls with no bar, open or collapsed.
        .child(body.key("rail-scroll").no_bar())
        .child(footer)
}

/// The footer's Collapse all at its right end, centred under the section headers' `+` buttons.
/// The space after it gives way first, so the 180 px minimum rail holds all five buttons. The
/// collapsed rail has none: it shows every section.
fn collapse_sections(s: &State, t: &'static Tokens) -> El {
    let folded = s.all_rail_sections_folded();
    let filtering = s.rail.filter.is_some();
    let label = if folded { "Show sections again" } else { "Collapse all sections" };
    let button = shell::rail_button(t, glyph("ChevronsDownUp"), label, 28.0, 14.0, folded)
        .key("rail-collapse-sections")
        .disabled(filtering)
        .opacity(if filtering { 0.4 } else { 1.0 })
        .on_press(|s: &mut State| s.toggle_all_rail_sections());
    // `rail_button` draws pressed as the hover wash, which cannot say "folded" under a pointer.
    let keycap = t.colors.rail_keycap_fill;
    let button = if folded {
        ui::paint::shadows(button.fill(keycap).hover(keycap), &t.shadows.rail_keycap_shadow)
    } else {
        button
    };
    row().grow(1.0).min_w(0.0).child(el().grow(1.0)).child(button).child(el().w(12.0).shrink().min_w(0.0))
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
fn lists<'a>(s: &'a State, t: &'static Tokens, collapsed: bool, still: bool, add: Option<El>) -> El {
    #[cfg(test)]
    LIST_BUILDS.with(|n| n.set(n.get() + 1));
    // The rows below note themselves as they are drawn (`rail_keys`).
    s.rail.rows.clear();
    s.rail.drag.clear_drawn();
    let ix = &RailIndex::new(s);
    let mut projects = col()
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0)
        .role("list")
        .label("Projects");
    let (groups, ungrouped) = layout(&s.session.projects.store.projects, &s.session.projects.store.groups);
    // The inline filter (expanded rail only) and the view's Show only: the projects they keep,
    // by id (both must keep a chat).
    let view = s.rail_view();
    let text_hits = if collapsed { None } else { crate::rail_filter::hits(ix) };
    let hits = crate::rail_view_options::combine_hits(text_hits, crate::rail_view_options::show_hits(ix, view.show));
    let kept = |project: &Project| hits.as_ref().is_none_or(|h| h.contains_key(&project.id));
    let hit = |project: &Project| hits.as_ref().and_then(|h| h.get(&project.id));
    // A project sort other than Manual orders each group's projects and the ungrouped ones
    // (groups keep their manual order).
    let activity = crate::rail_view_options::project_activity(s);
    let sort = |members: Vec<&'a Project>| crate::rail_view_options::sort_projects(members, view.project_sort, &activity);
    let groups: Vec<_> = groups
        .into_iter()
        .map(|(group, members)| (group, sort(members.into_iter().filter(|p| kept(p)).collect::<Vec<_>>())))
        .filter(|(_, members)| hits.is_none() || !members.is_empty())
        .collect();
    let ungrouped: Vec<_> = sort(ungrouped.into_iter().filter(|p| kept(p)).collect());
    // While the pointer is on the lists, activity does not move a project from under it.
    let (groups, ungrouped) = held_projects(s, groups, ungrouped, view.project_sort);
    // Show only filters the Quick chats too; it says nothing matched only when nothing did
    // anywhere (no project's chat, no quick chat), under the Projects header.
    let quick_hits = crate::rail_view_options::quick_show_hits(ix, view.show);
    let show_empty = view.show != model::sidebar_layout::view_options::Show::All
        && hits.as_ref().is_some_and(std::collections::BTreeMap::is_empty)
        && quick_hits.as_ref().is_none_or(Vec::is_empty);
    let quick_kept = |id: &str| quick_hits.as_ref().is_none_or(|kept| kept.iter().any(|k| k == id));
    let drag_preview = crate::rail_project_drag::preview_ids(s);
    // Collapsed, the groups sit 1 px apart on the icon column (`grouped-projects-container`).
    let mut grouped = col()
        .key("rail-section-groups-list")
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(if collapsed { 1.0 } else { 4.0 })
        .role("list")
        .label("Groups")
        .transition(fold_transition(still));
    let has_groups = !s.session.projects.store.groups.is_empty();
    let groups_empty = groups.is_empty();
    // With more than one computer, the shown computer's groups go in its own
    // section, as a parked computer's projects do, so folding it hides them and
    // switching computers does not move them. New folder group stays in the
    // Projects `+` menu.
    let groups_in_section = has_groups && !s.rail_has_groups_section();
    // Section folds (`rail_sections`): a folded section's rows are not drawn, so Up and Down
    // skip them. The collapsed rail and the filter hold every section open.
    let projects_open = s.rail_section_open(crate::rail_sections::PROJECTS, collapsed);
    let groups_open = if groups_in_section { projects_open } else { s.rail_section_open(crate::rail_sections::GROUPS, collapsed) };
    let group_count = groups.len();
    let group_members: Vec<&Project> = groups.iter().flat_map(|(_, members)| members.iter().copied()).collect();
    let ungrouped_count = ungrouped.len();
    let ungrouped_members: Vec<&Project> = ungrouped.clone();
    for (group, members) in groups.into_iter().filter(|_| groups_open) {
        // A group the filter keeps shows its projects, whatever its saved fold.
        let folded = group.is_collapsed == Some(true) && hits.is_none();
        if collapsed {
            // `RailGroupIconRow` in its group's block: an open group's row and projects share
            // the faint block (`-mx-1 px-1 pb-1` in the list's 8 px inset, so x 4 to 52), a
            // folded group is its row alone. The rows inside keep the rail's icon column.
            let mut rows = col()
                .w(shell::COLLAPSED_RAIL)
                .ml(-4.0)
                .gap(1.0)
                .child(group_row(s, t, group, folded, hits.is_some(), true))
                .children(
                    crate::rail_project_drag::hinted(s, &format!("group:{}", group.id)).then(|| crate::rail_view_options::reorder_hint(t)),
                );
            if !folded {
                for project in members {
                    rows = rows.child(crate::rail_project_drag::project_frame(
                        s,
                        t,
                        &project.id,
                        project_rows(ix, t, project, true, still, hit(project)),
                        &drag_preview,
                    ));
                }
            }
            let mut block = col()
                .key(format!("rail-group-block-{}", group.id))
                .w(shell::COLLAPSED_RAIL - 8.0)
                .ml(4.0)
                .radius(10.0);
            if !folded {
                block = block.pb(4.0).fill(t.colors.row_hover);
            }
            grouped = grouped.child(crate::rail_project_drag::group_frame(s, &group.id, block.child(rows), &drag_preview));
            continue;
        }
        // An open group sits on a faint block that spans its member rows.
        let mut block = col()
            .key(format!("rail-group-block-{}", group.id))
            .w_full()
            .mx(-4.0)
            .px(4.0)
            .gap(1.0)
            // Concentric with the 8 px rows inside its 4 px inset.
            .radius(12.0)
            .child(group_row(s, t, group, folded, hits.is_some(), false))
            .children(
                crate::rail_project_drag::hinted(s, &format!("group:{}", group.id)).then(|| crate::rail_view_options::reorder_hint(t)),
            );
        if !folded {
            block = block.pb(4.0).fill(t.colors.row_hover);
            for project in members {
                block = block.child(crate::rail_project_drag::project_frame(
                        s,
                        t,
                        &project.id,
                        project_rows(ix, t, project, false, still, hit(project)),
                        &drag_preview,
                    ));
            }
        }
        grouped = grouped.child(crate::rail_project_drag::group_frame(s, &group.id, block, &drag_preview));
    }
    for project in ungrouped.into_iter().filter(|_| projects_open) {
        projects = projects.child(crate::rail_project_drag::project_frame(
                s,
                t,
                &project.id,
                project_rows(ix, t, project, collapsed, still, hit(project)),
                &drag_preview,
            ));
    }
    // The Archived section is its own disclosure, shown with the Projects section folded too.
    let archived_tail = (!collapsed && hits.is_none()).then(|| crate::rail_archive::projects_tail(s, t));
    let archived_tail = if projects_open {
        projects = projects.children(archived_tail);
        None
    } else {
        archived_tail.map(|tail| col().w_full().px(8.0).child(tail))
    };

    let mut body = col().w_full();
    if collapsed {
        // Every section header becomes `RailSectionDivider`, whose 12 px top pad stands in for
        // 12 of the 22 px over the expanded header, so the project rows keep their y. With no
        // group the sidebar draws the Projects header over the list's 2 px top pad; with groups
        // the list draws the Groups and Projects headers under it, the Projects one 4 px down
        // (`mt-1`), and the groups between them (`ProjectList`).
        let divider = |section: &str| shell::section_divider(t).key(format!("rail-section-{section}"));
        body = body.child(el().h(10.0));
        if has_groups && !groups_in_section {
            if hits.is_none() || !groups_empty {
                body = body.child(el().h(2.0)).child(divider(crate::rail_sections::GROUPS)).child(grouped);
            } else {
                body = body.child(el().h(2.0));
            }
            body = body
                .child(el().h(4.0))
                .child(divider(crate::rail_sections::PROJECTS))
                .child(crate::rail_hosts_view::sections(s, t, projects, true));
        } else {
            let shown_rows = if groups_in_section { col().w_full().gap(1.0).child(grouped).child(projects) } else { projects };
            body = body
                .child(divider(crate::rail_sections::PROJECTS))
                .child(el().h(2.0))
                .child(crate::rail_hosts_view::sections(s, t, shown_rows, true));
        }
        // `QuickChatsGroup`: its header a divider and its chats as icons; with no chat (the
        // collapsed rail has no `+`), nothing.
        let quick: Vec<&model::chats::Chat> = s.session.chats.quick().filter(|c| quick_kept(&c.session_id)).collect();
        if !quick.is_empty() {
            body = body
                .child(divider(crate::rail_sections::QUICK_CHATS))
                .child(crate::rail_peek_view::collapsed_quick_chats(ix, t, QUICK_LIST, &quick, still));
        }
    } else {
        body = body.child(el().h(22.0));
        if let Some(edit) = s.rail.filter.as_ref().filter(|_| !s.session.projects.store.projects.is_empty()) {
            let matches = hits.as_ref().filter(|_| view.show == model::sidebar_layout::view_options::Show::All).map(std::collections::BTreeMap::len);
            body = body.child(crate::rail_filter::field(t, edit, matches));
        }
        let quick_open = s.rail_section_open(crate::rail_sections::QUICK_CHATS, collapsed);
        let quick = quick_open.then(|| {
            col()
                .key("rail-section-quick-chats-list")
                .w_full()
                .px(8.0)
                .gap(1.0)
                .role("list")
                .label("Quick chats")
                .transition(fold_transition(still))
                .children(chat_list(
                    ix,
                    t,
                    QUICK_LIST,
                    s.session.chats.quick().filter(|c| quick_kept(&c.session_id)).map(crate::rail_arrange::ListRow::Chat).collect(),
                    false,
                    false,
                    true,
                    false,
                ))
        });
        let (grouped, shown_rows) = if groups_in_section {
            (None, col().w_full().gap(4.0).child(grouped).child(projects))
        } else {
            (Some(grouped), projects)
        };
        if let Some(grouped) = grouped.filter(|_| has_groups && (hits.is_none() || !groups_empty)) {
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
            let header = crate::rail_sections::header(
                t,
                crate::rail_sections::GROUPS,
                "Groups",
                groups_open,
                group_count,
                || crate::rail_sections::project_marks(ix, &group_members),
                Some(new_group),
            );
            body = body
                .child(header)
                .child(el().h(2.0))
                .children(groups_open.then_some(grouped))
                .child(el().h(14.0));
        }
        // With the groups inside it, the Projects section counts and marks them too.
        let (projects_count, projects_members) = if groups_in_section {
            (ungrouped_count + group_count, group_members.iter().chain(&ungrouped_members).copied().collect())
        } else {
            (ungrouped_count, ungrouped_members)
        };
        let projects_header = crate::rail_sections::header(
            t,
            crate::rail_sections::PROJECTS,
            "Projects",
            projects_open,
            projects_count,
            || crate::rail_sections::project_marks(ix, &projects_members),
            add,
        );
        let quick_chats: Vec<&str> = s.session.chats.quick().map(|chat| chat.session_id.as_str()).filter(|id| quick_kept(id)).collect();
        let quick_header = crate::rail_sections::header(
            t,
            crate::rail_sections::QUICK_CHATS,
            "Quick chats",
            quick_open,
            quick_chats.len(),
            || crate::rail_sections::chat_marks(ix, quick_chats.iter().copied()),
            Some(
                shell::rail_button(t, &i::PLUS, "New quick chat", 20.0, 12.0, false)
                    .key("rail-new-quick-chat")
                    .on_press(|s: &mut State| s.open_new_quick_chat("quick-chats-header")),
            ),
        );
        let shown = projects_open.then(|| {
            crate::rail_hosts_view::sections(s, t, shown_rows, false)
                .key("rail-section-projects-list")
                .transition(fold_transition(still))
        });
        body = body
            .child(projects_header)
            .child(el().h(2.0))
            .children(show_empty.then(|| crate::rail_view_options::empty_state(t, view.show)))
            .children(shown)
            .children(archived_tail)
            .child(el().h(12.0))
            .child(quick_header)
            .children(quick);
    }
    body.on_hover_change_any(|on: bool, tx: &mut rune::Tx| {
        // Nothing drawn changes on entering or leaving: the hold's end re-sorts on its tick.
        crate::rail_view_options::pointer_hover(on);
        tx.live_only();
    })
}

/// The projects in the order they drew last while the order is held (`useHeldOrder` over the
/// whole list), each group's and the ungrouped ones apart. Under Manual nothing reorders by
/// activity, so nothing is held.
#[allow(clippy::type_complexity)]
fn held_projects<'a>(
    s: &State,
    groups: Vec<(&'a Group, Vec<&'a Project>)>,
    ungrouped: Vec<&'a Project>,
    sort: model::sidebar_layout::view_options::ProjectSort,
) -> (Vec<(&'a Group, Vec<&'a Project>)>, Vec<&'a Project>) {
    let ids: Vec<String> = groups.iter().flat_map(|(_, m)| m.iter()).chain(&ungrouped).map(|p| p.id.clone()).collect();
    let held = s.held_order("projects", ids);
    if sort == model::sidebar_layout::view_options::ProjectSort::Manual {
        return (groups, ungrouped);
    }
    let at = |p: &&Project| held.iter().position(|id| *id == p.id).unwrap_or(usize::MAX);
    let order = |mut list: Vec<&'a Project>| {
        list.sort_by_key(at);
        list
    };
    (groups.into_iter().map(|(g, m)| (g, order(m))).collect(), order(ungrouped))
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

/// The projects the lists draw a row (and a logo) for: the open projects outside a folded
/// group, on either density (the collapsed rail draws its groups too), and on the expanded rail
/// the archived ones while the Archived section is open.
pub(crate) fn drawn_projects(s: &State, collapsed: bool) -> Vec<&Project> {
    let store = &s.session.projects.store;
    let (groups, mut drawn) = layout(&store.projects, &store.groups);
    for (group, members) in groups {
        if group.is_collapsed != Some(true) {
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

/// The chat whose rename field is open, if any: its row stays listed under a folded folder.
pub(crate) fn renaming_chat(s: &State) -> Option<&str> {
    match s.rail.rename.as_ref().map(|r| &r.target) {
        Some(Paint::Chat(id)) => Some(id.as_str()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod collapsed_tests;
