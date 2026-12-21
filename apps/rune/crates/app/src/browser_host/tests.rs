use base64::Engine;
use client::link::Status;
use client::ws::{Command, Output};
use model::projects::{ProjectList, ProjectSummary};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;
use troupe_protocol::ws::WsWatchName;
use ui::browser::KeyDisposition;

use crate::State;

const CHROMIUM_BANDS: &[u8] =
    include_bytes!("../../../ui/src/browser/testdata/frame-colors.jpg");

/// Answers the newest `browser_check_local_port` so a loopback open can continue.
pub(super) fn accept_local_probe(s: &mut State, listening: bool) {
    let call = s
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_check_local_port" => {
                Some(*call)
            }
            _ => None,
        })
        .expect("local port probe");
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({ "listening": listening }))),
    });
}

pub(super) fn state_with_project() -> State {
    let mut s = State::default();
    s.apply(Output::Status(Status::Live));
    let project = ProjectSummary {
        id: "proj-1".into(),
        name: "Demo".into(),
        path: Some("/tmp/demo".into()),
        color: "#3366ff".into(),
        is_archived: false,
        is_default: true,
    };
    s.projects_step(model::projects::Event::ApplyRegistryList(
        ProjectList {
            projects: vec![project],
            default_project_id: Some("proj-1".into()),
        },
        Some("proj-1".into()),
    ));
    s.session.workspace.activate("proj-1", None);
    s.session.sync.sent.clear();
    s
}

#[test]
fn troupe_mode_opens_an_https_link_in_a_browser_tab_and_leaves_other_links() {
    let mut rt = crate::tests::runtime_with(state_with_project(), (800.0, 600.0));
    rt.update_if(|s, tx| {
        s.set_setting("linkOpenMode", json!("troupe"));
        s.open_user_link("https://example.com/docs", tx);
        true
    });
    assert!(!rt.state.browser.panes.is_empty(), "the https link opened a Troupe browser tab");
    let tabs = rt.state.browser.panes.len();
    rt.update_if(|s, tx| {
        s.open_user_link("mailto:hi@example.com", tx);
        true
    });
    assert_eq!(rt.state.browser.panes.len(), tabs, "a mailto link stays with the system browser");
    rt.update_if(|s, tx| {
        s.set_setting("linkOpenMode", json!("system"));
        s.open_user_link("https://example.com/other", tx);
        true
    });
    assert_eq!(rt.state.browser.panes.len(), tabs, "system mode does not open a Troupe browser tab");
}

#[test]
fn opening_browser_tab_and_navigating_sends_open_watch_and_decodes_frame() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("127.0.0.1:8199/test".into()));
    accept_local_probe(&mut s, true);

    let open_cmd = s.session.sync.sent.iter().find_map(|c| match c {
        Command::RawCall {
            call,
            kind,
            payload,
            ..
        } if kind == "browser_tab_open" => Some((*call, payload.clone())),
        _ => None,
    });
    let (call_id, payload) = open_cmd.expect("browser_tab_open sent");
    assert_eq!(payload["projectId"], "proj-1");
    assert_eq!(payload["url"], "http://127.0.0.1:8199/test");

    let tab_id = s.browser.focused.clone().expect("focused tab");
    s.apply(Output::Reply {
        call: call_id,
        result: Ok(Some(json!({
            "tabId": "host-tab-1",
            "tab": {
                "tabId": "host-tab-1",
                "url": "http://127.0.0.1:8199/test",
                "title": "Test Page",
                "loading": false,
                "agentControlled": false,
                "epoch": 1
            }
        }))),
    });

    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        Command::Watch {
            watch: WsWatchName::BrowserScreencast,
            scope
        } if scope == "host-tab-1"
    )));
    assert_eq!(
        s.browser
            .session
            .tabs
            .get(&tab_id)
            .map(|t| t.title.as_str()),
        Some("Test Page")
    );

    // Feed a real Chromium non-interleaved JPEG screencast frame.
    let b64 = base64::engine::general_purpose::STANDARD.encode(CHROMIUM_BANDS);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::BrowserScreencast,
        scope: "host-tab-1".into(),
        delta: json!({
            "format": "jpeg",
            "data": b64,
            "width": 1280,
            "height": 800
        }),
    });
    assert!(s.browser.panes.get(&tab_id).is_some_and(|r| r.has_frame));

    // Simulate renderer crash (`tab_closed` pushed over BrowserScreencast).
    s.apply(Output::WatchDelta {
        watch: WsWatchName::BrowserScreencast,
        scope: "host-tab-1".into(),
        delta: json!({
            "event": "tab_closed",
            "tabId": "host-tab-1"
        }),
    });
    assert!(
        s.browser
            .session
            .tabs
            .get(&tab_id)
            .is_some_and(|t| t.crashed)
    );
    assert!(s.browser.panes.get(&tab_id).is_some_and(|r| !r.has_frame));
}

#[test]
fn reconnect_reattaches_live_tabs_and_raw_events_track_agent_control() {
    let mut s = state_with_project();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-9",
            "sessionId": "sess-1",
            "projectId": "proj-1",
            "url": "http://127.0.0.1:8199/"
        }),
    });
    assert!(s.browser.control.session_drives_browser("sess-1"));
    assert!(s.browser.panes.contains_key("agent-tab-9"));
    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        Command::RawCall { kind, payload, .. }
            if kind == "browser_tab_attach" && payload["tabId"] == "agent-tab-9"
    )));

    s.apply(Output::RawEvent {
        sid: None,
        seq: 0,
        kind: "browser_stop_changed".into(),
        payload: json!({ "sessionId": "sess-1", "stopped": true }),
    });
    assert!(s.browser.control.is_session_stopped("sess-1"));

    // Drop and reconnect -> re-attaches agent-tab-9.
    s.session.sync.sent.clear();
    s.apply(Output::Status(Status::Reconnecting {
        tries: 1,
        delay_s: 1.0,
    }));
    s.apply(Output::Status(Status::Live));
    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        Command::RawCall { kind, payload, .. }
            if kind == "browser_tab_attach" && payload["tabId"] == "agent-tab-9"
    )));
}

#[test]
fn an_agent_tab_uses_the_event_project_and_falls_back_to_the_active_one() {
    let mut s = state_with_project();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-other",
            "sessionId": "sess-1",
            "projectId": "proj-2",
            "url": "https://example.com"
        }),
    });
    assert_eq!(
        s.browser.panes.get("agent-tab-other").map(|pane| pane.project_id.as_str()),
        Some("proj-2"),
        "the pane used the project on screen"
    );
    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        Command::RawCall { kind, payload, .. }
            if kind == "browser_tab_attach"
                && payload["tabId"] == "agent-tab-other"
                && payload["projectId"] == "proj-2"
    )));

    s.session.sync.sent.clear();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 2,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-here",
            "sessionId": "sess-1",
            "url": "https://example.com/here"
        }),
    });
    assert_eq!(
        s.browser.panes.get("agent-tab-here").map(|pane| pane.project_id.as_str()),
        Some("proj-1"),
        "a missing project id did not use the project on screen"
    );
    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        Command::RawCall { kind, payload, .. }
            if kind == "browser_tab_attach"
                && payload["tabId"] == "agent-tab-here"
                && payload["projectId"] == "proj-1"
    )));
}

#[test]
fn a_failed_agent_tab_attach_is_sent_again_on_the_next_open() {
    let mut s = state_with_project();
    let open = json!({
        "action": "opened",
        "tabId": "agent-tab-9",
        "sessionId": "sess-1",
        "projectId": "proj-1",
        "url": "https://example.com"
    });
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: open.clone(),
    });
    let call = s.session.sync.sent.iter().find_map(|command| match command {
        Command::RawCall { call, kind, .. } if kind == "browser_tab_attach" => Some(*call),
        _ => None,
    });
    s.apply(Output::Reply {
        call: call.expect("the first attach was not sent"),
        result: Err(troupe_protocol::ws::WsError {
            code: "closed".into(),
            message: "gone".into(),
            details: None,
        }),
    });
    assert_eq!(s.browser.panes.get("agent-tab-9").and_then(|pane| pane.host_tab_id.clone()), None);
    assert!(s.browser.session.tabs.get("agent-tab-9").is_some_and(|tab| tab.crashed));
    s.session.sync.sent.clear();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 2,
        kind: "browser_agent_tab".into(),
        payload: open,
    });
    assert_eq!(
        s.browser.panes.get("agent-tab-9").and_then(|pane| pane.host_tab_id.clone()).as_deref(),
        Some("agent-tab-9")
    );
    assert!(s.browser.session.tabs.get("agent-tab-9").is_some_and(|tab| !tab.crashed));
    assert!(s.session.sync.sent.iter().any(|command| matches!(
        command,
        Command::RawCall { kind, payload, .. }
            if kind == "browser_tab_attach" && payload["tabId"] == "agent-tab-9"
    )));
}

#[test]
fn palette_shortcut_bubbles_while_plain_keys_forward_on_browser_pane() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("https://example.com".into()));
    let tab_id = s.browser.focused.clone().unwrap();

    let mut tx = rune::Tx::default();
    let palette_key = KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            cmd: true,
            ctrl: cfg!(not(target_os = "macos")),
            ..Default::default()
        },
    };
    assert_eq!(
        s.browser_key_event(&tab_id, &palette_key, true, &mut tx),
        KeyDisposition::Bubble
    );

    let plain_a = KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods::default(),
    };
    assert_eq!(
        s.browser_key_event(&tab_id, &plain_a, true, &mut tx),
        KeyDisposition::Forward
    );
}

/// An agent tab opened through `browser_agent_tab`, with the sent queue cleared.
pub(super) fn state_with_agent_tab() -> State {
    let mut s = state_with_project();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-9",
            "sessionId": "sess-1",
            "projectId": "proj-1",
            "url": "http://127.0.0.1:8199/"
        }),
    });
    s.session.sync.sent.clear();
    s
}

pub(super) fn stop_agent(s: &mut State, stopped: bool) {
    s.apply(Output::RawEvent {
        sid: None,
        seq: 0,
        kind: "browser_stop_changed".into(),
        payload: json!({ "sessionId": "sess-1", "stopped": stopped }),
    });
    s.session.sync.sent.clear();
}

fn sent_kinds(s: &State) -> Vec<String> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind, .. } => Some(kind.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn ime_on_agent_controlled_tab_is_swallowed_until_the_agent_is_stopped() {
    let mut s = state_with_agent_tab();
    let focused = Some("browser-surface-agent-tab-9");
    let preedit = rune::Ime::Preedit("か".into(), None, Vec::new());
    let commit = rune::Ime::Commit("漢字".into());

    // Consumed (so it cannot fall through to a file editor) but never sent.
    assert!(s.browser_ime_on(focused, &preedit));
    assert!(s.browser_ime_on(focused, &commit));
    assert!(sent_kinds(&s).is_empty(), "IME reached an agent tab: {:?}", sent_kinds(&s));

    // After Stop the user may type, as in React.
    stop_agent(&mut s, true);
    assert!(s.browser_ime_on(focused, &commit));
    assert_eq!(sent_kinds(&s), vec!["browser_tab_input".to_owned()]);
}

#[test]
fn toolbar_and_editing_actions_do_nothing_on_agent_controlled_tab() {
    let mut s = state_with_agent_tab();
    let tab = "agent-tab-9";
    assert!(s.browser_read_only(tab));

    s.browser_history(tab, "back");
    s.browser_history(tab, "forward");
    s.browser_history(tab, "reload");
    s.browser_navigate(tab, "https://example.com");
    s.browser_clipboard(tab, "paste", Some("x".into()));
    s.browser_clipboard(tab, "cut", None);
    s.browser_send_input(tab, json!({ "kind": "text", "text": "x" }));
    let mut tx = rune::Tx::default();
    s.browser_context_action(tab, ui::browser::ContextAction::Reload, &mut tx);
    assert!(sent_kinds(&s).is_empty(), "agent tab was driven: {:?}", sent_kinds(&s));

    // Copying still works on a read-only tab.
    s.browser_clipboard(tab, "copy", None);
    assert_eq!(sent_kinds(&s), vec!["browser_tab_clipboard".to_owned()]);

    // Stop hands the controls to the user; the next turn takes them back.
    stop_agent(&mut s, true);
    assert!(!s.browser_read_only(tab));
    s.browser_history(tab, "back");
    s.browser_navigate(tab, "https://example.com");
    assert_eq!(
        sent_kinds(&s),
        vec!["browser_tab_history".to_owned(), "browser_tab_navigate".to_owned()]
    );
    stop_agent(&mut s, false);
    s.browser_history(tab, "reload");
    assert!(sent_kinds(&s).is_empty());
}

#[test]
fn screencast_frame_larger_than_the_pane_allows_is_refused() {
    let mut s = state_with_agent_tab();
    let tab = "agent-tab-9";
    let b64 = base64::engine::general_purpose::STANDARD.encode(CHROMIUM_BANDS);
    let frame = || Output::WatchDelta {
        watch: WsWatchName::BrowserScreencast,
        scope: tab.into(),
        delta: json!({ "format": "jpeg", "data": b64, "width": 1280, "height": 800 }),
    };

    // A 100×100 pt pane accepts at most 375 px a side: a 1280×800 frame is refused.
    s.browser.panes.get_mut(tab).unwrap().measured = (100.0, 100.0);
    s.apply(frame());
    assert!(!s.browser.panes[tab].has_frame);

    // A pane big enough for it decodes it.
    s.browser.panes.get_mut(tab).unwrap().measured = (800.0, 600.0);
    s.apply(frame());
    assert!(s.browser.panes[tab].has_frame);
}

fn raw_calls(s: &State, want: &str) -> Vec<(u64, serde_json::Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { call, kind, payload, .. } if kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_preview_shown_while_its_tab_opens_is_sent_once_the_tab_exists() {
    let mut s = state_with_project();
    assert!(s.open_embedded_browser("html-preview-0"));
    s.browser_show_preview("html-preview-0", "tok", 0);
    // A Reload while the open is on its way is kept, not dropped.
    s.browser_show_preview("html-preview-0", "tok", 1);
    let opens = raw_calls(&s, "browser_tab_open");
    assert_eq!(opens.len(), 1, "one open");
    assert_eq!(opens[0].1["url"], "about:blank", "the client never names the preview's own-port URL");
    assert!(raw_calls(&s, "browser_tab_navigate").is_empty());

    s.apply(Output::Reply { call: opens[0].0, result: Ok(Some(json!({ "tabId": "host-tab-9" }))) });
    let navs = raw_calls(&s, "browser_tab_navigate");
    assert_eq!(navs.len(), 1);
    assert_eq!(navs[0].1["tabId"], "host-tab-9");
    assert_eq!(navs[0].1["preview"], json!({ "token": "tok", "reload": 1 }));
    assert!(navs[0].1.get("url").is_none());

    // With the tab open, a Show navigates at once.
    s.browser_show_preview("html-preview-0", "tok", 2);
    let navs = raw_calls(&s, "browser_tab_navigate");
    assert_eq!(navs.len(), 2);
    assert_eq!(navs[1].1["preview"]["reload"], 2);
}

#[test]
fn a_tab_opened_for_a_pane_that_closed_meanwhile_is_closed() {
    let mut s = state_with_project();
    assert!(s.open_embedded_browser("html-preview-0"));
    s.browser_show_preview("html-preview-0", "tok", 0);
    let (call, _) = raw_calls(&s, "browser_tab_open")[0].clone();
    s.close_browser_runtime("html-preview-0");
    assert!(raw_calls(&s, "browser_tab_close").is_empty(), "no host tab id yet");

    s.apply(Output::Reply { call, result: Ok(Some(json!({ "tabId": "host-tab-orphan" }))) });
    let closes = raw_calls(&s, "browser_tab_close");
    assert_eq!(closes.len(), 1, "the unclaimed tab is closed");
    assert_eq!(closes[0].1["tabId"], "host-tab-orphan");
    assert_eq!(closes[0].1["projectId"], "proj-1");
    assert!(raw_calls(&s, "browser_tab_navigate").is_empty());
    assert!(s.browser.closed_opening.is_empty());
}

#[test]
fn a_url_typed_while_the_tab_opens_is_not_dropped() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("127.0.0.1:8199/a".into()));
    accept_local_probe(&mut s, true);
    let tab = s.browser.focused.clone().expect("tab");
    s.browser_navigate(&tab, "127.0.0.1:8199/b");
    accept_local_probe(&mut s, true);
    let opens = raw_calls(&s, "browser_tab_open");
    assert_eq!(opens.len(), 1);
    s.apply(Output::Reply { call: opens[0].0, result: Ok(Some(json!({ "tabId": "host-tab-2" }))) });
    let navs = raw_calls(&s, "browser_tab_navigate");
    assert_eq!(navs.len(), 1);
    assert_eq!(navs[0].1["url"], "http://127.0.0.1:8199/b");
}
