use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{HeaderMap, Method, Request};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;

const LOOPBACK: &str = "127.0.0.1:50000";
const LAN: &str = "192.168.1.9:50000";

fn flags(allow_remote_writes: bool, shared_live_writes_denied: bool) -> WriteFlags {
    WriteFlags {
        allow_remote_writes,
        shared_live_writes_denied,
    }
}

async fn send(
    token_gated: bool,
    write_flags: WriteFlags,
    peer: &str,
    bearer: bool,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let peer: SocketAddr = peer.parse().expect("peer");
    let router = troupe_mcp_settings_router::<()>(McpRouteState {
        token_gated,
        write_flags,
        web_auth: None,
    })
    .layer(MockConnectInfo(peer));
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .expect("request");
    if bearer {
        request.extensions_mut().insert(BearerVerified);
    }
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), 200, "refusals are HTTP 200 envelopes");
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).expect("json")
}

fn code(reply: &Value) -> &str {
    reply["code"].as_str().unwrap_or("")
}

#[tokio::test]
async fn a_gated_host_needs_the_token_even_to_read() {
    let open = flags(false, false);
    let reply = send(true, open, LOOPBACK, false, Method::GET, STATUS_ROUTE, None).await;
    assert_eq!(code(&reply), "FORBIDDEN");
    // Admitted: this test binary never installs the host, so the service
    // itself answers.
    let reply = send(true, open, LAN, true, Method::GET, STATUS_ROUTE, None).await;
    assert_eq!(code(&reply), "CAPABILITY_UNAVAILABLE");
    let reply = send(
        false,
        open,
        LOOPBACK,
        false,
        Method::GET,
        STATUS_ROUTE,
        None,
    )
    .await;
    assert_eq!(code(&reply), "CAPABILITY_UNAVAILABLE");
    let reply = send(false, open, LAN, false, Method::GET, STATUS_ROUTE, None).await;
    assert_eq!(
        code(&reply),
        "FORBIDDEN",
        "ungated hosts serve loopback only"
    );
}

#[tokio::test]
async fn changes_follow_the_remote_write_rules() {
    let on = Some(json!({ "enabled": true }));
    let forget = Some(json!({ "clientId": "client-1" }));
    for (uri, body) in [(SETTINGS_ROUTE, &on), (FORGET_ROUTE, &forget)] {
        let reply = send(
            true,
            flags(false, false),
            LAN,
            true,
            Method::POST,
            uri,
            body.clone(),
        )
        .await;
        assert_eq!(
            code(&reply),
            "FORBIDDEN",
            "{uri}: remote peers are view-only"
        );
        let reply = send(
            true,
            flags(false, true),
            LOOPBACK,
            true,
            Method::POST,
            uri,
            body.clone(),
        )
        .await;
        assert_eq!(
            code(&reply),
            "FORBIDDEN",
            "{uri}: shared-live refuses changes"
        );
        let reply = send(
            true,
            flags(true, false),
            LAN,
            true,
            Method::POST,
            uri,
            body.clone(),
        )
        .await;
        assert_eq!(
            code(&reply),
            "CAPABILITY_UNAVAILABLE",
            "{uri}: --allow-remote-writes admits the change"
        );
    }
}

#[tokio::test]
async fn a_malformed_change_is_named() {
    let open = flags(false, false);
    let reply = send(
        true,
        open,
        LOOPBACK,
        true,
        Method::POST,
        SETTINGS_ROUTE,
        Some(json!({ "enabled": "yes" })),
    )
    .await;
    assert_eq!(code(&reply), "INVALID_REQUEST");
    let reply = send(
        true,
        open,
        LOOPBACK,
        true,
        Method::POST,
        SETTINGS_ROUTE,
        Some(json!({ "enabled": true, "token": "x" })),
    )
    .await;
    assert_eq!(
        code(&reply),
        "INVALID_REQUEST",
        "unknown fields are refused"
    );
    let reply = send(
        true,
        open,
        LOOPBACK,
        true,
        Method::POST,
        FORGET_ROUTE,
        Some(json!({})),
    )
    .await;
    assert_eq!(code(&reply), "INVALID_REQUEST");
}

fn status_with_local(local: bool) -> McpStatus {
    McpStatus {
        enabled: true,
        allow_approvals: false,
        port: 47821,
        path: "/mcp".to_string(),
        local: local.then(|| super::super::control::LocalStatus {
            port: Some(47821),
            fell_back: false,
            error: None,
            helper_command: Some("troupe mcp".to_string()),
        }),
        clients: Vec::new(),
        activity: Vec::new(),
        can_change: true,
        same_computer: false,
        not_saved: None,
    }
}

#[test]
fn each_caller_sees_whether_it_may_change_and_whether_it_is_on_this_computer() {
    let state = |write_flags| McpRouteState {
        token_gated: true,
        write_flags,
        web_auth: None,
    };
    let none = HeaderMap::new();
    let loopback: SocketAddr = LOOPBACK.parse().expect("peer");
    let lan: SocketAddr = LAN.parse().expect("peer");

    let here = for_caller(
        &state(flags(false, false)),
        loopback,
        &none,
        status_with_local(true),
    );
    assert!(here.can_change && here.same_computer);

    let server = for_caller(
        &state(flags(false, false)),
        loopback,
        &none,
        status_with_local(false),
    );
    assert!(!server.same_computer, "no local listener, no helper to use");

    let remote = for_caller(
        &state(flags(false, false)),
        lan,
        &none,
        status_with_local(true),
    );
    assert!(!remote.can_change && !remote.same_computer);

    let opted_in = for_caller(
        &state(flags(true, false)),
        lan,
        &none,
        status_with_local(true),
    );
    assert!(opted_in.can_change && !opted_in.same_computer);

    let tunnel = for_caller(
        &state(flags(false, true)),
        loopback,
        &none,
        status_with_local(true),
    );
    assert!(
        !tunnel.can_change && !tunnel.same_computer,
        "shared-live traffic arrives from loopback but is never this computer"
    );

    let mut proxied = HeaderMap::new();
    proxied.insert("x-forwarded-for", "203.0.113.9".parse().unwrap());
    let behind_proxy = for_caller(
        &state(flags(false, false)),
        loopback,
        &proxied,
        status_with_local(true),
    );
    assert!(
        !behind_proxy.same_computer,
        "a reverse proxy forwards from loopback but the caller is elsewhere"
    );
}

#[test]
fn a_change_lets_ai_approve_only_when_it_could_not_before() {
    let current = |enabled: bool, allow_approvals: bool| crate::web::troupe_mcp::settings::McpSettings {
        enabled,
        allow_approvals,
        ..Default::default()
    };
    let lets = |change: Value, enabled: bool, allow: bool| {
        serde_json::from_value::<SettingsChange>(change)
            .expect("change")
            .lets_ai_approve(&current(enabled, allow))
    };
    assert!(lets(json!({ "allowApprovals": true }), true, false));
    assert!(lets(json!({ "allowApprovals": true }), false, false));
    assert!(lets(json!({ "enabled": true }), false, true));
    assert!(!lets(json!({ "enabled": true }), false, false));
    assert!(!lets(json!({ "enabled": true, "allowApprovals": false }), false, true));
    assert!(!lets(json!({ "allowApprovals": false }), true, true));
    assert!(!lets(json!({ "enabled": false }), true, true));
    assert!(!lets(json!({ "port": 47822 }), true, true));
}

#[tokio::test]
async fn a_device_that_may_not_approve_cannot_let_ai_approve() {
    let post = |change: Value| async move {
        let router = troupe_mcp_settings_router::<()>(McpRouteState {
            token_gated: true,
            write_flags: flags(true, false),
            web_auth: None,
        })
        .layer(MockConnectInfo(LAN.parse::<SocketAddr>().expect("peer")));
        let mut request = Request::builder()
            .method(Method::POST)
            .uri(SETTINGS_ROUTE)
            .header("content-type", "application/json")
            .body(Body::from(change.to_string()))
            .expect("request");
        request.extensions_mut().insert(BearerVerified);
        request.extensions_mut().insert(crate::web::auth::approving_off::ApprovingOff);
        let response = router.oneshot(request).await.expect("response");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        serde_json::from_slice::<Value>(&bytes).expect("json")
    };
    assert_eq!(code(&post(json!({ "allowApprovals": true })).await), "APPROVE_NOT_ALLOWED");
    // Admitted: the host is not installed in this test binary.
    assert_eq!(code(&post(json!({ "allowApprovals": false })).await), "CAPABILITY_UNAVAILABLE");
}
