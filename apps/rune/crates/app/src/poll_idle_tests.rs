use std::cell::RefCell;
use std::collections::BTreeSet;

use client::ws::Output;
use model::workspace::{Event, Tab};
use rune::{App, AppSpec, Env, Runtime, Tx};
use serde_json::json;

use crate::{State, view};

thread_local! {
    static CHANGED: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

/// The app's poll, recording what each call reported.
fn recorded_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let changed = crate::poll(s, now, tx);
    CHANGED.with(|c| c.borrow_mut().push(changed));
    changed
}

fn take_changed() -> Vec<bool> {
    CHANGED.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Alpha shown with one settled chat open in its tab, driven by the app's own poll.
fn idle_chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    crate::tests::with_history(&mut s, "chat-1");
    s.session.workspace.step(Event::AddAgentChatTab("chat-1".into(), None));
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(recorded_poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for _ in 0..120 {
        rt.frame(0.016);
    }
    take_changed();
    rt
}

fn open_tab_set(rt: &Runtime<State>) -> Vec<&str> {
    rt.state.session.chat.acp.book.open_chat_tabs.iter().map(String::as_str).collect()
}

#[test]
fn an_idle_chat_polls_without_changes_or_near_wakes() {
    let mut rt = idle_chat();
    for _ in 0..30 {
        rt.frame(0.016);
    }
    assert_eq!(take_changed(), vec![false; 30], "a frame with no input and nothing due changes nothing");
    let wake = rt.next_wake().expect("the agents read is due later");
    assert!(wake.as_secs_f64() > 1.0, "nothing re-arms a wake every frame: the next is {wake:?} away");
}

#[test]
fn the_open_tab_set_follows_a_closed_and_reopened_chat_tab() {
    let mut rt = idle_chat();
    assert_eq!(open_tab_set(&rt), ["chat-1"]);
    let tab = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find(|tab| matches!(tab, Tab::AgentChat { .. }))
        .map(|tab| tab.id().to_owned())
        .expect("the chat's tab");
    rt.update_if(|s, _| {
        s.session.workspace.close(&tab);
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(open_tab_set(&rt).is_empty(), "a closed tab leaves the model's open set");
    assert_eq!(rt.state.chats_open_anywhere(), BTreeSet::new());

    rt.update_if(|s, _| {
        s.session.workspace.step(Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!(open_tab_set(&rt), ["chat-1"], "the same tab opened again rejoins it");
}
