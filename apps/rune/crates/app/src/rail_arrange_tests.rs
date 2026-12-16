//! Pins and moves of project chats on the shared sidebar layout (`rail-chat-arrange.test.ts`
//! covers the same for React).

use serde_json::json;

use crate::tests::{
    confirm_layout_write, confirm_write, layout_write, present, runtime_with, shared_layout_state, tap, with_chats_runtime,
    with_shared_layout,
};

fn order(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    let project = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    let ix = crate::rail_live::RailIndex::new(&rt.state);
    ix.project_chats(&project).iter().map(|c| c.session_id.clone()).collect()
}

#[test]
fn without_the_shared_layout_chats_keep_activity_order_and_offer_no_arrange() {
    let rt = with_chats_runtime(3);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2"]);
    assert_eq!(rt.state.chat_arrange("p-a", "chat-1"), None);
}

#[test]
fn pin_moves_and_reset_go_through_the_shared_layout() {
    let mut s = shared_layout_state(3);
    s.pin_chat("p-a", "chat-2", true);
    let (_, value) = layout_write(&s).expect("the pin is written");
    assert!(value["data"]["chats"]["chat-2"]["pinKey"].is_string());
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-2", "chat-0", "chat-1"]);
    assert!(present(&rt, "rail-chat-pinned"));
    let arrange = rt.state.chat_arrange("p-a", "chat-2").expect("arrange");
    assert!(arrange.pinned && !arrange.can_move_up && !arrange.can_move_down);
    rt.state.move_chat("p-a", "chat-1", -1);
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-2", "chat-1", "chat-0"]);
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").placed);
    rt.state.reset_chat_position("chat-1");
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-2", "chat-0", "chat-1"]);
    let (_, value) = layout_write(&rt.state).expect("the reset is written");
    assert_eq!(value["data"]["chats"]["chat-1"], json!(null));
}

#[test]
fn alt_up_on_a_focused_chat_row_moves_it() {
    let mut rt = with_shared_layout(3);
    tap(&mut rt, "rail-chat-chat-2");
    rt.key(rune::KeyEvent { key: rune::Key::Up, mods: rune::Mods { alt: true, ..rune::Mods::default() } });
    rt.frame(0.016);
    assert_eq!(order(&rt), ["chat-0", "chat-2", "chat-1"]);
}

/// Press the element keyed `from`, drag to `to` in steps with a frame between each, release.
fn drag_to(rt: &mut rune::Runtime<crate::State>, from: &str, to: (f32, f32)) {
    let (x, y) = rt.find(from).unwrap_or_else(|| panic!("no element keyed {from}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(x + (to.0 - x) * k, y + (to.1 - y) * k);
        rt.frame(0.016);
    }
    rt.pointer_up(to.0, to.1);
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn row_point(rt: &rune::Runtime<crate::State>, key: &str, fy: f32) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).expect("the row");
    let [x, y, w, h] = e.rect;
    (x + w / 2.0, y + h * fy)
}

#[test]
fn dropping_a_dragged_chat_on_another_row_reorders_and_opens_nothing() {
    let mut rt = with_shared_layout(3);
    rt.frame(0.016);
    let below_first = row_point(&rt, "rail-chat-chat-0", 0.8);
    drag_to(&mut rt, "rail-chat-chat-2", below_first);
    assert_eq!(order(&rt), ["chat-0", "chat-2", "chat-1"]);
    assert!(rt.state.rail.drag.drop.is_none(), "the line goes with the drop");
    assert!(rt.state.session.workspace.dragged_chat().is_none());
    let (_, value) = layout_write(&rt.state).expect("the drop is written");
    assert!(value["data"]["chats"]["chat-2"]["orderKey"].is_string());
}

#[test]
fn a_drop_plan_needs_another_row_of_the_project_and_a_change() {
    use crate::rail_arrange::{DropEdge, drop_edge, plan_chat_drop};
    let layout = model::sidebar_layout::Layout::default();
    let chats: Vec<_> = [("a", 3.0), ("b", 2.0), ("c", 1.0)]
        .into_iter()
        .map(|(id, at)| model::sidebar_layout::Chat { id: id.into(), last_activity_at: at })
        .collect();
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "a", DropEdge::After).is_none());
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "gone", DropEdge::After).is_none());
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "b", DropEdge::Before).is_none(), "already there");
    assert_eq!(plan_chat_drop(&layout, "p", &chats, "a", "b", DropEdge::After).map(|ops| ops.len()), Some(1));
    assert_eq!(drop_edge(104.0, [0.0, 100.0, 10.0, 28.0]), DropEdge::Before);
    assert_eq!(drop_edge(120.0, [0.0, 100.0, 10.0, 28.0]), DropEdge::After);
}

#[test]
fn an_archived_chat_leaves_the_list_for_the_shelf_and_comes_back_on_unarchive() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-1", true);
    let (_, value) = layout_write(&s).expect("the archive is written");
    assert!(value["data"]["chats"]["chat-1"]["archivedAt"].is_number());
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-0", "chat-2"]);
    assert!(present(&rt, "rail-archived-toggle-p-a"), "Archived (1) shows under the list");
    assert!(!present(&rt, "rail-archived-list-p-a"), "shut by default");
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").archived);
    tap(&mut rt, "rail-archived-toggle-p-a");
    confirm_layout_write(&mut rt);
    assert!(present(&rt, "rail-archived-list-p-a"));
    assert!(present(&rt, "rail-chat-chat-1"), "the archived row lists in the shelf");
    rt.state.archive_chat("chat-1", false);
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2"]);
    let project = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    assert!(crate::rail_live::RailIndex::new(&rt.state).project_archived(&project).is_empty(), "the shelf is empty");
}

#[test]
fn an_archived_chat_offers_no_rename() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-1", true);
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-archived-toggle-p-a");
    confirm_layout_write(&mut rt);
    // F2 on the focused archived row opens no field.
    tap(&mut rt, "rail-chat-chat-1");
    rt.key(rune::KeyEvent { key: rune::Key::Function(2), mods: rune::Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.rail.rename.is_none(), "F2 renames nothing on an archived row");
    // Its menu offers Unarchive and no Rename.
    let (x, y) = rt.find("rail-chat-chat-1").expect("the archived row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    let labels: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .filter_map(|e| e.label.or(e.text))
        .collect();
    assert!(labels.iter().any(|l| l == "Unarchive"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "Rename"), "{labels:?}");
}
