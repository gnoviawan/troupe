//! The browser tab's Agent and Annotating marks and its Stop, from the state the chat's Stop
//! strip reads (`BrowserAgentTabStop`).

use model::browser::{SessionEvent, step_session};
use model::workspace::Tab;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use super::tests::{state_with_agent_tab, state_with_project, stop_agent};
use crate::chat_strips_tests::sent;
use crate::tests::{present, runtime_with, tap};

fn tab(id: &str) -> Tab {
    Tab::Browser { id: format!("browser-{id}"), browser_tab_id: id.to_owned() }
}

#[test]
fn an_agent_driven_tab_is_marked_with_the_session_that_can_stop_it() {
    let s = state_with_agent_tab();
    let mark = s.browser_tab_mark(&tab("agent-tab-9"));
    assert!(mark.agent && !mark.annotating);
    let stop = mark.stop.expect("Stop for the driving session");
    assert_eq!((stop.session.as_str(), stop.pending), ("sess-1", false));
}

#[test]
fn stopping_the_session_keeps_the_agent_pill_and_takes_the_stop_away() {
    let mut s = state_with_agent_tab();
    stop_agent(&mut s, true);
    let mark = s.browser_tab_mark(&tab("agent-tab-9"));
    assert!(mark.agent, "the tab is still the agent's until its session ends");
    assert!(mark.stop.is_none(), "BrowserAgentTabStop renders null once stopped");
    stop_agent(&mut s, false);
    assert!(s.browser_tab_mark(&tab("agent-tab-9")).stop.is_some(), "the next message re-arms it");
}

#[test]
fn a_stop_in_flight_disables_the_tab_button_and_the_chat_strips_share_it() {
    let mut s = state_with_agent_tab();
    s.stop_browser_agent("sess-1".into());
    assert!(s.browser_tab_mark(&tab("agent-tab-9")).stop.is_some_and(|stop| stop.pending));
    s.browser_stop_settled("sess-1".into(), Ok(None));
    assert!(s.browser_tab_mark(&tab("agent-tab-9")).stop.is_some_and(|stop| !stop.pending));
}

#[test]
fn a_user_tab_is_marked_annotating_and_has_no_stop() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("https://example.com".into()));
    let id = s.browser.session.tabs.keys().next().expect("a tab").clone();
    assert_eq!(s.browser_tab_mark(&tab(&id)), ui::workspace::BrowserTab::default());
    step_session(&mut s.browser.session, SessionEvent::SetAnnotateMode(id.clone(), true), 0);
    let mark = s.browser_tab_mark(&tab(&id));
    assert!(mark.annotating && !mark.agent && mark.stop.is_none());
    assert_eq!(s.browser_tab_mark(&Tab::Git { id: "g".into(), cwd: "/".into() }), ui::workspace::BrowserTab::default());
}

#[test]
fn the_tab_bar_draws_the_agent_pill_and_stop_sends_the_stop() {
    let mut rt = runtime_with(state_with_agent_tab(), (1280.0, 800.0));
    assert!(present(&rt, "tab-agent-pill-browser-agent-tab-9"));
    tap(&mut rt, "browser-agent-tab-stop-browser-agent-tab-9");
    // The press asks the app; the poll carries it out.
    assert!(rt.state.run_workspace_requests());
    assert_eq!(sent(&rt.state, WsRequestType::BrowserStop), [json!({ "sessionId": "sess-1" })]);
    // The call is in flight: the button is disabled, so a second press sends nothing.
    rt.invalidate();
    rt.frame(0.5);
    rt.frame(0.52);
    tap(&mut rt, "browser-agent-tab-stop-browser-agent-tab-9");
    assert!(!rt.state.run_workspace_requests());
    assert_eq!(sent(&rt.state, WsRequestType::BrowserStop).len(), 1);
}

#[test]
fn a_stopped_agent_tab_draws_no_stop() {
    let mut s = state_with_agent_tab();
    stop_agent(&mut s, true);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "tab-agent-pill-browser-agent-tab-9"));
    assert!(!present(&rt, "browser-agent-tab-stop-browser-agent-tab-9"));
}

