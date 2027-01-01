use client::http::HttpError;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use super::{CatalogFetch, CatalogStatus, overflow};
use crate::State;
use crate::tests::{loaded, present, runtime_at, runtime_with, tap};
use model::settings::mcp_catalog::{Block, Search};

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn sent(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    rt.state.mcp_ui.posted.iter().filter(|(p, _)| p.starts_with(prefix)).map(|(p, _)| p.clone()).collect()
}

fn row(name: &str, state: &str) -> Value {
    json!({ "name": name, "title": null, "description": format!("{name} does things"), "version": "1.0.0", "status": "active", "state": state, "reason": null, "defaultOption": null, "repositoryUrl": null, "hasIcon": false })
}

fn page(names: &[&str], next: Option<&str>, total: u64) -> Value {
    json!({ "items": names.iter().map(|n| row(n, "installable")).collect::<Vec<_>>(), "nextCursor": next, "total": total, "updatedAt": "2026-11-26T10:00:00Z", "sample": false })
}

fn status() -> Value {
    json!({ "updatedAt": "2026-11-26T10:00:00Z", "sample": false, "servers": 3, "sync": { "state": "idle" } })
}

fn answer(rt: &mut Runtime<State>, tag: CatalogFetch, result: Result<Value, HttpError>) {
    edit(rt, move |s| s.catalog_fetched(tag, result));
}

fn generation(rt: &Runtime<State>) -> u64 {
    rt.state.mcp_ui.catalog.generation
}

fn opened() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    edit(&mut rt, |s| s.open_settings(Some(crate::settings_mcp::PAGE)));
    rt
}

#[test]
fn the_page_searches_the_catalog_and_reads_its_status() {
    let mut rt = opened();
    assert_eq!(sent(&rt, "/mcp-catalog/search"), ["/mcp-catalog/search?limit=50"]);
    assert_eq!(sent(&rt, "/mcp-catalog/status").len(), 1);
    assert!(present(&rt, "catalog-loading"));
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: false }, Ok(page(&["io.github/alpha", "io.github/beta", "com.x/gamma"], None, 3)));
    answer(&mut rt, CatalogFetch::Status(1), Ok(status()));
    for name in ["io.github/alpha", "io.github/beta", "com.x/gamma"] {
        assert!(present(&rt, &format!("catalog-{name}")), "a card for {name}");
    }
    assert!(present(&rt, "mcp-catalog-sync"));
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 1, "a catalog the rows match is not searched again");
}

#[test]
fn install_waits_for_the_server_list_and_never_for_a_project() {
    let mut s = loaded();
    s.session.projects.store.projects.clear();
    s.session.projects.store.active_project_id.clear();
    let mut rt = runtime_with(s, (1280.0, 800.0));
    edit(&mut rt, |s| s.open_settings(Some(crate::settings_mcp::PAGE)));
    assert_eq!(rt.state.catalog_block(), Some(Block::Loading));
    assert!(present(&rt, "install-block"));
    edit(&mut rt, |s| s.session.chat.acp.mcp_servers_loaded = true);
    assert_eq!(rt.state.catalog_block(), None);
    assert!(!present(&rt, "install-block"));
}

#[test]
fn a_device_that_only_watches_gets_no_working_install_and_the_reason() {
    let mut rt = opened();
    edit(&mut rt, |s| s.session.chat.acp.mcp_servers_loaded = true);
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: false }, Ok(page(&["io.github/alpha"], None, 1)));
    let install_off = |rt: &Runtime<State>| {
        let install = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("install"));
        install.expect("the card's Install").disabled
    };
    assert!(!install_off(&rt));
    edit(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
    assert!(install_off(&rt));
    let words = "This connection can't make changes on the host, so it can't install servers.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(words)));
}

#[test]
fn typing_searches_after_the_debounce_and_an_older_answer_is_dropped() {
    let mut rt = opened();
    let first = generation(&rt);
    edit(&mut rt, |s| s.mcp_ui.catalog.query = TextEdit::new("git hub"));
    edit(&mut rt, |s| {
        let now = s.now;
        s.catalog_tick(now);
    });
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 1, "nothing before the debounce");
    edit(&mut rt, |s| {
        s.now += 0.3;
        let now = s.now;
        s.catalog_tick(now);
    });
    assert_eq!(sent(&rt, "/mcp-catalog/search").last().map(String::as_str), Some("/mcp-catalog/search?query=git%20hub&limit=50"));
    answer(&mut rt, CatalogFetch::Search { generation: first, query: String::new(), append: false }, Ok(page(&["old/one"], None, 1)));
    assert!(rt.state.mcp_ui.catalog.search.shown().is_none(), "the first search's answer came too late");
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: "git hub".into(), append: false }, Ok(page(&["io.github/hub"], None, 1)));
    assert!(present(&rt, "catalog-io.github/hub"));
}

#[test]
fn a_search_lost_with_its_link_is_sent_again() {
    let mut rt = opened();
    edit(&mut rt, |s| s.connect(crate::host::Host::quiet()));
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 1, "the link itself asks nothing of the catalog");
    edit(&mut rt, |s| {
        let now = s.now;
        s.catalog_tick(now);
        s.catalog_tick(now);
    });
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 2, "one new search for the lost one");
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: false }, Ok(page(&["io.github/alpha"], None, 1)));
    edit(&mut rt, |s| {
        s.connect(crate::host::Host::quiet());
        let now = s.now;
        s.catalog_tick(now);
    });
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 2, "answered rows stay through a new link");
}

#[test]
fn nine_words_ask_for_fewer_without_a_request() {
    let mut rt = opened();
    edit(&mut rt, |s| s.mcp_ui.catalog.query = TextEdit::new("a b c d e f g h i"));
    edit(&mut rt, |s| {
        let now = s.now;
        s.catalog_tick(now);
        s.now += 0.3;
        let now = s.now;
        s.catalog_tick(now);
    });
    assert_eq!(rt.state.mcp_ui.catalog.search, Search::TooManyTerms);
    assert_eq!(sent(&rt, "/mcp-catalog/search").len(), 1);
    assert!(present(&rt, "too-many"));
}

#[test]
fn load_more_appends_the_next_page() {
    let mut rt = opened();
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: false }, Ok(page(&["a/one", "a/two"], Some("c2"), 3)));
    tap(&mut rt, "load-more");
    assert_eq!(sent(&rt, "/mcp-catalog/search").last().map(String::as_str), Some("/mcp-catalog/search?cursor=c2&limit=50"));
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: true }, Ok(page(&["a/three"], None, 3)));
    let rows: Vec<String> = rt.state.mcp_ui.catalog.search.shown().unwrap().rows.iter().map(|r| r.name.clone()).collect();
    assert_eq!(rows, ["a/one", "a/two", "a/three"]);
    assert!(!present(&rt, "load-more"));
}

#[test]
fn a_refused_sync_change_puts_the_switch_back_and_says_why() {
    let mut rt = opened();
    answer(&mut rt, CatalogFetch::Status(1), Ok(status()));
    assert!(present(&rt, "mcp-catalog-sync-switch"));
    // The switch sits under the cards, below the fold of an 800 px window.
    edit(&mut rt, |s| s.catalog_set_sync(false));
    let body = rt.state.mcp_ui.posted.iter().rfind(|(p, _)| p == "/mcp-catalog/sync").map(|(_, b)| b.clone());
    assert_eq!(body, Some(json!({ "enabled": false })));
    assert!(matches!(rt.state.mcp_ui.catalog.status, CatalogStatus::Ready { requested: Some(false), .. }));
    let refused = HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "no".into() };
    answer(&mut rt, CatalogFetch::Sync(2), Err(refused));
    assert!(matches!(rt.state.mcp_ui.catalog.status, CatalogStatus::Ready { requested: None, .. }));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Only the host can change catalog sync."));
}

#[test]
fn a_sync_change_in_flight_does_not_wake_every_frame() {
    let mut rt = opened();
    answer(&mut rt, CatalogFetch::Status(1), Ok(status()));
    edit(&mut rt, |s| s.catalog_set_sync(false));
    let wake = {
        let s = &mut rt.state;
        s.now += 120.0;
        let now = s.now;
        s.catalog_tick(now)
    };
    assert_eq!(wake, None, "a past status read is not a wake while the sync change is out");
    answer(&mut rt, CatalogFetch::Sync(2), Ok(status()));
    let now = rt.state.now;
    rt.state.catalog_tick(now);
    assert_eq!(sent(&rt, "/mcp-catalog/status").len(), 2, "the status is read once the switch settles");
    let wake = rt.state.catalog_tick(now).expect("the next poll is due");
    assert!(wake > now, "the next status read is in the future");
}

#[test]
fn the_search_keeps_two_hundred_characters() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.mcp_ui.catalog.query = TextEdit::new("x".repeat(199));
        s.mcp_ui.catalog.query.insert("abc");
        s.catalog_query_changed();
    });
    let text = &rt.state.mcp_ui.catalog.query.text;
    assert_eq!(text.chars().count(), 200);
    assert_eq!(text, &format!("{}a", "x".repeat(199)));
}

#[test]
fn an_overflow_drops_what_went_in_before_the_caret() {
    assert_eq!(overflow("abcdef", 4, 4), Some(2..4));
    assert_eq!(overflow("abcd", 4, 4), None);
    assert_eq!(overflow("éé€", 7, 2), Some(4..7));
    assert_eq!(overflow("éé€", 4, 2), Some(2..4));
    assert_eq!(overflow("abcdef", 0, 4), Some(4..6));
}

/// The card that says when the catalog was synced arrives late and changes height. It sits under everything else, so the
/// search box and the cards never move while someone aims at them.
#[test]
fn the_sync_card_arrives_without_moving_the_search_the_list_or_the_paging() {
    let mut rt = opened();
    let g = generation(&rt);
    answer(&mut rt, CatalogFetch::Search { generation: g, query: String::new(), append: false }, Ok(page(&["a/one", "a/two"], Some("c2"), 3)));
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
    };
    let keys = ["catalog-search", "mcp-catalog-scroll", "paging"];
    for _ in 0..30 {
        rt.frame(0.05);
    }
    let before = keys.map(|key| rect(&rt, key));
    answer(&mut rt, CatalogFetch::Status(1), Ok(status()));
    for _ in 0..30 {
        rt.frame(0.05);
    }
    let sync = rect(&rt, "catalog-source");
    for (key, before) in keys.iter().zip(before) {
        let now = rect(&rt, key);
        assert_eq!(now, before, "{key} stays where it was");
        assert!(now[1] + now[3] <= sync[1], "{key} is above the source card: {now:?} {sync:?}");
    }
}
