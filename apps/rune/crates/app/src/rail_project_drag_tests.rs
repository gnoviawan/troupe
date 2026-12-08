use client::ws::Command;
use rune::Runtime;
use serde_json::{Value, json};

use super::*;
use crate::State;
use crate::tests::{connected, projects_frame, read_reply, runtime_at, runtime_with};
use client::ws::Output;
use troupe_protocol::ws::WsRequestType;

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

/// `loaded`, with a `Work` group (`g-1`) holding alpha and beta in the project prefs.
fn grouped() -> Runtime<State> {
    let mut s = connected();
    for call in [1, 2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(3, json!({
        "projects": {},
        "groups": [{ "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": false }],
        "order": ["p-a", "p-b", "p-c"]
    })));
    s.apply(projects_frame());
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "How does the web client decide", "lastActivityAt": 0.0 });
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([chat]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

/// `loaded` with the rail collapsed to its narrow density.
fn collapsed() -> Runtime<State> {
    let mut s = connected();
    s.apply(read_reply(1, json!({ "version": 3, "railExpanded": false, "sidePanelVisible": true, "sidePanelWidth": 420 })));
    for call in 2..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

/// `grouped`, with the rail collapsed to its narrow density.
fn grouped_collapsed() -> Runtime<State> {
    grouped_collapsed_with_fold(false)
}

/// `grouped_collapsed`, with Work itself folded. The narrow rail still flattens and draws its
/// rows, while expanding the rail hides them inside the folded group.
fn grouped_collapsed_folded() -> Runtime<State> {
    grouped_collapsed_with_fold(true)
}

fn grouped_collapsed_with_fold(folded: bool) -> Runtime<State> {
    let mut s = connected();
    s.apply(read_reply(1, json!({ "version": 3, "railExpanded": false, "sidePanelVisible": true, "sidePanelWidth": 420 })));
    for call in [2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(3, json!({
        "projects": {},
        "groups": [{ "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": folded }],
        "order": ["p-a", "p-b", "p-c"]
    })));
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

fn order(rt: &Runtime<State>) -> Vec<&str> {
    rt.state
        .projects
        .store
        .projects
        .iter()
        .map(|p| p.id.as_str())
        .collect()
}

fn prefs_writes(rt: &Runtime<State>) -> Vec<Value> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind, payload, .. }
                if *kind == WsRequestType::StoreWrite
                    && payload["key"]
                        .as_str()
                        .is_some_and(|k| k.ends_with("/project-prefs")) =>
            {
                Some(payload.clone())
            }
            _ => None,
        })
        .collect()
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    rt.find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// Press `from`, move to `to` in steps with frames between them, run `during` before the release.
fn drag(
    rt: &mut Runtime<State>,
    from: (f32, f32),
    to: (f32, f32),
    during: impl FnOnce(&Runtime<State>),
) {
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        rt.frame(0.016);
    }
    during(rt);
    rt.pointer_up(to.0, to.1);
    rt.frame(0.016);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.016);
    }
}

/// Finish the held gesture without asking the framework to route the release through a row
/// tree the density toggle rebuilt: in the headless runtime that release is not reliably
/// delivered to the original row's drag handler. This regression exercises the rail's own
/// target and commit path instead: `update_target`, then `finish_drag`.
fn release_drag_at(rt: &mut Runtime<State>, project: &str, point: (f32, f32)) {
    if let Some(drag) = rt.state.rail.project_drag.as_mut() {
        drag.point = [point.0, point.1];
    }
    update_target(&mut rt.state);
    let mut tx = rune::Tx::default();
    finish_drag(
        &mut rt.state,
        &Start::Project(project.to_owned()),
        false,
        &mut tx,
    );
}

#[test]
fn a_subthreshold_release_clicks_the_project_without_persisting() {
    let mut rt = desktop();
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-a")
    );
    let from = center(&rt, "project-item-p-b");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 1.0);
    rt.frame(0.032);
    rt.pointer_up(from.0, from.1 + 1.0);
    rt.frame(0.048);
    rt.frame(0.064);
    assert!(
        rt.state.rail.project_drag.is_none(),
        "no drag survives a click"
    );
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-b"),
        "a press inside the threshold is the row's click"
    );
    assert!(prefs_writes(&rt).is_empty(), "a click writes nothing");
}

fn move_click_slop(rt: &mut Runtime<State>, dx: f32, dy: f32) -> bool {
    let from = center(rt, "project-item-p-b");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0 + dx, from.1 + dy);
    rt.frame(0.032);
    let moving = rt
        .state
        .rail
        .project_drag
        .as_ref()
        .is_some_and(|d| d.moving);
    rt.pointer_up(from.0 + dx, from.1 + dy);
    rt.frame(0.048);
    rt.frame(0.064);
    moving
}

#[test]
fn a_vertical_move_inside_click_slop_clicks_instead_of_dragging() {
    let mut rt = desktop();
    let moving = move_click_slop(&mut rt, 0.0, 3.5);
    assert!(!moving, "3.5 vertical points stays the row's click");
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-b")
    );
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"], "no reorder");
    assert!(prefs_writes(&rt).is_empty(), "no prefs write");
}

#[test]
fn a_diagonal_move_inside_click_slop_clicks_instead_of_dragging() {
    let mut rt = desktop();
    let moving = move_click_slop(&mut rt, 2.5, 2.5);
    assert!(
        !moving,
        "the 3 px straight-line threshold must not engage inside click slop"
    );
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-b")
    );
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"], "no reorder");
    assert!(prefs_writes(&rt).is_empty(), "no prefs write");
}

#[test]
fn a_move_past_click_slop_drags_instead_of_clicking() {
    let mut rt = desktop();
    let moving = move_click_slop(&mut rt, 0.0, 5.0);
    assert!(moving, "five vertical points engages the drag");
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-a"),
        "the click is suppressed"
    );
    assert_eq!(
        order(&rt),
        ["p-a", "p-b", "p-c"],
        "the small drop changes no order"
    );
    assert!(prefs_writes(&rt).is_empty(), "a no-op drop writes nothing");
}

#[test]
fn dragging_a_project_down_reorders_and_persists() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    let to = (from.0, beta.1 + 12.0);
    drag(&mut rt, from, to, |rt| {
        let drag = rt
            .state
            .rail
            .project_drag
            .as_ref()
            .expect("the drag is in flight");
        assert!(drag.moving, "the pointer crossed the threshold");
    });
    assert_eq!(
        order(&rt),
        ["p-b", "p-a", "p-c"],
        "alpha dropped below beta"
    );
    let writes = prefs_writes(&rt);
    assert_eq!(writes.len(), 1, "one project-prefs write");
    assert_eq!(
        writes[0]["value"]["data"]["order"],
        json!(["p-b", "p-a", "p-c"])
    );
}

#[test]
fn dragging_a_project_up_reorders_and_persists() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-c");
    let alpha = center(&rt, "project-item-p-a");
    let to = (from.0, alpha.1 - 10.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(order(&rt), ["p-c", "p-a", "p-b"]);
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn a_release_without_a_order_change_writes_nothing() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-b");
    let to = (from.0, from.1 + 5.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"]);
    assert!(prefs_writes(&rt).is_empty(), "a no-op drop is not a write");
}

#[test]
fn a_release_outside_the_rail_restores_without_persisting() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(
            from.0 + (1100.0 - from.0) * k,
            from.1 + (beta.1 + 12.0 - from.1) * k,
        );
        rt.frame(0.016);
    }
    rt.pointer_up(1100.0, beta.1 + 12.0);
    settle(&mut rt);
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"], "the order is untouched");
    assert!(
        prefs_writes(&rt).is_empty(),
        "a cancelled drop never writes"
    );
}

#[test]
fn the_lift_drops_after_the_snap_back_settles() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    drag(&mut rt, from, (from.0, beta.1 + 12.0), |_| {});
    rt.frame(0.1);
    let Some(Lift::Settling {
        settle_at,
        fallback_at,
    }) = rt.state.rail.project_drag.as_ref().map(|d| d.lift)
    else {
        panic!("the lift stays up for the snap-back");
    };
    assert!(
        settle_at < fallback_at,
        "the snap-back estimate beats the fallback"
    );
    // `Runtime::new` wires no spec poll, so drive the timer the poll drives in the app.
    let (changed, wake) = tick(&mut rt.state, settle_at - 0.01);
    assert!(
        !changed && wake.is_some(),
        "the lift holds until the snap-back is due"
    );
    let (changed, wake) = tick(&mut rt.state, settle_at + 0.01);
    assert!(
        changed && wake.is_none(),
        "the settle timer clears the lift"
    );
    assert!(rt.state.rail.project_drag.is_none());
}

#[test]
fn the_fallback_clears_a_lift_whose_row_is_gone() {
    let mut rt = desktop();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    drag(&mut rt, from, (from.0, beta.1 + 12.0), |_| {});
    rt.frame(0.1);
    let Some(Lift::Settling { fallback_at, .. }) =
        rt.state.rail.project_drag.as_ref().map(|d| d.lift)
    else {
        panic!("settling");
    };
    // The row leaves the tree mid-settle (its project was removed elsewhere): only the
    // React-compatible 1.2 s fallback may clear the lift.
    rt.state.projects.store.projects.retain(|p| p.id != "p-a");
    let (changed, wake) = tick(&mut rt.state, fallback_at - 0.5);
    assert!(
        !changed && wake == Some(fallback_at),
        "a missing row waits for the fallback"
    );
    let (changed, _) = tick(&mut rt.state, fallback_at + 0.01);
    assert!(changed);
    assert!(rt.state.rail.project_drag.is_none());
}

#[test]
fn a_project_dragged_into_a_group_joins_it_and_persists() {
    let mut rt = grouped();
    assert!(crate::tests::present(&rt, "rail-group-g-1"));
    let from = center(&rt, "project-item-p-c");
    let beta = center(&rt, "project-item-p-b");
    let to = (beta.0, beta.1 + 4.0);
    drag(&mut rt, from, to, |_| {});
    let group = &rt.state.projects.store.groups[0];
    assert_eq!(
        group.project_ids,
        ["p-a", "p-b", "p-c"],
        "gamma joins the group at the end"
    );
    assert_eq!(
        rt.state
            .projects
            .store
            .projects
            .iter()
            .filter(|p| !group.project_ids.contains(&p.id))
            .count(),
        0
    );
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn reordering_within_a_group_commits_the_group_order() {
    let mut rt = grouped();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    let to = (from.0, beta.1 + 8.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-b", "p-a"]
    );
    assert_eq!(
        order(&rt),
        ["p-a", "p-b", "p-c"],
        "the registry order is untouched"
    );
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn a_project_dragged_out_of_a_group_lands_in_the_root() {
    let mut rt = grouped();
    let from = center(&rt, "project-item-p-a");
    let gamma = center(&rt, "project-item-p-c");
    let to = (gamma.0, gamma.1 + 8.0);
    drag(&mut rt, from, to, |_| {});
    let group = &rt.state.projects.store.groups[0];
    assert_eq!(group.project_ids, ["p-b"], "alpha left the group");
    assert_eq!(
        order(&rt),
        ["p-c", "p-a", "p-b"],
        "the root order leads, grouped beta keeps its place after"
    );
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn a_drag_in_the_collapsed_rail_reorders_and_persists() {
    let mut rt = collapsed();
    let from = center(&rt, "project-item-p-a");
    let gamma = center(&rt, "project-item-p-c");
    let to = (from.0, gamma.1 + 8.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(order(&rt), ["p-b", "p-c", "p-a"]);
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn a_small_downward_drag_on_a_collapsed_groups_last_row_stays_in_it() {
    let mut rt = grouped_collapsed();
    let (x, y) = center(&rt, "project-item-p-b");
    let from = (x, y + 10.0);
    let to = (x, y + 15.0);
    drag(&mut rt, from, to, |rt| {
        assert!(
            rt.state
                .rail
                .project_drag
                .as_ref()
                .is_some_and(|d| d.moving),
            "five points engages the drag"
        );
    });
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b"],
        "beta never leaves Work"
    );
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"]);
    assert!(
        prefs_writes(&rt).is_empty(),
        "a no-op drop inside the same group writes nothing"
    );
}

#[test]
fn a_collapsed_root_project_appends_to_the_end_of_a_group() {
    let mut rt = grouped_collapsed();
    let from = center(&rt, "project-item-p-c");
    let beta = center(&rt, "project-item-p-b");
    let to = (beta.0, beta.1 + 8.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b", "p-c"],
        "gamma appends to Work"
    );
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn removing_a_group_mid_drag_drops_its_rect_and_the_drop_still_commits() {
    let mut rt = grouped();
    let from = center(&rt, "project-item-p-c");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 5.0);
    rt.frame(0.032);
    assert!(
        rt.state
            .rail
            .project_drag
            .as_ref()
            .is_some_and(|d| d.moving),
        "the drag is in flight"
    );
    assert!(
        rt.state
            .rail
            .project_drag_geometry
            .groups
            .contains_key("g-1"),
        "the expanded group reported its rect"
    );

    rt.state
        .projects_step(ProjectEvent::RemoveGroup("g-1".to_owned(), false));
    rt.frame(0.048);
    rt.frame(0.064);
    assert!(
        rt.state.projects.store.groups.is_empty(),
        "the group is gone"
    );

    let alpha = center(&rt, "project-item-p-a");
    let to = (alpha.0, alpha.1 - 5.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(0.080);
    rt.pointer_up(to.0, to.1);
    rt.frame(0.096);
    settle(&mut rt);
    assert_eq!(
        order(&rt),
        ["p-c", "p-a", "p-b"],
        "gamma drops at the root rows that moved up"
    );
    assert_eq!(
        prefs_writes(&rt).len(),
        1,
        "the valid root drop is not silently rejected"
    );
}

#[test]
fn a_density_change_mid_drag_drops_expanded_group_rects() {
    let mut rt = grouped();
    let stale = rt
        .state
        .rail
        .project_drag_geometry
        .groups
        .get("g-1")
        .copied()
        .expect("the group rect was measured");
    let from = center(&rt, "project-item-p-c");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 5.0);
    rt.frame(0.032);
    assert!(
        rt.state
            .rail
            .project_drag
            .as_ref()
            .is_some_and(|d| d.moving),
        "the drag is in flight"
    );

    rt.state.layout.record.rail_expanded = false;
    rt.frame(0.048);
    rt.frame(0.064);
    let at = (stale[0] + stale[2] / 2.0, stale[1] + stale[3].min(45.0));
    rt.pointer_move(at.0, at.1);
    rt.frame(0.080);

    assert!(
        rt.state.rail.project_drag.is_none(),
        "the density change cancels the gesture"
    );
    assert!(
        rt.state.rail.project_drag_geometry.groups.is_empty(),
        "undrawn group rects are forgotten"
    );
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b"],
        "the stale rect cannot re-home the root project"
    );
    assert!(
        prefs_writes(&rt).is_empty(),
        "dropping a lone root project in place writes nothing"
    );
}

#[test]
fn an_expanded_grouped_drag_cancelled_by_collapsing_writes_nothing() {
    let mut rt = grouped();
    let from = center(&rt, "project-item-p-a");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 5.0);
    rt.frame(0.032);
    assert!(
        rt.state
            .rail
            .project_drag
            .as_ref()
            .is_some_and(|d| d.moving),
        "the drag is in flight"
    );

    rt.state.layout.record.rail_expanded = false;
    // In the collapsed rail beta draws at y 278 under the still-lifted alpha row.
    release_drag_at(&mut rt, "p-a", (28.0, 278.0));
    settle(&mut rt);

    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b"],
        "alpha stays in Work"
    );
    assert_eq!(
        order(&rt),
        ["p-a", "p-b", "p-c"],
        "the registry order is unchanged"
    );
    assert!(
        prefs_writes(&rt).is_empty(),
        "a density-cancelled drop writes nothing"
    );
}

#[test]
fn a_collapsed_grouped_drag_cancelled_by_expanding_writes_nothing() {
    let mut rt = grouped_collapsed_folded();
    let from = center(&rt, "project-item-p-a");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 5.0);
    rt.frame(0.032);
    assert!(
        rt.state
            .rail
            .project_drag
            .as_ref()
            .is_some_and(|d| d.moving),
        "the drag is in flight"
    );
    assert!(
        rt.state
            .rail
            .project_drag_geometry
            .projects
            .contains_key("p-a"),
        "the flat row was measured"
    );

    rt.state.layout.record.rail_expanded = true;
    // In the expanded rail gamma draws at y 318 below folded Work.
    release_drag_at(&mut rt, "p-a", (28.0, 318.0));
    settle(&mut rt);

    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b"],
        "alpha stays in folded Work"
    );
    assert_eq!(
        order(&rt),
        ["p-a", "p-b", "p-c"],
        "the registry order is unchanged"
    );
    assert!(
        prefs_writes(&rt).is_empty(),
        "a density-cancelled drop writes nothing"
    );
    assert!(
        !rt.state
            .rail
            .project_drag_geometry
            .projects
            .contains_key("p-a"),
        "the folded group's undrawn row rect is forgotten"
    );
}

#[test]
fn a_density_changed_release_without_an_intervening_move_writes_nothing() {
    let mut rt = grouped();
    let from = center(&rt, "project-item-p-a");
    let gamma = center(&rt, "project-item-p-c");
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(from.0, from.1 + 5.0);
    rt.frame(0.032);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(
            from.0 + (gamma.0 - from.0) * k,
            from.1 + (gamma.1 + 8.0 - from.1) * k,
        );
        rt.frame(0.016);
    }
    let drag = rt
        .state
        .rail
        .project_drag
        .as_ref()
        .expect("the drag is in flight");
    assert!(drag.moving);
    assert_eq!(
        drag.target_group, None,
        "the stale target is the ungrouped root"
    );

    rt.state.layout.record.rail_expanded = false;
    // No move or tick intervenes: the release itself must notice the density change.
    let mut tx = rune::Tx::default();
    finish_drag(
        &mut rt.state,
        &Start::Project("p-a".to_owned()),
        false,
        &mut tx,
    );
    settle(&mut rt);

    assert!(
        rt.state.rail.project_drag.is_none(),
        "the density change cancels the gesture"
    );
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b"],
        "alpha stays in Work"
    );
    assert_eq!(
        order(&rt),
        ["p-a", "p-b", "p-c"],
        "the registry order is unchanged"
    );
    assert!(
        prefs_writes(&rt).is_empty(),
        "a density-cancelled drop writes nothing"
    );
}

#[test]
fn a_drag_started_on_a_chat_row_never_reorders_projects() {
    let mut rt = desktop();
    let from = center(&rt, "rail-chat-chat-1");
    let beta = center(&rt, "project-item-p-b");
    let to = (from.0, beta.1 + 30.0);
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        rt.frame(0.016);
    }
    rt.pointer_up(to.0, to.1);
    settle(&mut rt);
    assert_eq!(order(&rt), ["p-a", "p-b", "p-c"]);
    assert!(prefs_writes(&rt).is_empty());
}

/// `loaded`, with two groups.
fn two_groups() -> Runtime<State> {
    let mut s = connected();
    for call in [1, 2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(
        3,
        json!({
            "projects": {},
            "groups": [
                { "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": false },
                { "id": "g-2", "name": "Play", "projectIds": [], "isCollapsed": false }
            ],
            "order": ["p-a", "p-b", "p-c"]
        }),
    ));
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

/// `loaded`, collapsed, with gamma in a second group.
fn two_groups_collapsed() -> Runtime<State> {
    let mut s = connected();
    s.apply(read_reply(1, json!({ "version": 3, "railExpanded": false, "sidePanelVisible": true, "sidePanelWidth": 420 })));
    for call in [2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(
        3,
        json!({
            "projects": {},
            "groups": [
                { "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": false },
                { "id": "g-2", "name": "Play", "projectIds": ["p-c"], "isCollapsed": false }
            ],
            "order": ["p-a", "p-b", "p-c"]
        }),
    ));
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

#[test]
fn a_collapsed_project_appends_across_groups() {
    let mut rt = two_groups_collapsed();
    let from = center(&rt, "project-item-p-c");
    let beta = center(&rt, "project-item-p-b");
    let to = (beta.0, beta.1 + 8.0);
    drag(&mut rt, from, to, |_| {});
    assert_eq!(
        rt.state.projects.store.groups[0].project_ids,
        ["p-a", "p-b", "p-c"],
        "gamma appends to Work"
    );
    assert!(
        rt.state.projects.store.groups[1].project_ids.is_empty(),
        "gamma leaves Play"
    );
    assert_eq!(prefs_writes(&rt).len(), 1);
}

/// `loaded`, expanded, with alpha and beta in Work and gamma in Play.
fn two_groups_with_projects() -> Runtime<State> {
    let mut s = connected();
    for call in [1, 2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(
        3,
        json!({
            "projects": {},
            "groups": [
                { "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": false },
                { "id": "g-2", "name": "Play", "projectIds": ["p-c"], "isCollapsed": false }
            ],
            "order": ["p-a", "p-b", "p-c"]
        }),
    ));
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

#[test]
fn an_expanded_cross_group_drag_does_not_push_target_rows() {
    let mut rt = two_groups_with_projects();
    let from = center(&rt, "project-item-p-a");
    let gamma = center(&rt, "project-item-p-c");
    let to = (gamma.0, gamma.1 + 8.0);
    drag(&mut rt, from, to, |rt| {
        let drag = rt
            .state
            .rail
            .project_drag
            .as_ref()
            .expect("the drag is in flight");
        assert_eq!(
            drag.target_group.as_deref(),
            Some("g-2"),
            "the pointer is over Play"
        );
        let preview = preview_ids(&rt.state);
        assert_eq!(
            super::view::project_offset(&rt.state, &preview, "p-c"),
            0.0,
            "React's per-container reorder lists do not displace the target group on a cross-list drag"
        );
    });
}

#[test]
fn an_expanded_same_group_drag_still_previews_that_container() {
    let mut rt = two_groups_with_projects();
    let from = center(&rt, "project-item-p-a");
    let beta = center(&rt, "project-item-p-b");
    let to = (from.0, beta.1 + 8.0);
    drag(&mut rt, from, to, |rt| {
        let preview = preview_ids(&rt.state);
        assert!(
            super::view::project_offset(&rt.state, &preview, "p-b") < 0.0,
            "beta moves up to open alpha's target slot in Work"
        );
        assert_eq!(
            super::view::project_offset(&rt.state, &preview, "p-c"),
            0.0,
            "Play's rows are outside the reordering container"
        );
    });
}

#[test]
fn groups_reorder_by_their_headers() {
    let mut rt = two_groups();
    let from = center(&rt, "rail-group-g-2");
    let first = center(&rt, "rail-group-g-1");
    let to = (from.0, first.1 - 8.0);
    drag(&mut rt, from, to, |_| {});
    let ids: Vec<&str> = rt
        .state
        .projects
        .store
        .groups
        .iter()
        .map(|g| g.id.as_str())
        .collect();
    assert_eq!(ids, ["g-2", "g-1"], "Play moves above Work");
    assert_eq!(prefs_writes(&rt).len(), 1);
}

#[test]
fn archived_entries_survive_a_group_reorder() {
    // `merge_visible_order` keeps entries the rail never draws (archived or not yet arrived).
    let original = vec![
        "p-x".to_string(),
        "p-a".to_string(),
        "p-archived".to_string(),
        "p-b".to_string(),
    ];
    let visible = vec!["p-a".to_string(), "p-b".to_string()];
    let reordered = vec!["p-b".to_string(), "p-a".to_string()];
    assert_eq!(
        merge_visible_order(&original, &visible, &reordered),
        vec![
            "p-x".to_string(),
            "p-b".to_string(),
            "p-archived".to_string(),
            "p-a".to_string()
        ]
    );
}

#[test]
fn reinsert_adjusts_the_index_for_the_removed_row() {
    let order = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    assert_eq!(
        reinsert_order(&order, "a", 2),
        vec!["b".to_string(), "a".to_string(), "c".to_string()]
    );
    assert_eq!(
        reinsert_order(&order, "c", 0),
        vec!["c".to_string(), "a".to_string(), "b".to_string()]
    );
    assert_eq!(reinsert_order(&order, "b", 1), order);
}
