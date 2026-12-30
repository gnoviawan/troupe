//! A browser tab's page in the workspace record, as the web client keeps it
//! (`{ type: 'browser', browserTabId, url }` in `paneLayout`): saved with the tab, and the tab
//! opens at it again after a reload.

use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{read_reply, runtime_with, showing_alpha};

const USER: &str = "tab-0b7c2d1e-5f60-4a1b-9c2d-3e4f5a6b7c8d";
const AGENT: &str = "agent-1c8d3e2f-6071-4b2c-8d3e-4f5a6b7c8d9e";

fn fresh() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s
}

fn reloaded(stored: Value) -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, stored));
    s.apply(read_reply(9, Value::Null));
    s
}

fn writes(s: &State) -> Vec<Value> {
    let key = model::persistence::key("p-a");
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with(&key)) => Some(payload["value"].clone()),
            _ => None,
        })
        .collect()
}

/// The browser tabs of a stored record's layout: `(browserTabId, url)`.
fn saved_tabs(stored: &Value) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut stack = vec![&stored["data"]["paneLayout"]];
    while let Some(node) = stack.pop() {
        stack.extend(node["children"].as_array().into_iter().flatten());
        for tab in node["tabs"].as_array().into_iter().flatten().filter(|t| t["type"] == "browser") {
            out.push((tab["browserTabId"].as_str().unwrap().to_owned(), tab["url"].as_str().map(str::to_owned)));
        }
    }
    out
}

fn record_with_tab(label: &str, url: Option<&str>) -> Value {
    let mut tab = json!({ "type": "browser", "browserTabId": label });
    if let Some(url) = url {
        tab["url"] = json!(url);
    }
    json!({
        "openFiles": [], "activeFilePath": null, "expandedDirs": [],
        "activeTabId": format!("browser-{label}"),
        "paneLayout": { "type": "leaf", "id": "l1", "tabs": [tab], "activeTabId": format!("browser-{label}") },
        "activePaneId": "l1"
    })
}

#[test]
fn a_browser_tab_is_saved_with_its_page_and_again_when_it_navigates() {
    let mut s = fresh();
    s.open_browser_tab(None, Some("https://example.com/docs".into()));
    s.persist_workspace();
    let stored = writes(&s).pop().expect("a record was written");
    let tabs = saved_tabs(&stored);
    assert_eq!(tabs.len(), 1, "{stored}");
    assert_eq!(tabs[0].1.as_deref(), Some("https://example.com/docs"));
    let label = tabs[0].0.clone();

    // Navigating changes no tab or pane, only the page the session holds: it is written once
    // the page has settled for React's 500 ms (`schedulePersist`).
    let before = writes(&s).len();
    s.browser_navigate(&label, "https://example.com/next");
    s.persist_workspace();
    assert_eq!(writes(&s).len(), before, "waiting out the debounce");
    s.now += 0.6;
    s.persist_workspace();
    let written = writes(&s);
    assert_eq!(written.len(), before + 1, "the new page is written");
    assert_eq!(saved_tabs(written.last().unwrap())[0].1.as_deref(), Some("https://example.com/next"));

    // Nothing changed since: nothing is written again.
    s.now += 1.0;
    s.persist_workspace();
    assert_eq!(writes(&s).len(), before + 1);
}

#[test]
fn a_redirect_chain_is_written_once_and_a_later_page_again() {
    let mut s = fresh();
    s.open_browser_tab(None, Some("https://example.com/".into()));
    s.persist_workspace();
    let label = saved_tabs(&writes(&s).pop().unwrap())[0].0.clone();
    let before = writes(&s).len();
    for hop in ["https://example.com/a", "https://example.com/b", "https://example.com/c"] {
        s.browser_navigate(&label, hop);
        s.now += 0.2;
        s.persist_workspace();
        assert_eq!(writes(&s).len(), before, "{hop}: each hop restarts the window");
        assert!(s.pages_wake().is_some_and(|at| at > s.now), "the poll wakes when it is due");
    }
    s.now += 0.6;
    s.persist_workspace();
    let written = writes(&s);
    assert_eq!(written.len(), before + 1, "one write for the whole chain");
    assert_eq!(saved_tabs(written.last().unwrap())[0].1.as_deref(), Some("https://example.com/c"));
    assert!(s.pages_wake().is_none());

    s.browser_navigate(&label, "https://example.com/d");
    s.persist_workspace();
    s.now += 0.6;
    s.persist_workspace();
    let written = writes(&s);
    assert_eq!(written.len(), before + 2, "a change after the window writes again");
    assert_eq!(saved_tabs(written.last().unwrap())[0].1.as_deref(), Some("https://example.com/d"));
}

#[test]
fn a_waiting_page_is_written_at_once_when_the_project_is_left() {
    let mut s = fresh();
    s.open_browser_tab(None, Some("https://example.com/".into()));
    s.persist_workspace();
    let label = saved_tabs(&writes(&s).pop().unwrap())[0].0.clone();
    let before = writes(&s).len();
    s.browser_navigate(&label, "https://example.com/left");
    s.persist_workspace();
    assert_eq!(writes(&s).len(), before);
    s.select_project("p-b");
    let written = writes(&s);
    assert_eq!(written.len(), before + 1, "the leaving project's record carries the page");
    assert_eq!(saved_tabs(written.last().unwrap())[0].1.as_deref(), Some("https://example.com/left"));
}

#[test]
fn a_blank_tab_is_saved_with_an_empty_page_as_react_saves_it() {
    let mut s = fresh();
    s.open_browser_tab(None, None);
    s.persist_workspace();
    let tabs = saved_tabs(&writes(&s).pop().expect("written"));
    assert_eq!(tabs[0].1.as_deref(), Some(""));
}

#[test]
fn a_saved_page_opens_when_the_restored_tab_is_shown() {
    let s = reloaded(record_with_tab(USER, Some("https://example.com/saved")));
    assert_eq!(s.browser.restored.get(USER).map(String::as_str), Some("https://example.com/saved"));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    // The poll makes the tab's pane, the next draw shows it, and the poll after that opens its page.
    let mut tx = rune::Tx::default();
    rt.state.pump_browsers(&mut tx);
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
    rt.state.pump_browsers(&mut tx);
    let tab = rt.state.browser.session.tabs.get(USER).expect("the session has the tab");
    assert_eq!(tab.url, "https://example.com/saved");
    let open = rt.state.session.sync.sent.iter().find_map(|c| match c {
        Command::RawCall { kind, payload, .. } if kind == "browser_tab_open" => Some(payload.clone()),
        _ => None,
    });
    assert_eq!(open.expect("the page was opened").get("url"), Some(&json!("https://example.com/saved")));
    assert!(rt.state.browser.restored.is_empty(), "opened once");
}

#[test]
fn a_tab_restored_without_a_page_opens_blank_and_a_saved_agent_tab_becomes_a_user_tab() {
    let s = reloaded(record_with_tab(USER, None));
    assert!(s.browser.restored.is_empty());
    let s = reloaded(record_with_tab(AGENT, Some("https://example.com/agent")));
    assert_eq!(s.browser.restored.len(), 1);
    let (label, url) = s.browser.restored.iter().next().unwrap();
    assert!(label.starts_with("tab-") && label != AGENT, "{label}");
    assert_eq!(url, "https://example.com/agent");
}

#[test]
fn closing_a_restored_tab_before_it_is_shown_forgets_its_page() {
    let mut s = reloaded(record_with_tab(USER, Some("https://example.com/saved")));
    s.ensure_browser_tab(USER);
    s.close_browser_runtime(USER);
    assert!(s.browser.restored.is_empty());
}

#[test]
fn a_restored_tab_not_shown_yet_keeps_its_saved_page_when_the_record_is_written() {
    let mut s = reloaded(record_with_tab(USER, Some("https://example.com/saved")));
    assert!(s.browser.session.tabs.get(USER).is_none(), "no session yet");
    s.open_browser_tab(None, None);
    s.persist_workspace();
    let written = writes(&s).pop().expect("written");
    let tabs = saved_tabs(&written);
    let saved = tabs.iter().find(|(id, _)| id == USER).expect("the restored tab is saved");
    assert_eq!(saved.1.as_deref(), Some("https://example.com/saved"));
}

#[test]
fn a_page_opened_right_before_quitting_is_saved_without_the_pause() {
    let mut s = fresh();
    s.open_browser_tab(None, Some("https://example.com/".into()));
    s.persist_workspace();
    let label = saved_tabs(&writes(&s).pop().unwrap())[0].0.clone();
    s.browser_navigate(&label, "https://example.com/last");
    s.flush_saves();
    assert_eq!(saved_tabs(&writes(&s).pop().unwrap())[0].1.as_deref(), Some("https://example.com/last"));
}
