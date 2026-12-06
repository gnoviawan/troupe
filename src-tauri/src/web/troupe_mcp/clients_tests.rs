use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, SystemTime};

use super::*;

fn local(name: &str) -> Caller {
    Caller {
        name: Some(name.to_string()),
        version: Some("1.0".to_string()),
        transport: Transport::Local,
        address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    }
}

fn remote(name: &str, last: u8) -> Caller {
    Caller {
        name: Some(name.to_string()),
        version: None,
        transport: Transport::Remote,
        address: Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, last))),
    }
}

#[test]
fn one_app_is_one_entry_however_often_it_calls() {
    let registry = Registry::default();
    let start = SystemTime::now();
    registry.seen_at(&local("claude-code"), start);
    registry.called_at(&local("Claude-Code"), "list_threads", None, true, start);
    registry.called_at(
        &local("claude-code"),
        "start_thread",
        Some("chat-1".to_string()),
        false,
        start + Duration::from_secs(1),
    );

    let clients = registry.clients_at(start + Duration::from_secs(2));
    assert_eq!(clients.len(), 1);
    let client = &clients[0];
    assert_eq!(client.name, "claude-code");
    assert_eq!(client.transport, Transport::Local);
    assert_eq!(client.address, None, "a local app shows no address");
    assert_eq!(client.tool_calls, 2);
    assert_eq!(client.last_tool.as_deref(), Some("start_thread"));
    assert!(client.active);

    let activity = registry.activity();
    assert_eq!(activity.len(), 2);
    assert_eq!(activity[0].tool, "start_thread", "newest first");
    assert_eq!(activity[0].thread_id.as_deref(), Some("chat-1"));
    assert!(!activity[0].ok);
}

#[test]
fn remote_apps_are_told_apart_by_address() {
    let registry = Registry::default();
    registry.seen(&remote("ChatGPT", 1));
    registry.seen(&remote("ChatGPT", 2));
    registry.seen(&local("ChatGPT"));
    let clients = registry.clients();
    assert_eq!(clients.len(), 3);
    assert!(clients
        .iter()
        .any(|client| client.address.as_deref() == Some("10.0.0.2")));
}

#[test]
fn an_app_goes_quiet_after_the_active_window() {
    let registry = Registry::default();
    let start = SystemTime::now();
    registry.seen_at(&local("cursor"), start);
    let later = start + ACTIVE_WINDOW + Duration::from_secs(1);
    assert!(!registry.clients_at(later)[0].active);
}

#[test]
fn names_are_cleaned_and_missing_ones_are_labelled() {
    let registry = Registry::default();
    let mut caller = local("  evil\u{1b}[31mname  ");
    registry.seen(&caller);
    caller.name = None;
    registry.seen(&caller);
    let names: Vec<String> = registry.clients().into_iter().map(|c| c.name).collect();
    assert!(names.contains(&"evil[31mname".to_string()), "{names:?}");
    assert!(names.contains(&UNNAMED_CLIENT.to_string()), "{names:?}");

    let long = "x".repeat(500);
    registry.seen(&local(&long));
    assert!(registry
        .clients()
        .iter()
        .all(|client| client.name.chars().count() <= 64));
}

#[test]
fn the_lists_stay_bounded() {
    let registry = Registry::default();
    let start = SystemTime::now();
    for index in 0..(MAX_CLIENTS + 5) {
        let at = start + Duration::from_secs(index as u64);
        registry.called_at(
            &local(&format!("app-{index}")),
            "list_projects",
            None,
            true,
            at,
        );
    }
    let clients = registry.clients_at(start);
    assert_eq!(clients.len(), MAX_CLIENTS);
    assert!(
        !clients.iter().any(|client| client.name == "app-0"),
        "the app seen longest ago is dropped"
    );
    for _ in 0..MAX_ACTIVITY {
        registry.called(&local("busy"), "list_threads", None, true);
    }
    assert_eq!(registry.activity().len(), MAX_ACTIVITY);
}

#[test]
fn forgetting_an_app_drops_it_and_its_activity() {
    let registry = Registry::default();
    registry.called(&local("claude-code"), "list_threads", None, true);
    registry.called(&local("cursor"), "list_threads", None, true);
    let id = registry
        .clients()
        .into_iter()
        .find(|client| client.name == "cursor")
        .map(|client| client.id)
        .expect("cursor listed");
    assert!(registry.forget(&id));
    assert!(!registry.forget(&id));
    assert_eq!(registry.clients().len(), 1);
    assert!(registry
        .activity()
        .iter()
        .all(|entry| entry.client_name == "claude-code"));
}

#[test]
fn activity_fields_are_bounded_and_dropped_apps_leave_no_rows() {
    let registry = Registry::default();
    let long = "t".repeat(10_000);
    registry.called(&local("big"), &long, Some(long.clone()), true);
    let entry = &registry.activity()[0];
    assert!(entry.tool.chars().count() <= 128);
    assert!(entry
        .thread_id
        .as_ref()
        .is_some_and(|id| id.chars().count() <= 128));

    let start = SystemTime::now();
    let registry = Registry::default();
    registry.called_at(&local("first"), "list_projects", None, true, start);
    for index in 0..MAX_CLIENTS {
        registry.called_at(
            &local(&format!("app-{index}")),
            "list_threads",
            None,
            true,
            start + Duration::from_secs(1 + index as u64),
        );
    }
    assert!(
        registry
            .activity()
            .iter()
            .all(|entry| entry.client_name != "first"),
        "the dropped app's rows go with it"
    );
}

#[test]
fn names_that_clean_to_the_same_text_are_one_app() {
    let registry = Registry::default();
    registry.seen(&local("cursor"));
    registry.seen(&local("cursor\u{7}"));
    registry.seen(&local("  Cursor "));
    assert_eq!(registry.clients().len(), 1);
}

#[test]
fn invisible_format_characters_are_dropped_from_names_and_ids() {
    let registry = Registry::default();
    registry.called(
        &local("cur\u{202E}sor\u{200B}"),
        "list\u{2066}_threads",
        Some("chat\u{FEFF}-1".into()),
        true,
    );
    assert_eq!(registry.clients()[0].name, "cursor");
    let entry = &registry.activity()[0];
    assert_eq!(entry.tool, "list_threads");
    assert_eq!(entry.thread_id.as_deref(), Some("chat-1"));
}
