use std::collections::BTreeMap;

use serde_json::json;

use super::{Icons, normalize, parsed, request_body, uri_for};

#[test]
fn names_normalize_the_way_agents_mangle_them() {
    assert_eq!(normalize("Wonder"), "wonder");
    assert_eq!(normalize("HeliPod Local"), "helipod_local");
    assert_eq!(normalize("mcp.linear.app"), "mcp_linear_app");
    assert_eq!(normalize("A/B"), "a_b");
}

#[test]
fn a_tool_server_matches_one_configured_server() {
    let icons = BTreeMap::from([
        ("w".into(), Some("data:image/png;base64,QQ".into())),
        ("h".into(), None),
    ]);
    let servers = [("w", "Wonder"), ("h", "Helipod")];
    assert_eq!(
        uri_for(&servers, &icons, "wonder"),
        Some("data:image/png;base64,QQ")
    );
    assert_eq!(
        uri_for(&servers, &icons, "Wonder"),
        Some("data:image/png;base64,QQ")
    );
    assert_eq!(uri_for(&servers, &icons, "Helipod"), None);
    assert_eq!(uri_for(&servers, &icons, "missing"), None);
}

#[test]
fn two_servers_that_normalize_the_same_get_no_icon() {
    let icons = BTreeMap::from([
        ("a".into(), Some("data:image/png;base64,QQ".into())),
        ("b".into(), Some("data:image/png;base64,Qg".into())),
    ]);
    let servers = [("a", "Heli Pod"), ("b", "heli_pod")];
    assert_eq!(uri_for(&servers, &icons, "heli_pod"), None);
}

#[test]
fn the_request_carries_no_headers_and_echoes_server_info() {
    let server = json!({
        "id": "lin",
        "type": "http",
        "name": "Linear",
        "url": "https://mcp.linear.app/mcp",
        "headers": [{ "name": "Authorization", "value": "Bearer secret" }],
        "env": { "TOKEN": "secret" },
        "catalog": { "name": "io.linear/mcp" },
    })
    .as_object()
    .cloned()
    .unwrap();
    let mut info = BTreeMap::new();
    info.insert("lin".into(), json!({ "websiteUrl": "https://linear.app" }));
    let body = request_body(std::slice::from_ref(&server), &info, true);
    let text = body.to_string();
    assert!(!text.contains("secret"), "{text}");
    assert!(!text.contains("Authorization"), "{text}");
    assert!(!text.contains("headers"), "{text}");
    assert_eq!(body["theme"], "dark");
    assert_eq!(body["servers"][0]["id"], "lin");
    assert_eq!(body["servers"][0]["type"], "http");
    assert_eq!(body["servers"][0]["catalogName"], "io.linear/mcp");
    assert_eq!(
        body["servers"][0]["serverInfo"]["websiteUrl"],
        "https://linear.app"
    );
    assert!(body["servers"][0].get("url").is_some());
}

#[test]
fn a_failed_ask_waits_before_it_retries() {
    let mut icons = Icons::default();
    let list = "lin|http|https://mcp.linear.app|";
    assert!(icons.due(list, 10.0));
    icons.fingerprint = list.to_owned();
    assert!(!icons.due(list, 10.0), "an ask in flight is not sent again");
    icons.note_failure(list, 10.0);
    assert!(icons.fingerprint.is_empty());
    assert!(!icons.due(list, 14.0), "the same list waits out the retry");
    assert_eq!(icons.next_retry(), Some(15.0));
    assert!(
        icons.due(list, 15.0),
        "five seconds later the list is asked again"
    );
    assert!(icons.due("other", 11.0), "a different list does not wait");
}

#[test]
fn a_reply_keeps_a_miss_as_none() {
    let data = json!({
        "icons": {
            "lin": { "dataUri": "data:image/png;base64,QQ", "source": "origin" },
            "local": null
        }
    });
    let icons = parsed(&data).unwrap();
    assert_eq!(
        icons.get("lin").and_then(|u| u.as_deref()),
        Some("data:image/png;base64,QQ")
    );
    assert_eq!(icons.get("local"), Some(&None));
    assert!(parsed(&json!({})).is_none());
}
