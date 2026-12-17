//! Pins and moves of project chats on the shared sidebar layout (`rail-chat-arrange.test.ts`
//! covers the same for React).

use serde_json::json;

use crate::tests::{
    confirm_layout_write, confirm_write, layout_write, present, runtime_with, shared_layout_state, tap, with_chats_runtime,
    with_shared_layout,
};

fn menu_has(rt: &rune::Runtime<crate::State>, label: &str) -> bool {
    rt.elements().into_iter().any(|e| {
        !e.exiting
            && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item"))
            && (e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
    })
}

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
fn the_peek_menu_omits_pin_and_move() {
    let mut rt = with_shared_layout(3);
    let row = rt.state.session.chats.get("chat-0").expect("the chat").clone();
    rt.update(|s, _| s.open_chat_dropdown(&row, false));
    rt.frame(0.016);
    assert!(menu_has(&rt, "Pin"), "an expanded row offers Pin");
    assert!(menu_has(&rt, "Move up"));
    rt.update(|s, _| s.open_chat_dropdown(&row, true));
    rt.frame(0.016);
    assert!(!menu_has(&rt, "Pin"), "a peek row offers no Pin");
    assert!(!menu_has(&rt, "Move up"), "a peek row offers no Move up");
    assert!(menu_has(&rt, "Reload this chat"), "the rest of the menu stays");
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
    rt.state.reset_chat_position("p-a", "chat-1");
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

#[test]
fn a_row_show_fewer_took_off_the_rail_takes_no_drop() {
    let mut rt = with_shared_layout(7);
    rt.frame(0.016);
    tap(&mut rt, "rail-show-more-p-a");
    confirm_layout_write(&mut rt);
    let at_last = row_point(&rt, "rail-chat-chat-6", 0.8);
    tap(&mut rt, "rail-show-more-p-a");
    confirm_layout_write(&mut rt);
    assert!(!present(&rt, "rail-chat-chat-6"), "Show fewer hides the row");
    assert!(rt.state.rail.drag.chat_rows.contains_key("chat-6"), "its last rect stays");
    drag_to(&mut rt, "rail-chat-chat-0", at_last);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2", "chat-3", "chat-4", "chat-5", "chat-6"], "no reorder next to a hidden row");
    assert!(rt.state.rail.drag.drop.is_none());
    assert!(rt.state.session.workspace.dragged_chat().is_none());
}

#[test]
fn a_chat_archived_before_an_agent_switch_reads_archived_and_unarchives() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-2", true);
    confirm_write(&mut s);
    // The switch continues chat-2 in chat-3: the archived row is keyed by the newest session.
    let next = json!({ "sessionId": "chat-3", "projectId": "p-a", "title": "Chat 3", "continuedFrom": "chat-2", "createdAt": 5.0, "lastActivityAt": 2000.0 });
    s.session.chats.list_mut().push(serde_json::from_value(next).expect("chat"));
    assert!(s.chat_arrange("p-a", "chat-3").expect("arrange").archived, "the menu offers Unarchive");
    assert!(s.chat_archived("chat-3"), "and no Rename");
    s.archive_chat("chat-3", false);
    let (_, value) = layout_write(&s).expect("the unarchive is written");
    assert_eq!(value["data"]["chats"]["chat-2"]["archivedAt"], json!(null), "it reaches the entry the archive is under");
    assert_eq!(value["data"]["chats"]["chat-3"], json!(null));
}

#[test]
fn a_chat_an_agent_switch_moved_to_a_new_session_keeps_its_pin() {
    let mut s = shared_layout_state(3);
    s.pin_chat("p-a", "chat-2", true);
    confirm_write(&mut s);
    // The switch continues chat-2 in chat-3: one row, keyed by the newest session.
    let next = json!({ "sessionId": "chat-3", "projectId": "p-a", "title": "Chat 3", "continuedFrom": "chat-2", "createdAt": 5.0, "lastActivityAt": 2000.0 });
    s.session.chats.list_mut().push(serde_json::from_value(next).expect("chat"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-3", "chat-0", "chat-1"]);
    let arrange = rt.state.chat_arrange("p-a", "chat-3").expect("arrange");
    assert!(arrange.pinned && !arrange.can_move_down);
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-3") && !e.exiting).and_then(|e| e.label);
    assert!(label.is_some_and(|l| l.contains("pinned")), "the row shows the pin too");
    let mut s = rt.state;
    s.pin_chat("p-a", "chat-3", false);
    let (_, value) = layout_write(&s).expect("the unpin is written");
    assert_eq!(value["data"]["chats"]["chat-2"], json!(null), "the unpin reaches the entry the pin is under");
    assert_eq!(value["data"]["chats"]["chat-3"], json!(null));
}

#[test]
fn which_rows_can_move_matches_the_move_plans() {
    let mut s = shared_layout_state(5);
    s.pin_chat("p-a", "chat-3", true);
    confirm_write(&mut s);
    s.pin_chat("p-a", "chat-1", true);
    confirm_write(&mut s);
    let layout = s.session.sidebar.shown().expect("layout").clone();
    let project = s.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    let chats: Vec<model::sidebar_layout::Chat> = crate::rail_live::RailIndex::new(&s)
        .project_chats(&project)
        .iter()
        .map(|c| model::sidebar_layout::Chat { id: c.session_id.clone(), last_activity_at: c.last_activity_at })
        .collect();
    for chat in &chats {
        let arrange = s.chat_arrange("p-a", &chat.id).expect("arrange");
        let plan = |step| model::sidebar_layout::plan_chat_move(&layout, "p-a", &chats, &chat.id, step).is_some();
        assert_eq!((arrange.can_move_up, arrange.can_move_down), (plan(-1), plan(1)), "{}", chat.id);
    }
}
