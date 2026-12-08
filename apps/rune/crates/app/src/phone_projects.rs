//! The phone's project sheet (`ProjectSwitcherDrawer`, bottom side): every host project, the
//! archived ones greyed out and not pickable, with "No projects available. Add one to get
//! started." when there are none, and Add project pinned under the list.

use rune::{El, el, icon, row, text};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::phone::{PROJECTS, glyph, sheet, stack};
use crate::{DRAWER, State, rail};

/// One project row: the switch button, then the gear on the current project and Set as host
/// default on the others that can be one.
fn project_row(s: &State, t: &'static Tokens, project: &model::projects::Project, current: bool) -> El {
    let c = &t.colors;
    let default = project.is_default == Some(true);
    let archived = project.is_archived == Some(true);
    let mut line = row()
        .key(format!("sheet-project-{}", project.id))
        .role("button")
        .label(project.name.clone())
        .grow(1.0)
        .min_w(0.0)
        .min_h(TOUCH)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .radius(10.0)
        .child(crate::project_icons::view(s, t, project, 16.0))
        .child(
            text(project.name.clone())
                .font(sans(16.0, 400.0, 24.0))
                .color(if archived { c.disabled_foreground } else { c.foreground })
                .grow(1.0)
                .truncate(),
        );
    if default {
        line = line
            .child(icon(glyph("Home"), 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text("Default").font(sans(16.0, 400.0, 24.0)).color(c.muted_foreground));
    }
    if current {
        line = line.fill(c.muted).child(text("Current").font(sans(16.0, 400.0, 24.0)).color(c.muted_foreground));
    }
    if archived {
        line = line.disabled(true);
    } else {
        let id = project.id.clone();
        line = line.on_press(move |s: &mut State| {
            s.close(PROJECTS);
            s.select_project(&id);
        });
    }
    let mut actions = row().gap(4.0).items_center();
    // Project settings act on the active project only, so the gear sits on its row.
    if current {
        let target = project.id.clone();
        actions = actions.child(
            mobile::icon_button(t, glyph("Settings"), &format!("\"{}\" project settings", project.name)).on_press(move |s: &mut State| {
                s.close(PROJECTS);
                s.open_project_settings(Some(&target), None);
            }),
        );
    }
    // Set as host default: hidden on the default, an archived project and a project with no
    // folder (the host would refuse it).
    if !default && !archived && project.path.as_deref().is_some_and(|p| !p.is_empty()) {
        let target = project.id.clone();
        let busy = s.sync.defaulting.is_some();
        let setting = s.sync.defaulting.as_deref() == Some(project.id.as_str());
        let mut button = mobile::icon_button(t, glyph("Home"), &format!("Set \"{}\" as host default", project.name));
        if setting {
            button = button.disabled(true).description("Setting as host default…");
        } else if busy {
            button = button.disabled(true).opacity(0.5);
        } else {
            button = button.on_press(move |s: &mut State| s.set_default_project(&target));
        }
        actions = actions.child(button);
    }
    row().w_full().gap(4.0).items_center().child(line).child(actions)
}

pub fn projects_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let c = &t.colors;
    let active = s.active_project().map(|p| p.id.as_str());
    let projects = &s.projects.store.projects;
    let list = if projects.is_empty() {
        text(model::phone_shell::NO_PROJECTS)
            .key("sheet-projects-empty")
            .font(sans(15.0, 400.0, 22.0))
            .color(c.muted_foreground)
            .wrap()
            .px(12.0)
            .py(16.0)
    } else {
        let rows = projects.iter().map(|p| project_row(s, t, p, active == Some(p.id.as_str()))).collect();
        stack(rows, 2.0)
    };
    sheet(PROJECTS, "Projects".to_owned(), s)
        .child(list)
        .child(el().w_full().h(0.5).fill(c.border).my(4.0))
        .child(mobile::sheet_row(t, glyph("Plus"), "Add project", false).key("sheet-add-project").on_press(|s: &mut State| {
            s.close(PROJECTS);
            s.close(DRAWER);
            s.overlays.open(rail::NEW_PROJECT);
        }))
        .build(t, window, layer);
}
