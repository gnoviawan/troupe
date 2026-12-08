//! A launcher's Send waiting on mentioned chats resumes only while the view still draws that
//! launcher: the resume reads the composers the last frame drew, not a guess from the tree.

use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready, reply};
use model::workspace::{Direction, Event, Tab};

const DESKTOP: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

/// Alpha's launcher draft mentions `chat-2` and Send waits on its read.
fn send_waiting(rt: &mut Runtime<State>) -> Host {
    let host = Host::Launcher("p-a".into());
    assert!(
        rt.state.composer.attach.shown.borrow().contains(&host),
        "the launcher is drawn"
    );
    let s = &mut rt.state;
    let draft = s.draft_mut(&host);
    draft.edit.insert("see @");
    let t = ui::composer::field::trigger(&draft.edit).expect("mention");
    let pill = ui::composer::Pill::Conversation {
        title: "Build fix".into(),
        session_id: "chat-2".into(),
    };
    ui::composer::field::put_pill(&mut draft.edit, t.range, &pill);
    s.composer_send(&host);
    assert!(
        s.composer.launching.is_none() && calls(s, WsRequestType::SpawnAgent).is_empty(),
        "Send waits on the read"
    );
    host
}

fn read_back(s: &mut State) {
    reply(
        s,
        WsRequestType::GetSessionPayloadTail,
        json!({ "messages": [], "toolCalls": [] }),
    );
}

fn assert_dropped(s: &State, host: &Host) {
    assert!(
        calls(s, WsRequestType::SpawnAgent).is_empty(),
        "the hidden launcher starts nothing"
    );
    assert!(
        s.draft(host).is_some_and(|d| !d.edit.text.is_empty()),
        "its draft is kept"
    );
    assert!(
        !s.composer.mention_reads.contains_key(host),
        "the dropped Send's read is cleared"
    );
}

/// Alpha with an editor tab in the first pane and a chat in a second, the launcher over `over`
/// (0: the editor's pane, 1: the chat's).
fn two_panes_launcher_over(over: usize) -> (Runtime<State>, Vec<String>) {
    let mut s = ready();
    s.workspace
        .step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
    s.install_new_chat("chat-9", "agent-1");
    let first = s.workspace.tree().active_pane_id.clone();
    let tab = Tab::AgentChat {
        id: "chat-chat-9".into(),
        session_id: "chat-9".into(),
        mount_key: None,
    };
    s.workspace.step(Event::SplitPane(
        first,
        Direction::Horizontal,
        tab,
        None,
        None,
    ));
    let panes: Vec<String> = model::workspace::leaves(s.workspace.root())
        .iter()
        .map(|l| l.id.clone())
        .collect();
    assert_eq!(panes.len(), 2);
    s.workspace.show_launcher(&panes[over]);
    let mut rt = crate::tests::runtime_with(s, DESKTOP);
    frame(&mut rt);
    (rt, panes)
}

#[test]
fn closing_the_launchers_pane_drops_its_waiting_send() {
    let (mut rt, _) = two_panes_launcher_over(1);
    let host = send_waiting(&mut rt);
    rt.update_if(|s, _| {
        s.workspace.close("chat-chat-9");
        true
    });
    assert_eq!(
        model::workspace::leaves(rt.state.workspace.root()).len(),
        1,
        "the launcher's pane closed"
    );
    assert!(
        rt.state.workspace.tree().agent_launcher_pane_id.is_some(),
        "the closed pane's launcher id is left behind"
    );
    frame(&mut rt);
    read_back(&mut rt.state);
    assert_dropped(&rt.state, &host);
}

#[test]
fn another_panes_fullscreen_hides_the_launcher_and_drops_its_waiting_send() {
    let (mut rt, panes) = two_panes_launcher_over(0);
    let host = send_waiting(&mut rt);
    let other = panes[1].clone();
    rt.update_if(move |s, _| {
        s.workspace.toggle_fullscreen(&other);
        true
    });
    frame(&mut rt);
    assert!(
        rt.state.workspace.tree().agent_launcher_pane_id.is_some(),
        "the launcher is still open, under the fullscreen pane"
    );
    read_back(&mut rt.state);
    assert_dropped(&rt.state, &host);
}

#[test]
fn the_phone_fallback_launcher_resumes_its_waiting_send() {
    let mut s = ready();
    let pane = s.workspace.tree().active_pane_id.clone();
    let tab = Tab::Git {
        id: "git-tab".into(),
        cwd: "/w/alpha".into(),
    };
    s.workspace.step(Event::AddTabToPane(pane, tab, None));
    assert!(s.workspace.tree().agent_launcher_pane_id.is_none());
    // The active tab has no phone page: the phone shows the launcher in its place.
    let mut rt = crate::tests::runtime_with(s, PHONE);
    frame(&mut rt);
    send_waiting(&mut rt);
    read_back(&mut rt.state);
    assert!(
        !calls(&rt.state, WsRequestType::SpawnAgent).is_empty(),
        "the drawn launcher's Send resumed and started the agent"
    );
}
