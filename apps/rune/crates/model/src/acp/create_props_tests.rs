//! Property test for which registry MCP servers a new chat takes, from 75b9b6dc9 (#2729, #2744)
//! (#3012, P1.2i).

use proptest::prelude::*;
use serde_json::{Value, json};

use super::select_mcp_servers;
use crate::acp::types::Object;

/// One registry entry: its name is its index, so each one is told apart in the output.
#[derive(Clone, Debug)]
struct Entry {
    enabled: Option<bool>,
    /// `None` is a missing `type`, which reads as stdio.
    transport: Option<&'static str>,
}

fn entry() -> impl Strategy<Value = Entry> {
    (
        proptest::option::of(any::<bool>()),
        proptest::option::of(prop_oneof![Just("stdio"), Just("http"), Just("sse")]),
    )
        .prop_map(|(enabled, transport)| Entry { enabled, transport })
}

/// The agent's known capabilities: `None` while they're pending, else which of HTTP and SSE
/// it takes (`None` for a flag it doesn't mention).
fn capabilities() -> impl Strategy<Value = Option<(Option<bool>, Option<bool>)>> {
    proptest::option::of((
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
    ))
}

fn registry(entries: &[Entry]) -> Vec<Object> {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut o = Object::new();
            o.insert("name".into(), json!(format!("s{i}")));
            if let Some(enabled) = e.enabled {
                o.insert("enabled".into(), json!(enabled));
            }
            if let Some(kind) = e.transport {
                o.insert("type".into(), json!(kind));
            }
            o
        })
        .collect()
}

proptest! {
    /// From 75b9b6dc9 (#2729): a chat started from the launcher dropped enabled HTTP or SSE
    /// servers its agent can't take without a word. Every enabled server now either goes to the
    /// agent or is named as skipped, never both, in registry order. Disabled servers go nowhere.
    /// stdio always goes; HTTP and SSE go while capabilities are pending, or when the agent
    /// advertises that transport.
    #[test]
    fn every_enabled_server_is_sent_or_named_as_skipped(
        entries in proptest::collection::vec(entry(), 0..8),
        caps in capabilities(),
    ) {
        let caps_value = caps.map(|(http, sse)| {
            let mut mcp = Object::new();
            if let Some(http) = http { mcp.insert("http".into(), json!(http)); }
            if let Some(sse) = sse { mcp.insert("sse".into(), json!(sse)); }
            json!({ "mcpCapabilities": mcp })
        });
        let (servers, skipped) = select_mcp_servers(&registry(&entries), caps_value.as_ref());

        let mut want_sent = Vec::new();
        let mut want_skipped = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if e.enabled == Some(false) {
                continue;
            }
            let transport = e.transport.unwrap_or("stdio");
            let takes = match (transport, caps) {
                ("stdio", _) | (_, None) => true,
                ("http", Some((http, _))) => http == Some(true),
                (_, Some((_, sse))) => sse == Some(true),
            };
            if takes {
                want_sent.push((format!("s{i}"), transport));
            } else {
                want_skipped.push(format!("s{i}"));
            }
        }
        let sent: Vec<(String, &str)> = servers
            .iter()
            .map(|s| (s["name"].as_str().unwrap_or_default().to_owned(), s["type"].as_str().unwrap_or_default()))
            .collect();
        prop_assert_eq!(&sent, &want_sent);
        prop_assert_eq!(&skipped, &want_skipped);
        for server in &servers {
            prop_assert!(server.get("name").is_some_and(Value::is_string), "{:?}", server);
        }
    }
}
