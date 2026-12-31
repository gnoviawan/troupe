//! The rail's archived-projects section (`archived-project-item.tsx` and the archived part of
//! `project-list.tsx`) and its empty-project guidance. Active project rows stay in `rail_view`;
//! this file owns only the rows and copy specific to the archived/empty states.

use client::link::Status;
use model::projects::Project;
use model::shell_layout;
use rune::{El, PointerPress, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::shell;
use ui::type_::{LABEL_SECTION, TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};

use crate::State;

fn scene_project(id: &str, name: &str, archived: bool) -> Project {
    Project {
        id: id.into(),
        name: name.into(),
        color: "blue".into(),
        path: Some(format!("/w/{name}")),
        is_active: Some(id == "alpha"),
        is_default: Some(id == "alpha"),
        is_archived: Some(archived),
        client: Default::default(),
    }
}

fn scene_shell(s: &mut State, projects: Vec<Project>) {
    s.session.status = Status::Live;
    s.layout.status = shell_layout::Status::Ready;
    s.session.projects.store.projects = projects;
    s.session.projects.store.active_project_id = "alpha".into();
    s.session.projects.store.is_loaded = true;
}

/// `--scene rail-archived`: two active projects and one archived project, with the section open.
pub fn archived_scene(s: &mut State) {
    scene_shell(
        s,
        vec![
            scene_project("alpha", "alpha", false),
            scene_project("beta", "beta", false),
            scene_project("old", "old", true),
        ],
    );
    s.rail.show_archived = true;
}

/// `--scene rail-empty`: the first-run guidance in an empty project rail.
pub fn empty_scene(s: &mut State) {
    scene_shell(s, Vec::new());
    s.session.projects.store.active_project_id.clear();
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&i::X)
}

/// `project-list.tsx`'s empty state, inside the Projects scroll rather than the workspace's
/// empty main area.
pub fn empty_projects(t: &'static Tokens) -> El {
    let c = &t.colors;
    col()
        .key("rail-empty-projects")
        .w_full()
        .padding(24.0)
        .items_center()
        .opacity(0.6)
        .child(
            text("No projects yet")
                .font(TEXT_SM)
                .color(c.muted_foreground),
        )
        .child(el().h(4.0))
        .child(
            text("Create your first project to get started")
                .font(TEXT_XS)
                .color(c.muted_foreground),
        )
}

/// What belongs after the active project rows: the empty guidance when the registry has no
/// projects at all, otherwise the archived section when it has archived rows.
pub fn projects_tail(s: &State, t: &'static Tokens) -> El {
    if s.session.status != Status::Live || !s.session.projects.store.is_loaded {
        return el();
    }
    if s.session.projects.store.projects.is_empty() {
        return empty_projects(t);
    }
    let archived = s
        .session.projects
        .store
        .projects
        .iter()
        .filter(|p| p.is_archived == Some(true))
        .collect();
    section(s, t, archived)
}

/// The collapsible Archived section. It is not on the collapsed rail, as in React.
pub fn section(s: &State, t: &'static Tokens, archived: Vec<&Project>) -> El {
    if archived.is_empty() {
        return el();
    }
    let c = &t.colors;
    let count = archived.len();
    let open = s.rail.show_archived;
    let chevron = if open { "ChevronDown" } else { "ChevronRight" };
    let toggle = row()
        .key("rail-archived-toggle")
        .role("button")
        .label(format!("Archived projects ({count})"))
        .expanded(open)
        .w_full()
        .h(32.0)
        .pl(4.0)
        .pr(6.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            row()
                .w(16.0)
                .h(16.0)
                .center()
                .a11y_hidden()
                .child(icon(glyph(chevron), 12.0).color(c.muted_foreground).opacity(0.7)),
        )
        .child(
            text(format!("Archived ({count})"))
                .font(LABEL_SECTION)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .single_line(),
        )
        .on_press(|s: &mut State| s.rail.show_archived = !s.rail.show_archived);
    let mut out = col()
        .key("rail-archived-section")
        .w_full()
        .mt(8.0)
        .gap(2.0)
        .child(toggle);
    if open {
        for project in archived {
            out = out.child(archived_row(s, t, project));
        }
    }
    out
}

/// One archived project row: dimmed until its hover group, with the colour dot and archive
/// mark React shows, but without the live status marks tracked separately in #2300.
fn archived_row(s: &State, t: &'static Tokens, project: &Project) -> El {
    let c = &t.colors;
    let (id, menu_id) = (project.id.clone(), project.id.clone());
    let content = row()
        .grow(1.0)
        .h_full()
        .gap(6.0)
        .items_center()
        .group_opacity(0.6, 1.0)
        .child(el().size(16.0, 16.0).shrink().a11y_hidden())
        .child(crate::project_icons::view(s, t, project, 16.0))
        .child(
            el()
                .size(8.0, 8.0)
                .shrink()
                .radius(4.0)
                .fill(shell::project_color(t, &project.color))
                .a11y_hidden(),
        )
        .child(
            text(project.name.clone())
                .font(TEXT_XS_MEDIUM)
                .color(ui::shell::row_ink(t, false))
                .group_color(ui::shell::row_ink(t, true))
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(icon(glyph("Archive"), 12.0).color(c.muted_foreground).shrink().a11y_hidden());
    row()
        .key(format!("archived-project-item-{}", project.id))
        .role("button")
        .label(format!("Archived project: {}", project.name))
        .w_full()
        .h(32.0)
        .pl(4.0)
        .pr(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(content)
        .on_press(move |s: &mut State| s.select_project(&id))
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut rune::Tx| {
            s.open_project_menu(&menu_id, at)
        })
}
