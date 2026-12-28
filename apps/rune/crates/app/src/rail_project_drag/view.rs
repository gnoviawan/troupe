use rune::{Anim, Color, El, Shadow, col};
use theme::Tokens;

use super::{
    GROUP_GAP, PROJECT_GAP, SHADOW_ALPHA, ProjectDrag, Subject, container_ids, visible_projects,
    watch_group, watch_project,
};
use crate::State;

/// Row orders used by the drag preview, built once for a frame rather than once per row.
#[derive(Default)]
pub(crate) struct PreviewIds {
    flat: Vec<String>,
    container: Vec<String>,
    groups: Vec<String>,
}

/// Collect the one ordering a held drag previews. Expanded project drags preview only inside
/// their target container, and only when it is the container the row started in: React's
/// per-container `Reorder.Group`s never push target-container rows aside for a cross-list drag.
pub(crate) fn preview_ids(s: &State) -> PreviewIds {
    let Some(drag) = s.rail.project_drag.as_ref().filter(|drag| drag.held()) else {
        return PreviewIds::default();
    };
    match &drag.subject {
        Subject::Project { group, .. } => {
            let projects = &s.session.projects.store.projects;
            let groups = &s.session.projects.store.groups;
            if drag.collapsed {
                PreviewIds {
                    flat: visible_projects(projects, groups).into_iter().map(|p| p.id).collect(),
                    ..PreviewIds::default()
                }
            } else if drag.target_group.as_deref() == group.as_deref() {
                PreviewIds {
                    container: container_ids(drag.target_group.as_deref(), projects, groups),
                    ..PreviewIds::default()
                }
            } else {
                PreviewIds::default()
            }
        }
        Subject::Group { .. } => PreviewIds {
            groups: s.session.projects.store.groups.iter().map(|g| g.id.clone()).collect(),
            ..PreviewIds::default()
        },
    }
}

fn shift_preview(
    ids: &[String],
    dragged: &str,
    id: &str,
    target: usize,
    amount: f32,
) -> f32 {
    let Some(source) = ids.iter().position(|mine| mine == dragged) else {
        return 0.0;
    };
    let Some(row) = ids.iter().position(|mine| mine == id) else {
        return 0.0;
    };
    if row == source {
        return 0.0;
    }
    if target > source && row > source && row < target {
        -amount
    } else if target < source && row >= target && row < source {
        amount
    } else {
        0.0
    }
}

pub(super) fn project_offset(s: &State, preview: &PreviewIds, id: &str) -> f32 {
    let Some(drag) = s.rail.project_drag.as_ref().filter(|drag| drag.held()) else {
        return 0.0;
    };
    let Subject::Project { id: dragged, group } = &drag.subject else {
        return 0.0;
    };
    if dragged == id {
        return drag.point[1] - drag.press[1];
    }
    if !drag.collapsed && drag.target_group.as_deref() != group.as_deref() {
        return 0.0;
    }
    let (ids, target) = if drag.collapsed {
        (&preview.flat, drag.target_visual)
    } else {
        (&preview.container, drag.target_index)
    };
    let amount = s
        .rail
        .project_drag_geometry
        .projects
        .get(dragged)
        .map_or(31.0, |rect| rect[3])
        + PROJECT_GAP;
    shift_preview(ids, dragged, id, target, amount)
}

fn group_offset(s: &State, preview: &PreviewIds, id: &str) -> f32 {
    let Some(drag) = s.rail.project_drag.as_ref().filter(|drag| drag.held()) else {
        return 0.0;
    };
    let Subject::Group { id: dragged } = &drag.subject else {
        return 0.0;
    };
    if dragged == id {
        return drag.point[1] - drag.press[1];
    }
    let amount = s
        .rail
        .project_drag_geometry
        .groups
        .get(dragged)
        .map_or(33.0, |rect| rect[3])
        + GROUP_GAP;
    shift_preview(&preview.groups, dragged, id, drag.target_visual, amount)
}

fn shadow(y: f32, blur: f32, spread: f32, alpha: f32) -> Shadow {
    Shadow {
        y,
        blur,
        spread,
        color: Color::BLACK.alpha(alpha),
        ..Shadow::default()
    }
}

/// Wrap a project row and its chats in the unit Reorder.Item drags. The wrapper owns the
/// lift (opaque background, scale 1.02, Tailwind shadow-md) and the follow-the-pointer offset;
/// nested chat rows keep their own presses and never start this drag because the gesture handler
/// lives on the project row itself.
pub(crate) fn project_frame(
    s: &State,
    t: &'static Tokens,
    project: &str,
    children: Vec<El>,
    preview: &PreviewIds,
) -> El {
    let drag = s.rail.project_drag.as_ref();
    let dragged = drag.is_some_and(|drag| drag.subject.is_project(project));
    let lifted = drag.is_some_and(|drag| drag.subject.is_project(project) && drag.lifted_on(project));
    let held = dragged && drag.is_some_and(ProjectDrag::held);
    let shadow_alpha = if lifted { SHADOW_ALPHA } else { 0.0 };
    let watch_id = project.to_owned();
    let mut frame = col()
        .key(format!("rail-project-drag-{project}"))
        .w_full()
        .gap(1.0)
        .radius(8.0)
        .fill(if lifted { t.colors.sidebar_background } else { Color::TRANSPARENT })
        .scale(if lifted && !s.rail.drag.still.get() { 1.02 } else { 1.0 })
        .box_shadow(shadow(4.0, 6.0, -1.0, shadow_alpha))
        .box_shadow(shadow(2.0, 4.0, -2.0, shadow_alpha))
        .offset(0.0, project_offset(s, preview, project))
        .children(children)
        .children(hinted(s, project).then(|| crate::rail_view_options::reorder_hint(t)))
        .on_layout_tx(move |s: &mut State, rect, tx| watch_project(s, &watch_id, rect, tx));
    if held {
        frame = frame.offset_motion(Anim::INSTANT);
    }
    if lifted {
        frame = frame.raise();
    }
    frame
}

/// Attach group-block measurement and the reorder preview to the existing group block.
/// Whether the row `id` (a project id, or `group:<id>`) shows the refused drag's hint.
pub(crate) fn hinted(s: &State, id: &str) -> bool {
    s.rail.hold.hint.as_ref().is_some_and(|(hinted, _)| hinted == id)
}

pub(crate) fn group_frame(s: &State, group: &str, block: El, preview: &PreviewIds) -> El {
    let drag = s.rail.project_drag.as_ref();
    let held = drag.is_some_and(|drag| drag.subject.is_group(group) && drag.held());
    let watch_id = group.to_owned();
    let mut block = block
        .offset(0.0, group_offset(s, preview, group))
        .on_layout_tx(move |s: &mut State, rect, tx| watch_group(s, &watch_id, rect, tx));
    if held {
        block = block.offset_motion(Anim::INSTANT).raise();
    }
    block
}
