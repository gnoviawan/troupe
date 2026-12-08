use client::http::HttpError;
use serde_json::{Value, json};

use crate::settings_troupe_mcp::McpFetch;
use crate::tests::{loaded, present, runtime_with, tap};

const HELPER: &str = "/home/u/.troupe/bin/troupe mcp";

fn redraw(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn words(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn says(rt: &rune::Runtime<crate::State>, needle: &str) -> bool {
    words(rt).iter().any(|w| w.contains(needle))
}

fn sent(rt: &rune::Runtime<crate::State>) -> Vec<(String, Option<Value>)> {
    rt.state.troupe_mcp.sent.clone()
}

fn status(enabled: bool, same_computer: bool, can_change: bool, with_client: bool) -> Value {
    let clients = if with_client {
        json!([{ "id": "client-1", "name": "claude-code", "version": "2.4.1", "transport": "local", "address": null,
                 "firstSeenMs": 0, "lastSeenMs": 60000, "active": true, "toolCalls": 2, "lastTool": "get_thread_status" }])
    } else {
        json!([])
    };
    let activity = if with_client {
        json!([
            { "atMs": 60000, "clientId": "client-1", "clientName": "claude-code", "tool": "get_thread_status", "threadId": "chat-7", "ok": true },
            { "atMs": 0, "clientId": "client-1", "clientName": "claude-code", "tool": "list_projects", "threadId": null, "ok": true }
        ])
    } else {
        json!([])
    };
    json!({
        "enabled": enabled, "allowApprovals": false, "port": 47821, "path": "/mcp",
        "local": { "port": if enabled { json!(47821) } else { Value::Null }, "fellBack": false, "error": null, "helperCommand": HELPER },
        "clients": clients, "activity": activity, "canChange": can_change, "sameComputer": same_computer
    })
}

fn open_page() -> rune::Runtime<crate::State> {
    let mut rt = runtime_with(loaded(), (1280.0, 3200.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-mcp");
    assert!(says(&rt, "Loading Troupe MCP…"));
    assert_eq!(
        sent(&rt).last().map(|(p, _)| p.as_str()),
        Some("/host/troupe-mcp")
    );
    rt
}

/// The tag of the read sent last.
fn latest(rt: &rune::Runtime<crate::State>) -> McpFetch {
    McpFetch::Read(rt.state.troupe_mcp.reads_sent)
}

/// The latest read's reply.
fn answer(rt: &mut rune::Runtime<crate::State>, value: Value) {
    let tag = latest(rt);
    reply(rt, tag, value);
}

fn reply(rt: &mut rune::Runtime<crate::State>, tag: McpFetch, value: Value) {
    rt.state.troupe_mcp_fetched(tag, Ok(value));
    redraw(rt);
}

#[test]
fn off_by_default_and_the_switch_turns_it_on() {
    let mut rt = open_page();
    answer(&mut rt, status(false, true, true, false));
    assert!(says(&rt, "Let other AI apps use Troupe"));
    assert!(says(&rt, "Turn on Troupe MCP, then connect an AI."));
    assert!(says(&rt, "Off"));
    assert!(says(
        &rt,
        "Turn on Troupe MCP to get the prompt for your AI."
    ));
    assert!(!says(&rt, "Connect yourself"), "no prompt while off");
    tap(&mut rt, "setting-troupe-mcp-enabled-switch");
    assert_eq!(
        sent(&rt).last(),
        Some(&(
            "/host/troupe-mcp/settings".to_owned(),
            Some(json!({ "enabled": true }))
        ))
    );
    assert_eq!(rt.state.troupe_mcp.saving, 1);
}

#[test]
fn on_this_computer_it_shows_the_local_url_apps_activity_and_a_token_free_prompt() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, true));
    assert!(says(&rt, "http://127.0.0.1:47821/mcp"));
    assert!(says(&rt, "Listening on this computer"));
    assert!(says(&rt, "claude-code"));
    assert!(says(&rt, "1 active"));
    assert!(says(&rt, "Verified · claude-code listed your projects at"));
    let prompt = words(&rt)
        .into_iter()
        .find(|w| w.starts_with("Connect yourself"))
        .expect("the prompt shows");
    assert!(prompt.contains(HELPER));
    assert!(!prompt.to_lowercase().contains("token"));

    tap(&mut rt, "client-toggle");
    redraw(&mut rt);
    assert!(says(&rt, "Checked status"));
    assert!(says(&rt, "chat-7"));
    tap(&mut rt, "client-forget");
    assert!(sent(&rt).contains(&(
        "/host/troupe-mcp/clients/forget".to_owned(),
        Some(json!({ "clientId": "client-1" }))
    )));
}

#[test]
fn a_remote_viewer_sees_view_only_and_the_url_prompt() {
    let mut rt = open_page();
    rt.state.server = "https://troupe.example".into();
    answer(&mut rt, status(true, false, false, false));
    assert!(says(&rt, "View only on this device."));
    assert!(says(&rt, "TROUPE_TOKEN"));
    assert!(says(&rt, "https://troupe.example/mcp"));
    assert!(!says(&rt, HELPER));
    let before = sent(&rt).len();
    tap(&mut rt, "setting-troupe-mcp-enabled-switch");
    assert_eq!(sent(&rt).len(), before, "a view-only switch sends nothing");
}

#[test]
fn a_refused_change_turns_the_page_view_only() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    rt.state.troupe_mcp_update(json!({ "enabled": false }));
    rt.state.troupe_mcp_fetched(
        McpFetch::Change,
        Err(HttpError::Refused {
            code: "FORBIDDEN".into(),
            message: "write routes are localhost-only".into(),
            status: 200,
        }),
    );
    redraw(&mut rt);
    assert!(rt.state.troupe_mcp.view_only());
    assert!(says(&rt, "View only on this device."));
}

#[test]
fn a_failed_change_stays_on_screen_through_a_background_read() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    rt.state
        .troupe_mcp_update(json!({ "allowApprovals": true }));
    rt.state.troupe_mcp_fetched(
        McpFetch::Change,
        Err(HttpError::Refused {
            code: "NOT_SAVED".into(),
            message: "The change is on now but was not saved.".into(),
            status: 200,
        }),
    );
    answer(&mut rt, status(true, true, true, false));
    assert!(says(&rt, "The change is on now but was not saved."));
}

#[test]
fn a_read_that_allows_changes_again_lifts_the_view_only_latch() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    rt.state.troupe_mcp_update(json!({ "enabled": false }));
    rt.state.troupe_mcp_fetched(
        McpFetch::Change,
        Err(HttpError::Refused {
            code: "FORBIDDEN".into(),
            message: "view only".into(),
            status: 200,
        }),
    );
    assert!(rt.state.troupe_mcp.view_only());
    rt.state.troupe_mcp_reload();
    answer(&mut rt, status(true, true, true, false));
    assert!(!rt.state.troupe_mcp.view_only());
    let before = sent(&rt).len();
    tap(&mut rt, "setting-troupe-mcp-enabled-switch");
    assert_eq!(sent(&rt).len(), before + 1, "the switch sends again");
}

#[test]
fn a_read_sent_before_a_refused_change_keeps_the_view_only_latch() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    let refuse = |rt: &mut rune::Runtime<crate::State>| {
        rt.state.troupe_mcp_update(json!({ "enabled": false }));
        rt.state.troupe_mcp_fetched(
            McpFetch::Change,
            Err(HttpError::Refused {
                code: "FORBIDDEN".into(),
                message: "view only".into(),
                status: 200,
            }),
        );
    };
    // A read goes out, then a change is refused while it is in flight.
    rt.state.troupe_mcp_reload();
    let older = rt.state.troupe_mcp.reads_sent;
    refuse(&mut rt);
    // Replies can come back out of order: a read sent after the refusal
    // answers first, and lifts the latch.
    rt.state.troupe_mcp_reload();
    answer(&mut rt, status(true, true, true, false));
    assert!(
        !rt.state.troupe_mcp.view_only(),
        "a read sent after the refusal lifts the latch"
    );
    // Refused again; the read sent before both refusals answers last.
    refuse(&mut rt);
    reply(
        &mut rt,
        McpFetch::Read(older),
        status(true, true, true, false),
    );
    assert!(
        rt.state.troupe_mcp.view_only(),
        "an older read does not lift the latch"
    );
}

#[test]
fn settings_the_host_could_not_save_offer_save_again() {
    let mut rt = open_page();
    let mut unsaved = status(true, true, true, false);
    unsaved["notSaved"] = json!("disk full");
    answer(&mut rt, unsaved);
    assert!(says(
        &rt,
        "were not saved, so they reset when Troupe restarts: disk full"
    ));
    tap(&mut rt, "troupe-mcp-save-again");
    assert_eq!(
        sent(&rt).last(),
        Some(&("/host/troupe-mcp/settings".to_owned(), Some(json!({}))))
    );
}

#[test]
fn save_again_shows_next_to_the_error_of_a_change_that_was_not_saved() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    rt.state
        .troupe_mcp_update(json!({ "allowApprovals": true }));
    rt.state.troupe_mcp_fetched(
        McpFetch::Change,
        Err(HttpError::Refused {
            code: "NOT_SAVED".into(),
            message: "The change is on now but was not saved.".into(),
            status: 200,
        }),
    );
    let mut unsaved = status(true, true, true, false);
    unsaved["allowApprovals"] = json!(true);
    unsaved["notSaved"] = json!("disk full");
    answer(&mut rt, unsaved);
    assert!(says(&rt, "The change is on now but was not saved."));
    tap(&mut rt, "troupe-mcp-save-again");
    assert_eq!(
        sent(&rt).last(),
        Some(&("/host/troupe-mcp/settings".to_owned(), Some(json!({}))))
    );
}

#[test]
fn a_failed_read_offers_try_again() {
    let mut rt = open_page();
    rt.state.troupe_mcp_fetched(
        latest(&rt),
        Err(HttpError::Refused {
            code: "CAPABILITY_UNAVAILABLE".into(),
            message: "Troupe MCP is not available on this host.".into(),
            status: 200,
        }),
    );
    redraw(&mut rt);
    assert!(says(&rt, "Troupe MCP is not available on this host."));
    assert!(present(&rt, "troupe-mcp-retry"));
    tap(&mut rt, "troupe-mcp-retry");
    assert_eq!(
        sent(&rt).last().map(|(p, _)| p.as_str()),
        Some("/host/troupe-mcp")
    );
}

#[test]
fn the_shown_page_reads_again_every_five_seconds_and_a_hidden_one_does_not() {
    let mut rt = open_page();
    answer(&mut rt, status(true, true, true, false));
    let reads = |rt: &rune::Runtime<crate::State>| {
        sent(rt)
            .iter()
            .filter(|(p, _)| p == "/host/troupe-mcp")
            .count()
    };
    let first = reads(&rt);
    let due = rt.state.troupe_mcp.next_read.expect("a next read is due");
    rt.state.now = due;
    let next = rt.state.troupe_mcp_tick(due);
    assert_eq!(reads(&rt), first + 1);
    assert_eq!(
        next,
        Some(due + model::settings::troupe_mcp::REFRESH_SECS),
        "the next read is five seconds on"
    );

    tap(&mut rt, "page-about");
    let later = rt.state.troupe_mcp.next_read.expect("due") + 10.0;
    rt.state.now = later;
    rt.state.troupe_mcp.reading = false;
    assert_eq!(rt.state.troupe_mcp_tick(later), None);
    assert_eq!(reads(&rt), first + 1, "a hidden page does not poll");
}

#[test]
fn losing_the_server_after_a_good_load_shows_try_again_and_clears_listening() {
    let mut rt = open_page();
    rt.state.server = "http://127.0.0.1:8343".into();
    answer(&mut rt, status(true, false, true, false));
    assert!(says(&rt, "Listening on this server"));

    rt.state.troupe_mcp_reload();
    rt.state.troupe_mcp_fetched(
        latest(&rt),
        Err(HttpError::Network("Failed to fetch".into())),
    );
    redraw(&mut rt);

    assert!(!says(&rt, "Failed to fetch"));
    assert!(says(&rt, "Could not reach Troupe"));
    assert!(present(&rt, "troupe-mcp-retry"));
    assert!(!says(&rt, "Listening on this server"));
    assert!(says(&rt, "Server unreachable"));

    tap(&mut rt, "troupe-mcp-retry");
    answer(&mut rt, status(true, false, true, false));
    assert!(says(&rt, "Listening on this server"));
    assert!(!says(&rt, "Could not reach Troupe"));
}
