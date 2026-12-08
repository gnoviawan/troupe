use model::editor::html_preview::Shown;
use model::editor::{Event, Read, sha256_hex};
use serde_json::{Value, json};

use super::HtmlFetch;
use crate::State;

const PATH: &str = "/w/site/index.html";

/// A state with the site project active and `index.html` open and loaded.
fn opened() -> State {
    let mut s = State::default();
    let project: model::projects::Project = serde_json::from_value(
        json!({ "id": "site", "name": "site", "color": "blue", "path": "/w/site" }),
    )
    .expect("project");
    s.projects.store.projects.push(project);
    s.projects.store.active_project_id = "site".into();
    s.editors.open(PATH, None);
    let read = Read {
        content: "<p>a</p>".into(),
        modified_at: 1.0,
        content_hash: Some(sha256_hex("<p>a</p>")),
    };
    s.editors.step(Event::Loaded {
        path: PATH.into(),
        result: Ok(read),
    });
    s.editors.effects.clear();
    s
}

fn shown(s: &State, paths: &[&str]) {
    let mut now = s.html_previews.shown_now.borrow_mut();
    now.clear();
    now.extend(paths.iter().map(|p| (*p).to_owned()));
}

#[test]
fn an_html_file_opens_as_split_and_its_drawn_preview_gets_a_session_and_a_browser_pane() {
    let mut s = opened();
    assert_eq!(s.editors.html_mode(PATH), Some(ui::editor::HtmlMode::Split));
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let preview = s
        .html_previews
        .previews
        .get(PATH)
        .expect("a session for the drawn preview");
    let tab = preview.tab.clone();
    // No server in a test: the open fails at once and the pane says so.
    assert_eq!(preview.session.shown(), Shown::Failed);
    assert!(s.browser.panes.get(&tab).is_some_and(|rt| rt.embedded));
    // The workspace's tab reconciling leaves the embedded pane alone.
    s.workspace.files.open.clear();
    let mut tx = rune::Tx::default();
    s.pump_browsers(&mut tx);
    assert!(s.browser.panes.contains_key(&tab));
    // Not drawn any more (closed, hidden, or switched to Source): the session and pane go.
    shown(&s, &[]);
    s.pump_html_previews(1.0);
    assert!(s.html_previews.previews.is_empty());
    assert!(!s.browser.panes.contains_key(&tab));
}

#[test]
fn a_preview_with_no_project_or_no_loaded_file_opens_nothing() {
    let mut s = opened();
    s.projects.store.active_project_id = String::new();
    shown(&s, &[PATH, "/w/site/other.html"]);
    s.pump_html_previews(0.0);
    assert!(s.html_previews.previews.is_empty());
    assert!(s.browser.panes.is_empty());
}

#[test]
fn a_late_open_reply_for_a_preview_that_went_away_is_dropped() {
    let mut s = opened();
    let tag = HtmlFetch::Open {
        path: PATH.into(),
        tab: "html-preview-0".into(),
        generation: 0,
    };
    s.html_preview_replied(tag, Ok(json!({ "token": "t", "entry": "index.html" })));
    assert!(s.html_previews.previews.is_empty());
    s.html_preview_replied(HtmlFetch::Close, Ok(Value::Null));
}

#[test]
fn an_open_reply_for_an_earlier_instance_of_the_preview_does_not_fail_the_new_one() {
    let mut s = opened();
    s.host = None;
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let first = s
        .html_previews
        .previews
        .get(PATH)
        .map(|p| p.tab.clone())
        .expect("preview");
    shown(&s, &[]);
    s.pump_html_previews(1.0);
    shown(&s, &[PATH]);
    s.pump_html_previews(2.0);
    let second = s
        .html_previews
        .previews
        .get(PATH)
        .map(|p| p.tab.clone())
        .expect("preview");
    assert_ne!(first, second);
    // Without a server the replacement's own open failed at once; put it back in the
    // state a pending open leaves it in (generation 0, Opening).
    s.html_previews
        .previews
        .get_mut(PATH)
        .expect("preview")
        .session = model::editor::html_preview::Session::new().0;
    assert_eq!(
        s.html_previews.previews[PATH].session.shown(),
        Shown::Opening
    );
    // The old instance's late failure is not this preview's.
    s.html_preview_replied(
        HtmlFetch::Open {
            path: PATH.into(),
            tab: first,
            generation: 0,
        },
        Err(client::http::HttpError::Network("gone".into())),
    );
    assert_eq!(
        s.html_previews.previews[PATH].session.shown(),
        Shown::Opening
    );
    // The same failure for the current instance does fail it.
    s.html_preview_replied(
        HtmlFetch::Open {
            path: PATH.into(),
            tab: second,
            generation: 0,
        },
        Err(client::http::HttpError::Network("gone".into())),
    );
    assert_eq!(
        s.html_previews.previews[PATH].session.shown(),
        Shown::Failed
    );
}

#[test]
fn an_open_preview_polls_its_host_console_and_keeps_entries_in_order() {
    use client::ws::{Command, Output};

    let mut s = opened();
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let tab = s.html_previews.previews[PATH].tab.clone();
    s.browser
        .panes
        .get_mut(&tab)
        .expect("embedded pane")
        .host_tab_id = Some("host-tab".into());
    s.browser
        .panes
        .get_mut(&tab)
        .expect("embedded pane")
        .console_next_poll = 0.0;
    s.pump_html_previews(1.0);

    let (call, payload) = s
        .sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall {
                call,
                kind,
                payload,
            } if kind == "browser_tab_console" => Some((*call, payload.clone())),
            _ => None,
        })
        .expect("console poll sent");
    assert_eq!(payload["tabId"], "host-tab");
    assert_eq!(payload["cursor"], 0);
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({
            "entries": [
                { "seq": 1, "epoch": 1, "level": "log", "text": "ready" },
                { "seq": 2, "epoch": 2, "level": "error", "text": "boom" }
            ],
            "cursor": 2,
            "more": false,
            "dropped": 0
        }))),
    });
    let rt = &s.browser.panes[&tab];
    assert_eq!(
        rt.console
            .iter()
            .map(|e| (e.seq, e.level.as_str(), e.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "log", "ready"), (2, "error", "boom")]
    );
    assert_eq!(rt.console_cursor, 2);

    s.pump_html_previews(2.0);
    let payload = s
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind, payload, .. } if kind == "browser_tab_console" => {
                Some(payload.clone())
            }
            _ => None,
        })
        .last()
        .expect("second poll");
    assert_eq!(payload["cursor"], 2);
}

#[test]
fn showing_the_preview_again_clears_the_console_and_the_bar_toggle_opens() {
    let mut s = opened();
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let tab = s.html_previews.previews[PATH].tab.clone();
    let rt = s.browser.panes.get_mut(&tab).expect("embedded pane");
    rt.host_tab_id = Some("host-tab".into());
    rt.console.push(crate::browser_host::BrowserConsoleEntry {
        seq: 1,
        epoch: Some(1),
        level: "log".into(),
        text: "old".into(),
        source: None,
    });
    rt.console_cursor = 1;
    s.browser_show_preview(&tab, "token", 2);
    let rt = &s.browser.panes[&tab];
    assert!(rt.console.is_empty());
    assert_eq!(
        rt.console_cursor, 1,
        "the host log's seq never resets: keeping the cursor is what clears the reload"
    );

    assert!(!s.html_previews.previews[PATH].console_open);
    s.html_preview_toggle_console(PATH);
    assert!(s.html_previews.previews[PATH].console_open);
}

#[test]
fn a_console_reply_from_before_a_reload_is_dropped() {
    use client::ws::{Command, Output};

    let mut s = opened();
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let tab = s.html_previews.previews[PATH].tab.clone();
    {
        let rt = s.browser.panes.get_mut(&tab).expect("embedded pane");
        rt.host_tab_id = Some("host-tab".into());
        rt.console_next_poll = 0.0;
    }
    s.pump_html_previews(1.0);
    let call = s
        .sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_console" => Some(*call),
            _ => None,
        })
        .expect("console poll sent");
    // The user reloads before the host answers: the old page's entries must not
    // refill the console the reload cleared.
    s.browser_show_preview(&tab, "token", 2);
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({
            "entries": [{ "seq": 1, "epoch": 1, "level": "log", "text": "stale" }],
            "cursor": 1,
            "more": false,
            "dropped": 0
        }))),
    });
    assert!(s.browser.panes[&tab].console.is_empty());
    assert_eq!(
        s.browser.panes[&tab].console_cursor, 0,
        "a dropped reply moves no cursor"
    );
}

#[test]
fn unread_entries_of_the_document_a_reload_replaces_never_reappear() {
    use client::ws::{Command, Output};

    let mut s = opened();
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let tab = s.html_previews.previews[PATH].tab.clone();
    s.browser
        .panes
        .get_mut(&tab)
        .expect("embedded pane")
        .host_tab_id = Some("host-tab".into());
    let push_view = |s: &mut State, epoch: u64| {
        s.apply(Output::WatchDelta {
            watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
            scope: "host-tab".into(),
            delta: json!({
                "event": "tab_updated",
                "tabId": "host-tab",
                "tab": {
                    "tabId": "host-tab",
                    "url": "http://127.0.0.1/preview/token/index.html",
                    "title": "",
                    "loading": true,
                    "agentControlled": false,
                    "epoch": epoch
                }
            }),
        });
    };
    let console_call = |s: &State, position| {
        s.sync
            .sent
            .iter()
            .filter_map(|c| match c {
                Command::RawCall { call, kind, .. } if kind == "browser_tab_console" => Some(*call),
                _ => None,
            })
            .nth(position)
            .expect("console poll sent")
    };
    push_view(&mut s, 1);

    // The reload clears the panel and starts a navigation. This poll is issued
    // after that start, while the host still reads the replaced document.
    s.browser_show_preview(&tab, "token", 2);
    s.request_browser_console(&tab);
    s.apply(Output::Reply {
        call: console_call(&s, 0),
        result: Ok(Some(json!({
            "entries": [{ "seq": 1, "epoch": 1, "level": "warn", "text": "old unread" }],
            "cursor": 1,
            "more": false,
            "dropped": 0
        }))),
    });
    assert!(
        s.browser.panes[&tab].console.is_empty(),
        "the replaced document's unread entry stays out"
    );
    assert_eq!(
        s.browser.panes[&tab].console_cursor, 1,
        "its host log position is still consumed"
    );

    // The host reports the new document commit (epoch 2); its messages show.
    push_view(&mut s, 2);
    s.request_browser_console(&tab);
    s.apply(Output::Reply {
        call: console_call(&s, 1),
        result: Ok(Some(json!({
            "entries": [{ "seq": 2, "epoch": 2, "level": "log", "text": "new document" }],
            "cursor": 2,
            "more": false,
            "dropped": 0
        }))),
    });
    assert_eq!(
        s.browser.panes[&tab]
            .console
            .iter()
            .map(|e| (e.seq, e.text.as_str()))
            .collect::<Vec<_>>(),
        [(2, "new document")]
    );
}

/// The `position`-th `kind` call sent so far.
fn nth_call(s: &State, kind: &str, position: usize) -> u64 {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            client::ws::Command::RawCall { call, kind: k, .. } if k == kind => Some(*call),
            _ => None,
        })
        .nth(position)
        .unwrap_or_else(|| panic!("{kind} call {position} sent"))
}

/// A preview pane with a host tab and no document epoch reported yet.
fn preview_with_unknown_epoch() -> (State, String) {
    let mut s = opened();
    shown(&s, &[PATH]);
    s.pump_html_previews(0.0);
    let tab = s.html_previews.previews[PATH].tab.clone();
    s.browser
        .panes
        .get_mut(&tab)
        .expect("embedded pane")
        .host_tab_id = Some("host-tab".into());
    (s, tab)
}

fn console_reply(s: &mut State, position: usize, entries: Value, cursor: u64) {
    let call = nth_call(s, "browser_tab_console", position);
    s.apply(client::ws::Output::Reply {
        call,
        result: Ok(Some(
            json!({ "entries": entries, "cursor": cursor, "more": false, "dropped": 0 }),
        )),
    });
}

fn console_texts(s: &State, tab: &str) -> Vec<(u64, String)> {
    s.browser.panes[tab]
        .console
        .iter()
        .map(|e| (e.seq, e.text.clone()))
        .collect()
}

#[test]
fn a_reload_with_no_known_epoch_hides_the_replaced_document_until_the_navigate_commits() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    let navigate = nth_call(&s, "browser_tab_navigate", 0);

    // Before the commit the host still reads the replaced document.
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([{ "seq": 1, "epoch": 1, "level": "warn", "text": "old unread" }]),
        1,
    );
    assert!(
        console_texts(&s, &tab).is_empty(),
        "nothing tells the replaced document apart yet"
    );
    assert_eq!(s.browser.panes[&tab].console_cursor, 1);

    s.apply(client::ws::Output::Reply {
        call: navigate,
        result: Ok(Some(json!({}))),
    });
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 2, "epoch": 2, "level": "log", "text": "new" }]),
        2,
    );
    assert_eq!(console_texts(&s, &tab), [(2, "new".to_owned())]);
}

#[test]
fn after_a_commit_with_no_epoch_seen_only_the_newest_document_shows() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    let navigate = nth_call(&s, "browser_tab_navigate", 0);
    s.apply(client::ws::Output::Reply {
        call: navigate,
        result: Ok(Some(json!({}))),
    });

    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([
            { "seq": 1, "epoch": 1, "level": "warn", "text": "old unread" },
            { "seq": 2, "epoch": 2, "level": "log", "text": "new" }
        ]),
        2,
    );
    assert_eq!(console_texts(&s, &tab), [(2, "new".to_owned())]);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 3, "epoch": 2, "level": "log", "text": "more" }]),
        3,
    );
    assert_eq!(
        console_texts(&s, &tab),
        [(2, "new".to_owned()), (3, "more".to_owned())]
    );
}

#[test]
fn a_newer_document_before_the_navigate_reply_ends_the_wait() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([{ "seq": 1, "epoch": 1, "level": "warn", "text": "old unread" }]),
        1,
    );
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 2, "epoch": 2, "level": "log", "text": "new" }]),
        2,
    );
    assert_eq!(console_texts(&s, &tab), [(2, "new".to_owned())]);
}

fn fail_navigate(s: &mut State, position: usize) {
    let navigate = nth_call(s, "browser_tab_navigate", position);
    s.apply(client::ws::Output::Reply {
        call: navigate,
        result: Err(troupe_protocol::ws::WsError {
            code: "not_found".into(),
            message: "the preview session is closed".into(),
            details: None,
        }),
    });
}

/// A `tab_updated` of the preview host tab at `url` and document `epoch`.
fn push_view(s: &mut State, url: &str, epoch: u64) {
    s.apply(client::ws::Output::WatchDelta {
        watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
        scope: "host-tab".into(),
        delta: json!({
            "event": "tab_updated",
            "tabId": "host-tab",
            "tab": { "tabId": "host-tab", "url": url, "title": "", "loading": false, "agentControlled": false, "epoch": epoch }
        }),
    });
}

#[test]
fn a_failed_reload_navigate_shows_the_held_entries_of_the_page_that_stayed() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([{ "seq": 1, "epoch": 1, "level": "log", "text": "held" }]),
        1,
    );
    assert!(console_texts(&s, &tab).is_empty());
    fail_navigate(&mut s, 0);
    assert_eq!(console_texts(&s, &tab), [(1, "held".to_owned())]);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 2, "epoch": 1, "level": "log", "text": "still here" }]),
        2,
    );
    assert_eq!(
        console_texts(&s, &tab),
        [(1, "held".to_owned()), (2, "still here".to_owned())]
    );
}

#[test]
fn a_failed_reload_with_a_known_epoch_shows_that_document_again() {
    let (mut s, tab) = preview_with_unknown_epoch();
    push_view(&mut s, "http://127.0.0.1:1/preview/token/index.html?r=1", 1);
    s.browser_show_preview(&tab, "token", 2);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([{ "seq": 1, "epoch": 1, "level": "log", "text": "held" }]),
        1,
    );
    assert!(console_texts(&s, &tab).is_empty());
    fail_navigate(&mut s, 0);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 2, "epoch": 1, "level": "log", "text": "later" }]),
        2,
    );
    assert_eq!(
        console_texts(&s, &tab),
        [(1, "held".to_owned()), (2, "later".to_owned())]
    );
}

#[test]
fn a_new_document_entry_polled_before_the_commit_shows_once_its_tab_view_arrives() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    let navigate = nth_call(&s, "browser_tab_navigate", 0);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        0,
        json!([{ "seq": 1, "epoch": 2, "level": "log", "text": "new" }]),
        1,
    );
    s.apply(client::ws::Output::Reply {
        call: navigate,
        result: Ok(Some(json!({}))),
    });
    assert!(
        console_texts(&s, &tab).is_empty(),
        "nothing yet tells which document epoch 2 is"
    );
    push_view(&mut s, "http://127.0.0.1:1/preview/token/index.html?r=2", 2);
    assert_eq!(console_texts(&s, &tab), [(1, "new".to_owned())]);
    s.request_browser_console(&tab);
    console_reply(
        &mut s,
        1,
        json!([{ "seq": 2, "epoch": 2, "level": "log", "text": "more" }]),
        2,
    );
    assert_eq!(
        console_texts(&s, &tab),
        [(1, "new".to_owned()), (2, "more".to_owned())]
    );
}

#[test]
fn an_older_reload_failing_after_a_newer_one_committed_leaves_no_load_error() {
    let (mut s, tab) = preview_with_unknown_epoch();
    s.browser_show_preview(&tab, "token", 2);
    s.browser_show_preview(&tab, "token", 3);
    let newer = nth_call(&s, "browser_tab_navigate", 1);
    s.apply(client::ws::Output::Reply {
        call: newer,
        result: Ok(Some(json!({}))),
    });
    assert!(s.browser.session.tabs[&tab].load_error.is_none());
    fail_navigate(&mut s, 0);
    assert!(
        s.browser.session.tabs[&tab].load_error.is_none(),
        "reload B stays successful"
    );

    // A failure of the current generation still shows.
    s.browser_show_preview(&tab, "token", 4);
    fail_navigate(&mut s, 2);
    let error = s.browser.session.tabs[&tab]
        .load_error
        .clone()
        .expect("current reload's failure");
    assert_eq!(error.code, "not_found");
    assert_eq!(error.message, "the preview session is closed");
}
