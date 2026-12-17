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
