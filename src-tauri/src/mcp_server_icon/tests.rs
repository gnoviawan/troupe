use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::http::{header, HeaderMap};
use axum::routing::get;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use parking_lot::Mutex;
use url::Url;

use super::cache::IconStore;
use super::sources::{data_uri, Fetchers};
use super::{
    resolve_with, McpServerIconQuery, McpServerIconSource, McpServerIconsRequest, MAX_SERVERS,
};
use crate::mcp_catalog::icon::{IconClient, Lookup, Policy};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn png_uri() -> String {
    format!("data:image/png;base64,{}", B64.encode(PNG))
}

/// Fetchers that answer every favicon with a PNG and count the calls.
fn counting() -> (Fetchers, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let favicon_calls = Arc::clone(&calls);
    (
        Fetchers {
            declared: Arc::new(|_| Box::pin(async { None })),
            registry: Arc::new(|_| Box::pin(async { None })),
            favicon: Arc::new(move |_| {
                favicon_calls.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Some(png_uri()) })
            }),
        },
        calls,
    )
}

fn memory_store() -> IconStore {
    IconStore::new(None, Arc::new(std::time::SystemTime::now))
}

fn query(id: &str, url: &str) -> McpServerIconQuery {
    serde_json::from_value(serde_json::json!({ "id": id, "type": "http", "url": url })).unwrap()
}

#[tokio::test]
async fn every_id_answers_and_identical_servers_share_one_lookup() {
    let (fetchers, calls) = counting();
    let request = McpServerIconsRequest {
        servers: vec![
            query("a", "https://example.com/mcp"),
            query("b", "https://example.com/other"),
            query("local", "http://127.0.0.1:29979/mcp"),
        ],
        theme: Default::default(),
    };
    let reply = resolve_with(request, &memory_store(), &fetchers).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "a and b share one lookup");
    assert_eq!(reply.icons.len(), 3);
    for id in ["a", "b"] {
        let icon = reply.icons[id].as_ref().expect(id);
        assert_eq!(icon.source, McpServerIconSource::Origin);
        assert_eq!(icon.data_uri, png_uri());
    }
    assert_eq!(reply.icons["local"], None);
}

#[tokio::test]
async fn a_cached_answer_fetches_nothing() {
    let (fetchers, calls) = counting();
    let store = memory_store();
    let request = || McpServerIconsRequest {
        servers: vec![query("a", "https://example.com/mcp")],
        theme: Default::default(),
    };
    let first = resolve_with(request(), &store, &fetchers).await;
    let second = resolve_with(request(), &store, &fetchers).await;
    assert_eq!(first, second);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn servers_past_the_cap_answer_null() {
    let (fetchers, _) = counting();
    let servers = (0..MAX_SERVERS + 2)
        .map(|i| query(&format!("s{i}"), &format!("https://s{i}.example.com/mcp")))
        .collect();
    let reply = resolve_with(
        McpServerIconsRequest {
            servers,
            theme: Default::default(),
        },
        &memory_store(),
        &fetchers,
    )
    .await;
    assert_eq!(reply.icons.len(), MAX_SERVERS + 2);
    assert!(reply.icons[&format!("s{}", MAX_SERVERS - 1)].is_some());
    assert_eq!(reply.icons[&format!("s{MAX_SERVERS}")], None);
}

#[test]
fn a_query_cannot_carry_headers_env_or_tokens() {
    let query: McpServerIconQuery = serde_json::from_value(serde_json::json!({
        "id": "a",
        "name": "Wonder",
        "type": "http",
        "url": "https://mcp.example.com/mcp",
        "headers": [{ "name": "Authorization", "value": "Bearer sentinel-secret" }],
        "env": [{ "name": "API_KEY", "value": "sentinel-secret" }],
        "accessToken": "sentinel-secret"
    }))
    .unwrap();
    assert!(!format!("{query:?}").contains("sentinel-secret"));
}

#[test]
fn the_reply_is_keyed_by_id_with_null_for_no_icon() {
    let reply = super::McpServerIconsReply {
        icons: [
            (
                "a".to_string(),
                Some(super::McpServerIcon {
                    data_uri: png_uri(),
                    source: McpServerIconSource::Registry,
                }),
            ),
            ("b".to_string(), None),
        ]
        .into_iter()
        .collect(),
    };
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        serde_json::json!({
            "icons": { "a": { "dataUri": png_uri(), "source": "registry" }, "b": null }
        })
    );
}

/// The declared-icon client sends no credentials: no `Authorization`, no
/// cookie, nothing but an `Accept` for images. The production policy only
/// reaches public https hosts, so this one allows the loopback test server.
#[tokio::test]
async fn a_declared_icon_is_fetched_without_credentials() {
    let seen: Arc<Mutex<Option<HeaderMap>>> = Arc::default();
    let record = Arc::clone(&seen);
    let app = axum::Router::new().route(
        "/icon.png",
        get(move |headers: HeaderMap| {
            *record.lock() = Some(headers);
            async { ([(header::CONTENT_TYPE, "image/png")], PNG) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await });

    let lookup: Lookup =
        Arc::new(|_| Box::pin(async { Ok(vec!["127.0.0.1".parse::<IpAddr>().unwrap()]) }));
    let policy = Policy {
        scheme: "http",
        allows: |ip| ip.is_loopback(),
    };
    let client = IconClient::new(policy, lookup).unwrap();
    let icon = client
        .fetch(&Url::parse(&format!("http://icons.test:{port}/icon.png")).unwrap())
        .await
        .expect("icon");
    assert_eq!(data_uri(&icon), png_uri());

    let headers = seen.lock().clone().expect("request seen");
    for name in [
        header::AUTHORIZATION,
        header::COOKIE,
        header::PROXY_AUTHORIZATION,
    ] {
        assert!(headers.get(&name).is_none(), "{name} was sent");
    }
}
