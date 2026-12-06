use model::workspace::{Direction, Event, Tab};
use rune::Runtime;
use serde_json::json;

use crate::State;

fn field(session: &str) -> String {
    format!("composer-chat-{session}-field")
}

fn chat_tab(session: &str) -> Tab {
    Tab::AgentChat { id: format!("chat-{session}"), session_id: session.to_owned(), mount_key: None }
}

/// The app at `size` showing chat `chat-1` in its one pane.
fn showing_chat(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 7, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    add_chat(&mut rt, "chat-1", None);
    rt
}

fn install(s: &mut State, session: &str) {
    s.install_new_chat(session, "agent-1");
    s.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true } } }));
}

/// A chat tab opens (or comes forward) as a rail press opens it, in `pane` or the active one.
fn add_chat(rt: &mut Runtime<State>, session: &str, pane: Option<&str>) {
    let (session, pane) = (session.to_owned(), pane.map(str::to_owned));
    rt.update_if(move |s, _| {
        install(s, &session);
        s.workspace.step(Event::AddAgentChatTab(session.clone(), pane.clone()));
        true
    });
    rt.frame(0.05);
}

/// The app's poll step, then the frames the focus request takes to land.
fn poll(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| {
        s.composer_focus_on_show(tx);
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    focused
}

fn blur(rt: &mut Runtime<State>) {
    rt.update_if(|_, tx| {
        tx.blur();
        true
    });
    rt.frame(0.2);
}

/// Chat `chat-2` split off to the right of `chat-1`'s pane; the new pane is active.
fn split(rt: &mut Runtime<State>) -> (String, String) {
    let left = rt.state.workspace.tree().active_pane_id.clone();
    rt.update_if(|s, _| {
        install(s, "chat-2");
        let pane = s.workspace.tree().active_pane_id.clone();
        s.workspace.step(Event::SplitPane(pane, Direction::Horizontal, chat_tab("chat-2"), None, None));
        true
    });
    rt.frame(0.05);
    let right = rt.state.workspace.tree().active_pane_id.clone();
    assert_ne!(left, right, "the split's pane is active");
    (left, right)
}

#[test]
fn a_chat_that_shows_focuses_its_composer() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-1")));
    blur(&mut rt);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), None, "a chat already on screen does not ask again");
}

#[test]
fn switching_to_another_chat_tab_focuses_that_chats_composer() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    add_chat(&mut rt, "chat-2", None);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-2")), "typing in chat-1 does not hold focus once its tab hides");

    add_chat(&mut rt, "chat-1", None);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-1")), "back to chat-1's tab");
}

#[test]
fn making_a_visible_chats_pane_active_leaves_focus_alone() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    // Focus left chat-1's composer, which stays on screen beside the split.
    blur(&mut rt);
    let (left, _) = split(&mut rt);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-2")), "the split's chat shows in the active pane");

    blur(&mut rt);
    rt.update_if(move |s, _| {
        s.workspace.step(Event::SetActivePane(left.clone()));
        true
    });
    rt.frame(0.3);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), None, "chat-1 was on screen already");
}

#[test]
fn a_chat_that_shows_in_another_pane_never_takes_focus_from_a_composer_in_use() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    let (left, right) = split(&mut rt);
    poll(&mut rt);
    crate::tests::tap(&mut rt, &field("chat-1"));
    assert_eq!(focused(&mut rt), Some(field("chat-1")));
    rt.update_if(move |s, _| {
        s.workspace.step(Event::SetActivePane(left.clone()));
        true
    });
    rt.frame(0.3);

    // An agent opens chat-3 in the right pane while the user types in chat-1's composer.
    add_chat(&mut rt, "chat-3", Some(&right));
    assert_eq!(rt.state.workspace.tree().active_pane_id, right);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-1")));
}

#[test]
fn a_chat_that_shows_on_the_phone_leaves_focus_alone() {
    let mut rt = showing_chat((390.0, 800.0));
    poll(&mut rt);
    assert_eq!(focused(&mut rt), None, "focus would open the keyboard");
}

#[test]
fn a_chat_the_quick_view_covered_focuses_its_composer_when_it_shows_again() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    blur(&mut rt);
    rt.update_if(|s, _| {
        s.open_new_quick_chat("test");
        true
    });
    rt.frame(0.3);
    poll(&mut rt);
    blur(&mut rt);

    rt.update_if(|s, _| {
        s.leave_quick_view("test");
        true
    });
    rt.frame(0.4);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-1")), "the workspace replaced the quick view, as React remounts the panel");
}

#[test]
fn a_chat_the_snapshots_page_covered_focuses_its_composer_when_it_shows_again() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    blur(&mut rt);
    rt.update_if(|s, _| {
        s.route = crate::Route::Snapshots;
        true
    });
    rt.frame(0.3);
    poll(&mut rt);

    rt.update_if(|s, _| {
        s.route = crate::Route::Workspace;
        true
    });
    rt.frame(0.4);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("chat-1")));
}

#[test]
fn a_quick_chat_the_snapshots_page_covered_focuses_its_composer_when_it_shows_again() {
    let mut rt = showing_chat((1280.0, 800.0));
    rt.update_if(|s, _| {
        install(s, "quick-1");
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("quick-1".into()));
        true
    });
    rt.frame(0.3);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("quick-1")), "the quick chat shows over the workspace");
    blur(&mut rt);

    rt.update_if(|s, _| {
        s.route = crate::Route::Snapshots;
        true
    });
    rt.frame(0.4);
    poll(&mut rt);
    rt.update_if(|s, _| {
        s.route = crate::Route::Workspace;
        true
    });
    rt.frame(0.5);
    poll(&mut rt);
    assert_eq!(focused(&mut rt), Some(field("quick-1")), "React remounts QuickChatMain after Snapshots");
}

#[test]
fn a_tab_switch_in_the_same_poll_does_not_count_the_hidden_composer_as_in_use() {
    let mut rt = showing_chat((1280.0, 800.0));
    poll(&mut rt);
    crate::tests::tap(&mut rt, &field("chat-1"));
    assert_eq!(focused(&mut rt), Some(field("chat-1")));

    // A poll opens chat-2 over chat-1 (a deferred open, say) and runs the focus step before any
    // frame draws the switch: the last frame still listed chat-1's composer.
    rt.update_if(|s, tx| {
        install(s, "chat-2");
        s.workspace.step(Event::AddAgentChatTab("chat-2".into(), None));
        s.composer_focus_on_show(tx);
        true
    });
    rt.frame(0.3);
    rt.frame(0.35);
    assert_eq!(focused(&mut rt), Some(field("chat-2")), "chat-1's composer hid with its tab");
}

#[test]
fn a_launcher_an_empty_pane_draws_counts_as_on_screen() {
    let mut rt = showing_chat((1280.0, 800.0));
    let launcher = crate::composer::Host::Launcher("p-a".into());
    assert!(!rt.state.composer_on_screen(&launcher), "a pane with a chat tab draws no launcher");
    rt.update_if(|s, _| {
        let pane = s.workspace.tree().active_pane_id.clone();
        s.workspace.step(Event::CloseTab(pane, "chat-chat-1".into()));
        true
    });
    rt.frame(0.3);
    assert!(rt.state.composer_on_screen(&launcher), "the emptied pane draws the launcher as its content");
}

#[test]
fn a_visible_terminal_in_use_keeps_focus_and_a_hidden_one_does_not() {
    let mut rt = showing_chat((1280.0, 800.0));
    let chat = crate::composer::Host::Chat("chat-2".into());
    rt.update_if(|s, _| {
        let pane = s.workspace.tree().active_pane_id.clone();
        s.workspace.step(Event::AddTerminalTab("term-1".into(), Some(pane)));
        true
    });
    rt.frame(0.3);
    assert!(rt.state.typing_outside("terminal-surface-term-1", &chat), "the terminal is its pane's visible tab");
    add_chat(&mut rt, "chat-2", None);
    assert!(!rt.state.typing_outside("terminal-surface-term-1", &chat), "the terminal hid behind chat-2's tab");
}
