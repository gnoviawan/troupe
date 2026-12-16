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
