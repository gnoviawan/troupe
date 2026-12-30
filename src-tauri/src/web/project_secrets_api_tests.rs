use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Method, Request};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::{router, RouteState};
use crate::secrets::{ProjectSecretStore, SecretError};
use crate::web::auth::principal::DevicePrincipal;
use crate::web::auth::registry::{Access, Approval};
use crate::web::capabilities::WriteFlags;

const LOOPBACK: &str = "127.0.0.1:50000";
const LAN: &str = "192.168.1.9:50000";

#[derive(Default)]
struct Memory {
    map: Mutex<BTreeMap<String, String>>,
    fail: AtomicBool,
}

impl ProjectSecretStore for Memory {
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(SecretError::Unavailable);
        }
        self.map
            .lock()
            .expect("memory store")
            .insert(account.to_owned(), value.to_owned());
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(SecretError::Unavailable);
        }
        Ok(self.map.lock().expect("memory store").get(account).cloned())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(SecretError::Unavailable);
        }
        self.map.lock().expect("memory store").remove(account);
        Ok(())
    }
}

fn app(store: Arc<Memory>, flags: WriteFlags, peer: &str) -> axum::Router {
    let peer: SocketAddr = peer.parse().unwrap();
    router::<()>(RouteState::new(store, flags)).layer(MockConnectInfo(peer))
}

fn open() -> WriteFlags {
    WriteFlags {
        allow_remote_writes: false,
        shared_live_writes_denied: false,
    }
}

async fn send(app: axum::Router, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn a_secret_round_trips_under_the_classic_account_and_a_failure_does_not() {
    let store = Arc::new(Memory::default());
    let app = app(store.clone(), open(), LOOPBACK);
    let put = json!({ "projectId": "p-1", "key": "TOKEN", "value": "raw-secret" });
    assert_eq!(
        send(app.clone(), Method::PUT, "/host/project-secrets", Some(put)).await,
        (200, json!({ "success": true, "data": null }))
    );
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("raw-secret"),
        "the keychain account is the classic desktop key"
    );
    assert_eq!(
        send(
            app.clone(),
            Method::GET,
            "/host/project-secrets?projectId=p-1&key=TOKEN",
            None
        )
        .await,
        (200, json!({ "success": true, "data": "raw-secret" }))
    );
    store.fail.store(true, Ordering::Relaxed);
    let again = json!({ "projectId": "p-1", "key": "TOKEN", "value": "next" });
    let (status, body) = send(
        app.clone(),
        Method::PUT,
        "/host/project-secrets",
        Some(again),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["success"], false);
    assert_eq!(body["code"], "KEYRING_ERROR");
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("raw-secret"),
        "a failed write leaves the previous secret in place"
    );
}

#[tokio::test]
async fn a_bad_name_is_refused_and_a_remote_peer_cannot_read() {
    let store = Arc::new(Memory::default());
    let local = app(store.clone(), open(), LOOPBACK);
    let (status, body) = send(
        local,
        Method::PUT,
        "/host/project-secrets",
        Some(json!({ "projectId": "a:b", "key": "TOKEN", "value": "x" })),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["code"], "INVALID_KEY");
    assert!(store.map.lock().unwrap().is_empty());

    let remote = app(store, open(), LAN);
    let (status, body) = send(
        remote,
        Method::GET,
        "/host/project-secrets?projectId=p-1&key=TOKEN",
        None,
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "FORBIDDEN");
}

#[tokio::test]
async fn an_escaped_secret_is_stored_and_a_huge_body_is_refused() {
    let store = Arc::new(Memory::default());
    let app = app(store.clone(), open(), LOOPBACK);
    let put = r#"{"projectId":"p-1","key":"TOKEN","value":"a\"b"}"#;
    assert_eq!(
        send(
            app.clone(),
            Method::PUT,
            "/host/project-secrets",
            Some(serde_json::from_str(put).unwrap()),
        )
        .await
        .0,
        200
    );
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("a\"b")
    );
    let huge = format!(
        "{{\"projectId\":\"p-1\",\"key\":\"TOKEN\",\"value\":\"{}\"}}",
        "x".repeat(100_000)
    );
    let request = Request::builder()
        .method(Method::PUT)
        .uri("/host/project-secrets")
        .header("content-type", "application/json")
        .body(Body::from(huge))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 400);
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("a\"b"),
        "an oversized body does not replace the stored secret"
    );
}

#[tokio::test]
async fn a_unicode_escape_must_be_hex_digits() {
    let store = Arc::new(Memory::default());
    let app = app(store.clone(), open(), LOOPBACK);
    let good = Request::builder()
        .method(Method::PUT)
        .uri("/host/project-secrets")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"projectId":"p-1","key":"TOKEN","value":"\u0041"}"#,
        ))
        .unwrap();
    let response = app.clone().oneshot(good).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("A")
    );
    let bad = Request::builder()
        .method(Method::PUT)
        .uri("/host/project-secrets")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"projectId":"p-1","key":"TOKEN","value":"\u+041"}"#,
        ))
        .unwrap();
    let response = app.oneshot(bad).await.unwrap();
    assert_eq!(response.status().as_u16(), 400);
    assert_eq!(
        store
            .map
            .lock()
            .unwrap()
            .get("project:p-1:env:TOKEN")
            .map(String::as_str),
        Some("A"),
        "a non-hex escape does not replace the stored secret"
    );
}

#[tokio::test]
async fn a_trailing_comma_is_refused() {
    let store = Arc::new(Memory::default());
    let app = app(store.clone(), open(), LOOPBACK);
    let request = Request::builder()
        .method(Method::PUT)
        .uri("/host/project-secrets")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"projectId":"p-1","key":"TOKEN","value":"x",}"#,
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 400);
    assert!(store.map.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_view_only_device_cannot_read_a_secret() {
    let store = Arc::new(Memory::default());
    store
        .map
        .lock()
        .unwrap()
        .insert("project:p-1:env:TOKEN".into(), "raw-secret".into());
    let flags = WriteFlags {
        allow_remote_writes: true,
        shared_live_writes_denied: false,
    };
    let router = app(store.clone(), flags, LAN);
    let mut request = Request::builder()
        .method(Method::GET)
        .uri("/host/project-secrets?projectId=p-1&key=TOKEN")
        .body(Body::empty())
        .unwrap();
    request.extensions_mut().insert(DevicePrincipal::Device {
        device_id: "phone".into(),
        access: Access::ViewOnly,
        approval: Approval::Approved,
    });
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 403);

    let full = router;
    let mut request = Request::builder()
        .method(Method::GET)
        .uri("/host/project-secrets?projectId=p-1&key=TOKEN")
        .body(Body::empty())
        .unwrap();
    request.extensions_mut().insert(DevicePrincipal::Device {
        device_id: "desk".into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    });
    let response = full.oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
}

#[test]
fn a_view_only_policy_admits_the_desktop_host_local_header() {
    use axum::http::{HeaderMap, HeaderValue};

    use crate::web::auth::{WebAuth, WebAuthToken};
    use crate::web::fs_api::check_local_only_with_policy_and_proof;
    use crate::web::host_policy::RemotePolicy;

    let gate = WebAuth::new(WebAuthToken::new("remote-bearer-token").unwrap());
    gate.set_host_local_credential(WebAuthToken::new("host-local-test-credential").unwrap());
    let peer: SocketAddr = LOOPBACK.parse().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        troupe_protocol::HOST_LOCAL_HEADER,
        HeaderValue::from_static("host-local-test-credential"),
    );
    let proof = super::host_local_proof(peer, &headers, false, Some(&gate));
    assert!(proof, "a direct loopback host-local header is proof");
    assert!(
        check_local_only_with_policy_and_proof::<()>(
            peer,
            false,
            false,
            RemotePolicy::ViewOnly,
            proof,
            super::PATH,
        )
        .is_none(),
        "the desktop's own loopback request is admitted"
    );
    assert!(
        check_local_only_with_policy_and_proof::<()>(
            peer,
            false,
            false,
            RemotePolicy::Off,
            false,
            super::PATH,
        )
        .is_some(),
        "loopback without the host-local header stays refused"
    );
    assert!(
        check_local_only_with_policy_and_proof::<()>(
            peer,
            false,
            true,
            RemotePolicy::ViewOnly,
            true,
            super::PATH,
        )
        .is_some(),
        "shared-live denial still refuses the request"
    );
}

#[tokio::test]
async fn deleting_uses_the_query_and_a_missing_secret_succeeds() {
    let store = Arc::new(Memory::default());
    let app = app(store.clone(), open(), LOOPBACK);
    assert_eq!(
        send(
            app.clone(),
            Method::PUT,
            "/host/project-secrets",
            Some(json!({ "projectId": "p-1", "key": "TOKEN", "value": "raw-secret" })),
        )
        .await
        .0,
        200
    );
    let (status, body) = send(
        app.clone(),
        Method::DELETE,
        "/host/project-secrets?projectId=p-1&key=TOKEN",
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["success"], true);
    assert!(
        store.map.lock().unwrap().is_empty(),
        "the query names the keychain entry that is removed"
    );
    let (status, body) = send(
        app,
        Method::DELETE,
        "/host/project-secrets?projectId=p-1&key=GONE",
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["success"], true);
}
