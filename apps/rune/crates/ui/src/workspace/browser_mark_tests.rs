//! The browser tab's Agent and Annotating marks and the per-tab Stop.

use model::Ids;
use model::persistence::hydrate;
use rune::{Cx, El, Env, Runtime, text};
use serde_json::json;

use super::browser_mark::{AGENT_HELP, BrowserTab, STOP_LABEL, TabStop};
use super::*;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct S {
    ws: Workspace,
    mark: BrowserTab,
}

fn lens(s: &mut S) -> &mut Workspace {
    &mut s.ws
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let empty = || text("empty");
    let mark = s.mark.clone();
    let body = super::view(
        &s.ws,
        lens,
        t,
        cx,
        Slots {
            leading: Vec::new(),
            empty: &empty,
            launcher: &|| text("launcher"),
            new_tab: NewTab::default(),
            tab: &|_| None,
            title: &|_| None,
            badge: &|_| 0,
            glyph: &|_| None,
            chat_tab: &|_| ChatTab::default(),
            browser_tab: &move |_| mark.clone(),
            editor_busy: &|_| false,
            editor_slot: &|_| crate::editor::EditorSlot::Idle,
            terminal_closing: &|_| false,
            reload_blocked: &|_| None,
            can_fork: &|_| false,
            pop_out: false,
            dark: true,
            caption: 0.0,
        },
        &mut layer,
    );
    crate::overlay::root(body, layer)
}

const TAB: &str = "tab-0b7c2d1e-5f60-4a1b-9c2d-3e4f5a6b7c8d";

fn fixture(mark: BrowserTab) -> Runtime<S> {
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": [],
            "activeFilePath": null,
            "expandedDirs": [],
            "activeTabId": format!("browser-{TAB}"),
            "paneLayout": {
                "type": "leaf",
                "id": "left",
                "tabs": [{ "type": "browser", "browserTabId": TAB, "url": "https://example.com" }],
                "activeTabId": format!("browser-{TAB}")
            },
            "activePaneId": "left"
        }
    });
    let hydrated = hydrate(Some(record), Some("/p"), &[], None, ws.ids(), &mut Vec::new());
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(S { ws, mark }, view, (1000.0, 700.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    rt
}

fn element(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn stop(pending: bool) -> Option<TabStop> {
    Some(TabStop { session: "s1".into(), pending })
}

#[test]
fn an_idle_browser_tab_has_no_marks() {
    let rt = fixture(BrowserTab::default());
    assert!(element(&rt, &format!("tab-agent-pill-browser-{TAB}")).is_none());
    assert!(element(&rt, &format!("tab-annotating-pill-browser-{TAB}")).is_none());
    assert!(element(&rt, &format!("browser-agent-tab-stop-browser-{TAB}")).is_none());
}

#[test]
fn an_agent_driven_tab_shows_the_agent_pill_and_stop() {
    let rt = fixture(BrowserTab { agent: true, annotating: false, stop: stop(false) });
    let pill = element(&rt, &format!("tab-agent-pill-browser-{TAB}")).expect("the Agent pill");
    assert_eq!(pill.help.as_deref(), Some(AGENT_HELP));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Agent")));
    let button = element(&rt, &format!("browser-agent-tab-stop-browser-{TAB}")).expect("Stop");
    assert_eq!(button.label.as_deref(), Some(STOP_LABEL));
    assert_eq!(button.role, "button");
    assert!((button.opacity - 1.0).abs() < f32::EPSILON, "an idle Stop is not dimmed");
}

#[test]
fn stop_asks_the_app_to_stop_that_session_and_leaves_the_tab_unselected() {
    let mut rt = fixture(BrowserTab { agent: true, annotating: false, stop: stop(false) });
    let key = format!("browser-agent-tab-stop-browser-{TAB}");
    let (x, y) = rt.find(&key).expect("Stop");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.ws.requests, [Request::StopBrowserAgent { session_id: "s1".into() }]);
}

#[test]
fn a_stop_in_flight_is_disabled_and_a_stopped_agent_offers_none() {
    let mut rt = fixture(BrowserTab { agent: true, annotating: false, stop: stop(true) });
    assert!(element(&rt, &format!("browser-agent-tab-stop-browser-{TAB}")).is_some_and(|e| e.opacity < 1.0));
    let (x, y) = rt.find(&format!("browser-agent-tab-stop-browser-{TAB}")).expect("Stop");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    assert!(rt.state.ws.requests.is_empty(), "a disabled Stop sends nothing");
    rt.update_if(|s, _| {
        s.mark.stop = None;
        true
    });
    rt.frame(0.016);
    assert!(element(&rt, &format!("tab-agent-pill-browser-{TAB}")).is_some(), "the Agent pill stays");
    assert!(element(&rt, &format!("browser-agent-tab-stop-browser-{TAB}")).is_none(), "BrowserAgentTabStop returns null once stopped");
}

#[test]
fn annotating_shows_its_pill_only_while_no_agent_drives_the_tab() {
    let mut rt = fixture(BrowserTab { agent: false, annotating: true, stop: None });
    assert!(element(&rt, &format!("tab-annotating-pill-browser-{TAB}")).is_some());
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Annotating")));
    rt.update_if(|s, _| {
        s.mark.agent = true;
        true
    });
    rt.frame(0.016);
    assert!(element(&rt, &format!("tab-annotating-pill-browser-{TAB}")).is_none());
    assert!(element(&rt, &format!("tab-agent-pill-browser-{TAB}")).is_some());
}
