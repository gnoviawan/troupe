use client::ws::Output;
use model::rail_peek::{OPEN_DELAY, Target};
use model::workspace::{self as store, Direction, Event as WorkspaceEvent, PaneNode, Position};
use rune::{Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer_accounts_tests::calls;
use crate::tests::{present, runtime_with, tap};

/// The seeded desktop: alpha open with `chat-1` and `chat-2` on the rail, beta's `chat-b`, and
/// one quick chat, with an editor tab in the one pane so the launcher is out of the way.
fn desktop() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    let chats = json!([
        { "sessionId": "chat-1", "projectId": "p-a", "title": "First", "lastActivityAt": 3.0 },
        { "sessionId": "chat-2", "projectId": "p-a", "title": "Second", "lastActivityAt": 2.0 },
        { "sessionId": "chat-b", "projectId": "p-b", "title": "Beta chat", "lastActivityAt": 1.0 },
        { "sessionId": "chat-q", "projectId": "__unassigned__", "kind": "quick", "title": "Quick one", "lastActivityAt": 0.0 }
    ]);
    s.apply(Output::Reply { call: 6, result: Ok(Some(chats)) });
    // Alpha's records (calls 8 and 9): none saved, so a fresh tree shows.
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    s.session.workspace.step(WorkspaceEvent::AddEditorTab("/w/alpha/a.md".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

fn first_pane(rt: &Runtime<State>) -> String {
    store::leaves(rt.state.session.workspace.root())[0].id.clone()
}

/// Press the element keyed `from`, move to `to` in steps with a frame between each, run
/// `before_release`, then release there.
fn drag(rt: &mut Runtime<State>, from: &str, to: (f32, f32), before_release: impl FnOnce(&mut Runtime<State>)) {
    let (x, y) = rt.find(from).unwrap_or_else(|| panic!("no element keyed {from}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(x + (to.0 - x) * k, y + (to.1 - y) * k);
        rt.frame(0.016);
    }
    before_release(rt);
    rt.pointer_up(to.0, to.1);
    settle(rt);
}

/// The point at fractions `(fx, fy)` of the element keyed `key`.
fn at(rt: &Runtime<State>, key: &str, fx: f32, fy: f32) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w * fx, y + h * fy)
}

fn chat_pane(rt: &Runtime<State>, session: &str) -> Option<String> {
    store::find_pane_containing_tab(rt.state.session.workspace.root(), &format!("chat-{session}")).map(|l| l.id.clone())
}

fn split_of(rt: &Runtime<State>) -> Option<(Direction, Vec<String>)> {
    match rt.state.session.workspace.root() {
        PaneNode::Split(split) => Some((
            split.direction,
            split.children.iter().map(|c| store::leaves(c)[0].id.clone()).collect(),
        )),
        PaneNode::Leaf(_) => None,
    }
}

#[test]
fn a_rail_chat_dropped_on_each_pane_edge_splits_that_side_and_lights_the_zone() {
    for (fx, fy, position, direction, chat_first) in [
        (0.1, 0.5, Position::Left, Direction::Horizontal, true),
        (0.9, 0.5, Position::Right, Direction::Horizontal, false),
        (0.5, 0.1, Position::Top, Direction::Vertical, true),
        (0.5, 0.9, Position::Bottom, Direction::Vertical, false),
    ] {
        let mut rt = desktop();
        let pane = first_pane(&rt);
        let to = at(&rt, &format!("pane-content-{pane}"), fx, fy);
        let zone = format!("drop-zone-{pane}");
        drag(&mut rt, "rail-chat-chat-1", to, |rt| {
            let target = rt.state.session.workspace.chat_drag.as_ref().and_then(|d| d.target.clone());
            assert_eq!(target, Some(ui::workspace::DropTarget::Zone { pane: pane.clone(), position }), "{position:?}");
            assert!(present(rt, &zone), "{position:?}: the zone lights up under the pointer");
        });
        assert!(rt.state.session.workspace.chat_drag.is_none(), "the drag ends with the release");
        assert!(!present(&rt, &format!("drop-zones-{pane}")), "the zones leave with the drag");
        let (dir, children) = split_of(&rt).unwrap_or_else(|| panic!("{position:?}: a split"));
        assert_eq!(dir, direction, "{position:?}");
        let chat = chat_pane(&rt, "chat-1").expect("the chat has a tab");
        assert_eq!(children[usize::from(!chat_first)], chat, "{position:?}: the chat's pane is on that side");
        assert_eq!(rt.state.session.workspace.tree().active_pane_id, chat, "{position:?}: the new pane is focused");
        // The pane tree the device saves holds the split.
        let record = serde_json::to_value(rt.state.session.workspace.record().expect("a record")).unwrap();
        assert_eq!(record["paneLayout"]["type"], json!("split"), "{position:?}");
    }
}

#[test]
fn the_centre_or_a_tab_bar_opens_the_chat_in_that_pane_without_a_split() {
    let mut rt = desktop();
    let pane = first_pane(&rt);
    let to = at(&rt, &format!("pane-content-{pane}"), 0.5, 0.5);
    drag(&mut rt, "rail-chat-chat-1", to, |_| {});
    assert!(split_of(&rt).is_none(), "no split");
    assert_eq!(chat_pane(&rt, "chat-1"), Some(pane.clone()));

    let to = at(&rt, &format!("tab-bar-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-chat-chat-2", to, |rt| {
        let target = rt.state.session.workspace.chat_drag.as_ref().and_then(|d| d.target.clone());
        assert!(matches!(target, Some(ui::workspace::DropTarget::Bar { .. })), "over the tab bar");
    });
    assert!(split_of(&rt).is_none(), "a tab bar drop never splits");
    assert_eq!(chat_pane(&rt, "chat-2"), Some(pane));
}

#[test]
fn an_open_chat_moves_from_its_own_pane_and_a_sole_tab_cannot_split_off_its_pane() {
    let mut rt = desktop();
    let pane = first_pane(&rt);
    // chat-1 split off to the right: it is that pane's only tab.
    let right = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-chat-chat-1", right, |_| {});
    let source = chat_pane(&rt, "chat-1").expect("open");
    assert_ne!(source, pane);
    let before = rt.state.session.workspace.root().clone();
    // Its own pane's edge: the only tab cannot split off itself.
    let edge = at(&rt, &format!("pane-content-{source}"), 0.5, 0.9);
    drag(&mut rt, "rail-chat-chat-1", edge, |_| {});
    assert_eq!(rt.state.session.workspace.root(), &before, "nothing moved");
    // The first pane's centre: the tab moves there (no duplicate) and its emptied pane goes.
    let centre = at(&rt, &format!("pane-content-{pane}"), 0.5, 0.5);
    drag(&mut rt, "rail-chat-chat-1", centre, |_| {});
    assert_eq!(chat_pane(&rt, "chat-1"), Some(pane));
    let tabs = store::leaves(rt.state.session.workspace.root()).iter().flat_map(|l| l.tabs.iter()).filter(|t| t.id() == "chat-chat-1").count();
    assert_eq!(tabs, 1, "one tab for the chat");
    assert!(split_of(&rt).is_none(), "the emptied pane collapsed");
}

#[test]
fn escape_a_drop_outside_the_panes_or_a_fullscreen_pane_places_nothing_and_opens_nothing() {
    let mut rt = desktop();
    let pane = first_pane(&rt);
    let before = rt.state.session.workspace.root().clone();
    let to = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-chat-chat-1", to, |rt| {
        rt.physical_input(PhysicalInput::Key { key: PhysicalKeyCode::Escape, mods: Mods::default(), pressed: true, repeat: false, text: None, consumed_mods: Mods::default() });
        rt.frame(0.016);
        assert!(rt.state.session.workspace.chat_drag.is_none(), "Escape ends the drag");
    });
    assert_eq!(rt.state.session.workspace.root(), &before, "Escape places nothing");
    assert_eq!(chat_pane(&rt, "chat-1"), None, "and the press opens nothing");

    // Released back over the rail: no target, and the press that dragged is no click.
    let (x, y) = rt.find("rail-chat-chat-1").unwrap();
    drag(&mut rt, "rail-chat-chat-1", (x, y + 60.0), |rt| {
        assert!(rt.state.session.workspace.dragged_chat() == Some("chat-1"), "past the slop it drags");
    });
    assert_eq!(rt.state.session.workspace.root(), &before);
    assert_eq!(chat_pane(&rt, "chat-1"), None, "a drag is not a click");

    // A fullscreen pane takes no zone drop (a second pane first: one pane never goes fullscreen).
    let right = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-chat-chat-2", right, |_| {});
    rt.update_if(|s, _| {
        s.session.workspace.toggle_fullscreen(&first_pane_of(s));
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.session.workspace.tree().fullscreen_pane_id.as_deref(), Some(pane.as_str()));
    let fullscreen = rt.state.session.workspace.root().clone();
    let to = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-chat-chat-1", to, |rt| {
        assert!(!present(rt, &format!("drop-zones-{pane}")), "no overlay on a fullscreen pane");
    });
    assert_eq!(rt.state.session.workspace.root(), &fullscreen, "nothing placed");
    assert_eq!(chat_pane(&rt, "chat-1"), None);

    // A plain press still opens the chat.
    tap(&mut rt, "rail-chat-chat-1");
    assert!(chat_pane(&rt, "chat-1").is_some(), "a click opens the chat");
}

fn first_pane_of(s: &State) -> String {
    store::leaves(s.session.workspace.root())[0].id.clone()
}

#[test]
fn only_the_open_projects_rows_drag() {
    let mut rt = desktop();
    let pane = first_pane(&rt);
    let to = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    let before = rt.state.session.workspace.root().clone();
    for key in ["rail-chat-chat-b", "rail-chat-chat-q"] {
        assert!(rt.find(key).is_some(), "{key} is on the rail");
        drag(&mut rt, key, to, |rt| {
            assert!(rt.state.session.workspace.chat_drag.is_none(), "{key}: no drag");
            assert!(!present(rt, &format!("drop-zones-{pane}")), "{key}: no zones");
        });
        assert_eq!(rt.state.session.workspace.root(), &before, "{key}");
    }
}

#[test]
fn a_placement_rejects_chats_of_no_or_another_project_and_a_gone_pane_opens_in_place() {
    let mut rt = desktop();
    let before = rt.state.session.workspace.root().clone();
    let pane = first_pane(&rt);
    rt.state.ssh.model.workspace_open = true;
    rt.update_if(|s, _| {
        s.open_chat_placed("chat-q", &first_pane_of(s), Position::Right, "pane-dnd");
        s.open_chat_placed("chat-b", &first_pane_of(s), Position::Right, "pane-dnd");
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.session.workspace.root(), &before, "neither opens");
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|t| t == "A chat with no project cannot open in a pane."), "{toasts:?}");
    assert!(toasts.iter().any(|t| t == "That chat belongs to another project."), "{toasts:?}");
    assert!(rt.state.ssh.model.workspace_open, "what is turned down leaves the SSH workspace open");

    rt.update_if(|s, _| {
        s.open_chat_placed("chat-1", "gone", Position::Left, "pane-dnd");
        true
    });
    settle(&mut rt);
    assert_eq!(chat_pane(&rt, "chat-1"), Some(pane), "a gone target pane opens the chat in place");
    assert!(!rt.state.ssh.model.workspace_open, "and what opens is on screen");
    assert!(split_of(&rt).is_none());
}

#[test]
fn a_stopped_chat_placed_in_a_pane_reopens_from_its_history() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        let chat = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        chat.status = model::acp::types::SessionStatus::Closed;
        s.open_chat_placed("chat-1", &first_pane_of(s), Position::Center, "pane-dnd");
        true
    });
    assert!(rt.state.session.chat.acp.history_opening("chat-1"), "as a press on its row does");
}

#[test]
fn a_placement_before_the_workspace_record_loads_changes_nothing() {
    let mut s = crate::tests::showing_alpha();
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "First", "lastActivityAt": 0.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat]))) });
    assert!(!s.workspace_settled(), "alpha's workspace record has not arrived");
    let before = s.session.workspace.root().clone();
    let pane = first_pane_of(&s);
    s.open_chat_placed("chat-1", &pane, Position::Right, "pane-dnd");
    s.open_chat_in_split("chat-1");
    assert_eq!(s.session.workspace.root(), &before, "the placeholder tree is untouched");
    assert!(s.toasts.visible().is_empty(), "not another project's chat: no toast");
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    assert!(s.workspace_settled());
    assert!(store::find_pane_containing_tab(s.session.workspace.root(), "chat-chat-1").is_none(), "nothing was placed");
    s.open_chat_placed("chat-1", &first_pane_of(&s), Position::Center, "pane-dnd");
    assert!(store::find_pane_containing_tab(s.session.workspace.root(), "chat-chat-1").is_some(), "settled: it opens");
}

#[test]
fn a_placement_while_a_selected_project_loads_waits_without_a_foreign_chat_toast() {
    let mut rt = desktop();
    let s = &mut rt.state;
    s.select_project("p-b");
    assert_eq!(s.session.workspace.project(), Some("p-a"), "alpha's tree shows until beta's record arrives");
    assert!(!s.workspace_settled());
    let before = s.session.workspace.root().clone();
    let pane = first_pane_of(s);
    s.open_chat_placed("chat-b", &pane, Position::Right, "pane-dnd");
    s.open_chat_in_split("chat-b");
    assert_eq!(s.session.workspace.root(), &before, "nothing placed in alpha's tree");
    assert!(s.toasts.visible().is_empty(), "beta's own chat: no foreign-chat toast");
    // Beta's workspace record, then its terminal layout (each read answered as it is sent).
    for _ in 0..2 {
        let call = calls(s, WsRequestType::StoreRead).last().expect("beta's record read").0;
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    assert!(s.workspace_settled());
    assert!(store::find_pane_containing_tab(s.session.workspace.root(), "chat-chat-b").is_none(), "nothing was placed");
    s.open_chat_placed("chat-b", &first_pane_of(s), Position::Center, "pane-dnd");
    assert!(store::find_pane_containing_tab(s.session.workspace.root(), "chat-chat-b").is_some(), "settled: it opens");
    assert!(s.toasts.visible().is_empty());
}

#[test]
fn a_drag_from_the_chat_peek_closes_it_but_keeps_its_row_until_the_drop() {
    let mut s = crate::tests::showing_alpha();
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "First", "lastActivityAt": 0.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat]))) });
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.layout.record.rail_expanded = false;
    s.session.workspace.step(WorkspaceEvent::AddEditorTab("/w/alpha/a.md".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    let (x, y) = rt.find("rail-chat-chat-1").expect("the collapsed rail's chat icon");
    rt.state.now = 10.0;
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.update_if(|s, _| {
        s.now = 10.0 + OPEN_DELAY;
        s.rail_peek_tick(10.0 + OPEN_DELAY, None).0
    });
    rt.frame(0.2);
    assert_eq!(rt.state.rail.peek.shown(), Some(&Target::Chats("p-a".into())), "the peek opened");
    let pane = first_pane(&rt);
    let to = at(&rt, &format!("pane-content-{pane}"), 0.9, 0.5);
    drag(&mut rt, "rail-peek-chat-chat-1", to, |rt| {
        assert!(rt.state.rail.peek.shown().is_none(), "the peek closes as the drag starts");
        assert!(present(rt, "rail-peek-chat-chat-1"), "its row stays mounted, unseen, holding the drag");
        assert!(present(rt, &format!("drop-zone-{pane}")));
    });
    assert!(split_of(&rt).is_some(), "the drop split the pane");
    assert!(!present(&rt, "rail-peek-chat-chat-1"), "the hidden peek goes with the drag");
}

#[test]
fn the_dragged_row_dims_and_shrinks() {
    let mut rt = desktop();
    let pane = first_pane(&rt);
    let to = at(&rt, &format!("pane-content-{pane}"), 0.5, 0.5);
    drag(&mut rt, "rail-chat-chat-1", to, |rt| {
        for _ in 0..30 {
            rt.frame(0.016);
        }
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-1")).expect("row");
        assert!((row.opacity - 0.5).abs() < 0.02, "opacity {}", row.opacity);
        assert!((row.scale - 0.98).abs() < 0.005, "scale {}", row.scale);
    });
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-1")).expect("row");
    for _ in 0..30 {
        rt.frame(0.016);
    }
    let after = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-1")).expect("row");
    assert!(after.opacity > 0.98 && (after.scale - 1.0).abs() < 0.005, "restored: {} {} (was {})", after.opacity, after.scale, row.opacity);
}

#[test]
fn a_drag_from_an_expanded_chat_peek_keeps_a_row_past_the_first_few_until_the_drop() {
    let mut s = crate::tests::showing_alpha();
    let chats: Vec<_> = (0..7)
        .map(|i| json!({ "sessionId": format!("chat-{i}"), "projectId": "p-a", "title": format!("Chat {i}"), "lastActivityAt": 100.0 - f64::from(i) }))
        .collect();
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.layout.record.rail_expanded = false;
    s.session.workspace.step(WorkspaceEvent::AddEditorTab("/w/alpha/a.md".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    let (x, y) = rt.find("rail-chat-chat-0").expect("the collapsed rail's chat icon");
    rt.state.now = 10.0;
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.update_if(|s, _| {
        s.now = 10.0 + OPEN_DELAY;
        s.rail_peek_tick(10.0 + OPEN_DELAY, None).0
    });
    rt.frame(0.2);
    assert!(!present(&rt, "rail-peek-chat-chat-6"), "past the first rows until Show more");
    rt.update_if(|s, _| {
        s.rail.peek.toggle_shown_all();
        true
    });
    // The panel grows to its new height.
    for _ in 0..40 {
        rt.frame(0.016);
    }
    assert!(present(&rt, "rail-peek-chat-chat-6"), "shown once the peek lists every chat");
    let pane = first_pane(&rt);
    let to = at(&rt, &format!("pane-content-{pane}"), 0.1, 0.5);
    drag(&mut rt, "rail-peek-chat-chat-6", to, |rt| {
        assert!(rt.state.rail.peek.shown().is_none(), "the peek closed");
        assert!(present(rt, "rail-peek-chat-chat-6"), "the dragged row stays for the drop");
    });
    assert!(chat_pane(&rt, "chat-6").is_some_and(|p| p != pane), "the drop split off a pane for it");
    assert!(!rt.state.rail.drag.peek_shows_all(), "the retained expansion goes with the drag");
}

/// Press `chat-1`'s row and move it by `(dx, dy)`, releasing there; returns whether the drag
/// had engaged just before the release.
fn nudge(rt: &mut Runtime<State>, dx: f32, dy: f32) -> bool {
    let (x, y) = rt.find("rail-chat-chat-1").expect("row");
    let mut engaged = false;
    drag(rt, "rail-chat-chat-1", (x + dx, y + dy), |rt| engaged = rt.state.session.workspace.dragged_chat().is_some());
    assert!(rt.state.session.workspace.chat_drag.is_none(), "no drag state outlives the release");
    engaged
}

#[test]
fn a_diagonal_nudge_within_the_click_slop_is_a_click_not_a_drag() {
    // 4.95 pt of travel, but under 4 pt on each axis: rune's release is a click, so the drag
    // must not engage (it used to, and the click opened the chat as well).
    let mut rt = desktop();
    let before = rt.state.session.workspace.root().clone();
    assert!(!nudge(&mut rt, 3.5, 3.5), "no drag within the per-axis slop");
    assert!(!present(&rt, &format!("drop-zones-{}", first_pane(&rt))), "no drop zones left lit");
    assert!(chat_pane(&rt, "chat-1").is_some(), "the press is a click and opens the chat once");
    let tabs = store::leaves(rt.state.session.workspace.root()).iter().flat_map(|l| l.tabs.iter()).filter(|t| t.id() == "chat-chat-1").count();
    assert_eq!(tabs, 1);
    assert_ne!(rt.state.session.workspace.root(), &before);

    // On the slop exactly (4, 0): still a click.
    let mut rt = desktop();
    assert!(!nudge(&mut rt, 4.0, 0.0), "4 pt on one axis is still within the slop");
    assert!(chat_pane(&rt, "chat-1").is_some(), "a click opens the chat");
}

#[test]
fn a_nudge_past_the_slop_on_one_axis_drags_and_opens_nothing() {
    let mut rt = desktop();
    let before = rt.state.session.workspace.root().clone();
    assert!(nudge(&mut rt, 5.0, 0.0), "5 pt across drags");
    assert_eq!(chat_pane(&rt, "chat-1"), None, "released inside the row: a drag is not a click");
    assert_eq!(rt.state.session.workspace.root(), &before, "and places nothing");
}

/// A rail drawn from `s`, with the filter at `query` (none when empty).
fn drawn(s: State, query: &str) -> Runtime<State> {
    let mut rt = runtime_with(s, (1280.0, 800.0));
    if !query.is_empty() {
        rt.update(|s, _| s.rail.filter = Some(rune::TextEdit::new(query)));
    }
    settle(&mut rt);
    rt
}

#[test]
fn a_chat_row_hidden_by_show_less_keeps_its_rect_but_takes_no_drop() {
    // `chat-6` was drawn (Show more), then hidden (Show less): its rect stays, as no row
    // reports leaving.
    let mut rt = drawn(crate::tests::shared_layout_state(8), "");
    assert!(!present(&rt, "rail-chat-chat-6"));
    let spot = [20.0, 700.0];
    rt.state.rail.drag.chat_rows.insert("chat-6".into(), ("p-a".into(), [8.0, 690.0, 232.0, 30.0]));
    rt.state.rail.drag.chat_rows.insert("chat-0".into(), ("p-a".into(), [8.0, 300.0, 232.0, 30.0]));
    assert_eq!(rt.state.chat_drop_at("chat-0", spot), None);
}

#[test]
fn a_folder_the_filter_hides_keeps_its_rect_but_takes_no_drop() {
    let mut s = crate::tests::shared_layout_state(3);
    s.sidebar_apply(model::sidebar_layout::Op::AddFolder {
        id: "f".into(),
        project_id: "p-a".into(),
        name: "Docs".into(),
        color: None,
        before: None,
        after: None,
    });
    crate::tests::confirm_write(&mut s);
    s.file_chat("chat-2", Some("f"));
    crate::tests::confirm_write(&mut s);
    // "chat 1" leaves the folder holding no match: it is not drawn.
    let mut rt = drawn(s, "chat 1");
    assert!(!present(&rt, "rail-chat-folder-f"));
    assert!(present(&rt, "rail-chat-chat-1"));
    // The folder's old rect lies where `chat-1` now shows.
    let rect = [8.0, 300.0, 232.0, 30.0];
    rt.state.rail.drag.folder_rows.insert("f".into(), ("p-a".into(), rect));
    rt.state.rail.drag.chat_rows.insert("chat-1".into(), ("p-a".into(), rect));
    rt.state.rail.drag.chat_rows.insert("chat-0".into(), ("p-a".into(), [8.0, 400.0, 232.0, 30.0]));
    let drop = rt.state.chat_drop_at("chat-0", [20.0, 325.0]);
    assert_eq!(
        drop,
        Some(crate::rail_drag::ChatDrop {
            project: "p-a".into(),
            target: "chat-1".into(),
            edge: crate::rail_arrange::DropEdge::After,
            into_folder: false,
        }),
        "the drop goes to the chat drawn there, not into the folder"
    );
}
