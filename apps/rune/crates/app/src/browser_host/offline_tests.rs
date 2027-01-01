//! The dev-server offline page: a closed loopback port never opens Chromium,
//! Retry toasts while it stays closed, and a later probe reloads the page.

use client::ws::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::tests::{accept_local_probe, state_with_project};
use crate::State;

fn probe_calls(s: &State) -> Vec<(u64, serde_json::Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall {
                call,
                kind,
                payload,
                ..
            } if kind == "browser_check_local_port" => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn open_calls(s: &State) -> usize {
    s.session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::RawCall { kind, .. } if kind == "browser_tab_open"))
        .count()
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn a_closed_local_port_shows_the_offline_page_and_does_not_open_a_tab() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("localhost:9".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let probes = probe_calls(&s);
    assert_eq!(probes.len(), 1);
    assert_eq!(probes[0].1["port"], 9);
    assert_eq!(open_calls(&s), 0, "a closed port must not open Chromium");

    accept_local_probe(&mut s, false);
    let error = s.browser.session.tabs[&tab]
        .load_error
        .clone()
        .expect("offline");
    assert_eq!(error.code, "ERR_CONNECTION_REFUSED");
    assert_eq!(error.host, "localhost:9");
    assert_eq!(error.port, Some(9));
    assert!(
        error
            .message
            .contains("No local server is listening on port 9")
    );
    assert_eq!(open_calls(&s), 0);

    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let text = words(&rt).join("\n");
    assert!(text.contains("Cannot connect to localhost:9"), "{text}");
    assert!(
        text.contains("Waiting for port 9. Reloads automatically when ready."),
        "{text}"
    );
    assert!(text.contains("Open terminal"), "{text}");
    assert!(text.contains("Retry"), "{text}");
    assert!(
        text.contains("ERR_CONNECTION_REFUSED · 127.0.0.1:9"),
        "{text}"
    );
}

#[test]
fn retry_toasts_while_the_port_is_closed_and_a_later_probe_opens_the_tab() {
    let mut s = state_with_project();
    s.now = 1.0;
    s.open_browser_tab(None, Some(":3000".into()));
    let tab = s.browser.focused.clone().expect("tab");
    accept_local_probe(&mut s, false);
    assert!(s.browser.session.tabs[&tab].load_error.is_some());

    s.session.sync.sent.clear();
    s.browser_retry_offline(&tab);
    assert_eq!(probe_calls(&s).len(), 1);
    accept_local_probe(&mut s, false);
    let toast = s
        .toasts
        .visible()
        .iter()
        .map(|t| t.title.clone())
        .collect::<Vec<_>>();
    assert_eq!(toast, vec!["Port 3000 is still not responding.".to_owned()]);
    assert!(s.browser.session.tabs[&tab].load_error.is_some());
    assert_eq!(open_calls(&s), 0);

    s.session.sync.sent.clear();
    s.browser.visible_now.borrow_mut().insert(tab.clone());
    s.now = 10.0;
    let mut tx = rune::Tx::default();
    s.pump_browsers(&mut tx);
    assert_eq!(
        probe_calls(&s).len(),
        1,
        "the visible page probes again after 2s"
    );
    accept_local_probe(&mut s, true);
    assert!(s.browser.session.tabs[&tab].load_error.is_none());
    assert_eq!(open_calls(&s), 1);
    let open = s.session.sync.sent.iter().find_map(|c| match c {
        Command::RawCall { kind, payload, .. } if kind == "browser_tab_open" => {
            Some(payload.clone())
        }
        _ => None,
    });
    assert_eq!(open.expect("open")["url"], "http://localhost:3000");
}

#[test]
fn a_listening_port_opens_at_once_and_a_public_url_does_not_probe() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("https://example.com".into()));
    assert!(
        probe_calls(&s).is_empty(),
        "a public url is not a local port"
    );
    assert_eq!(open_calls(&s), 1);
}

#[test]
fn ctrl_l_focuses_the_address_bar_only_while_a_browser_tab_is_active() {
    let mut s = state_with_project();
    let ev = KeyEvent {
        key: Key::Command('l'),
        mods: Mods {
            ctrl: true,
            cmd: true,
            ..Default::default()
        },
    };
    assert!(
        !crate::keys::on_key(&mut s, &ev, &mut rune::Tx::default()),
        "no browser tab"
    );

    s.open_browser_tab(None, Some("https://example.com".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let mut handled = false;
    rt.update(|s, tx| handled = crate::keys::on_key(s, &ev, tx));
    assert!(handled, "Ctrl+L is claimed while a browser tab is active");
    rt.frame(0.05);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(
        focused.as_deref(),
        Some(format!("browser-url-input-{tab}").as_str()),
        "the address bar takes focus"
    );
}

#[test]
fn the_page_surface_claims_ctrl_l_instead_of_forwarding_it() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("https://example.com".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let key = KeyEvent {
        key: Key::Command('l'),
        mods: Mods {
            ctrl: true,
            ..Default::default()
        },
    };
    assert_eq!(
        s.browser_key_event(&tab, &key, true, &mut rune::Tx::default()),
        ui::browser::KeyDisposition::Handled
    );
}

#[test]
fn an_older_probe_cannot_mark_a_newer_url_offline() {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("localhost:9".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let first = probe_calls(&s)[0].0;
    s.browser_navigate(&tab, "https://example.com/ok");
    s.apply(Output::Reply {
        call: first,
        result: Ok(Some(json!({ "listening": false }))),
    });
    assert!(
        s.browser.session.tabs[&tab].load_error.is_none(),
        "the public url stays"
    );
    assert_eq!(s.browser.session.tabs[&tab].url, "https://example.com/ok");
    assert_eq!(open_calls(&s), 1, "the public navigation opened a tab");
}

#[test]
fn a_host_update_for_the_old_page_does_not_replace_the_offline_url() {
    let mut s = state_with_project();
    s.now = 1.0;
    s.open_browser_tab(None, Some("https://example.com".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let open = s
        .session.sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_open" => Some(*call),
            _ => None,
        })
        .expect("open");
    s.apply(Output::Reply {
        call: open,
        result: Ok(Some(json!({
            "tabId": "host-tab-1",
            "tab": {
                "tabId": "host-tab-1",
                "url": "https://example.com",
                "title": "Example",
                "loading": false,
                "agentControlled": false,
                "epoch": 1
            }
        }))),
    });
    s.session.sync.sent.clear();
    s.browser_navigate(&tab, "localhost:9");
    accept_local_probe(&mut s, false);
    assert_eq!(s.browser.session.tabs[&tab].url, "http://localhost:9");

    let push = |s: &mut State, loading: bool| {
        s.apply(Output::WatchDelta {
            watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
            scope: "host-tab-1".into(),
            delta: json!({
                "event": "tab_updated",
                "tab": {
                    "tabId": "host-tab-1",
                    "url": "https://example.com",
                    "title": "Example",
                    "loading": loading,
                    "agentControlled": false,
                    "epoch": 2
                }
            }),
        });
    };
    push(&mut s, false);
    push(&mut s, true);
    assert_eq!(
        s.browser.session.tabs[&tab].url, "http://localhost:9",
        "the host's previous page must not replace the offline address"
    );
    assert!(s.browser.session.tabs[&tab].load_error.is_some());
    assert_eq!(
        s.browser.panes[&tab].url_edit.text, "http://localhost:9",
        "the address bar keeps the typed port"
    );

    s.session.sync.sent.clear();
    s.browser.visible_now.borrow_mut().insert(tab.clone());
    s.now = 10.0;
    let mut tx = rune::Tx::default();
    s.pump_browsers(&mut tx);
    accept_local_probe(&mut s, true);
    let nav = s.session.sync.sent.iter().find_map(|c| match c {
        Command::RawCall { kind, payload, .. } if kind == "browser_tab_navigate" => {
            Some(payload["url"].as_str().unwrap_or("").to_owned())
        }
        _ => None,
    });
    assert_eq!(nav.as_deref(), Some("http://localhost:9"));
}

fn offline_on_example(s: &mut State) -> String {
    s.now = 1.0;
    s.open_browser_tab(None, Some("https://example.com".into()));
    let tab = s.browser.focused.clone().expect("tab");
    let open = s
        .session.sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_open" => Some(*call),
            _ => None,
        })
        .expect("open");
    s.apply(Output::Reply {
        call: open,
        result: Ok(Some(json!({
            "tabId": "host-tab-1",
            "tab": {
                "tabId": "host-tab-1",
                "url": "https://example.com",
                "title": "Example",
                "loading": false,
                "agentControlled": false,
                "epoch": 1
            }
        }))),
    });
    s.session.sync.sent.clear();
    s.browser_navigate(&tab, "localhost:9");
    accept_local_probe(s, false);
    tab
}

#[test]
fn back_from_the_offline_page_returns_to_the_previous_address() {
    let mut s = state_with_project();
    let tab = offline_on_example(&mut s);
    s.session.sync.sent.clear();
    s.browser_history(&tab, "back");
    assert_eq!(s.browser.session.tabs[&tab].url, "https://example.com");
    assert!(s.browser.session.tabs[&tab].load_error.is_none());
    let kinds: Vec<_> = s
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind, payload, .. } => Some((
                kind.clone(),
                payload["url"].as_str().unwrap_or("").to_owned(),
                payload["action"].as_str().unwrap_or("").to_owned(),
            )),
            _ => None,
        })
        .collect();
    assert!(
        kinds.iter().any(|(k, url, _)| *k == "browser_tab_navigate" && url == "https://example.com"),
        "back restores the previous page: {kinds:?}"
    );
    assert!(
        kinds.iter().all(|(k, _, action)| !(*k == "browser_tab_history" && action == "back")),
        "back does not walk the host history past that page: {kinds:?}"
    );
}

#[test]
fn a_new_host_navigation_leaves_the_offline_page() {
    let mut s = state_with_project();
    let tab = offline_on_example(&mut s);
    s.apply(Output::WatchDelta {
        watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
        scope: "host-tab-1".into(),
        delta: json!({
            "event": "tab_updated",
            "tab": {
                "tabId": "host-tab-1",
                "url": "https://landed.example/next",
                "title": "Next",
                "loading": false,
                "agentControlled": false,
                "epoch": 3
            }
        }),
    });
    assert_eq!(s.browser.session.tabs[&tab].url, "https://landed.example/next");
    assert!(s.browser.session.tabs[&tab].load_error.is_none());
    assert_eq!(s.browser.panes[&tab].url_edit.text, "https://landed.example/next");
}
