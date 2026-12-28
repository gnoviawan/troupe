use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use futures::StreamExt;
use tower::ServiceExt;

use super::{hold_slot, MAX_CONCURRENT_RAW};

use crate::acp::AcpManager;
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::origin::OriginPolicy;
use crate::web::project_registry::ProjectRegistry;
use crate::web::router::router_with_static;
use crate::web::sink::WsRelaySink;

fn app(static_dir: &std::path::Path, token: Option<&str>) -> Router {
    router_with_static(
        Arc::new(AcpManager::new(vec![])),
        crate::web::test_pty_manager(),
        Arc::new(WsRelaySink::new()),
        Arc::new(ProjectRegistry::new()),
        static_dir,
        false,
        false,
        token.map(|t| Arc::new(WebAuth::new(WebAuthToken::new(t).expect("non-empty")))),
        OriginPolicy::default(),
        None,
    )
}

async fn get(app: Router, path: &str, bearer: Option<&str>) -> axum::response::Response {
    let query: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
    let mut req = Request::builder().uri(format!("/fs/raw?path={query}"));
    if let Some(token) = bearer {
        req = req.header("Authorization", format!("Bearer {token}"));
    }
    app.oneshot(req.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn json_body(resp: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
    serde_json::from_slice(&bytes).expect("json body")
}

#[tokio::test]
async fn serves_bytes_with_the_table_mime_and_safety_headers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("chart.svg");
    std::fs::write(&file, b"<svg/>").expect("write");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::OK);
    let headers = resp.headers();
    assert_eq!(headers["content-type"], "image/svg+xml");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(
        headers["content-security-policy"],
        "default-src 'none'; style-src 'unsafe-inline'; sandbox"
    );
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
    assert_eq!(&bytes[..], b"<svg/>");
}

#[tokio::test]
async fn serves_video_with_its_mime() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("clip.webm");
    std::fs::write(&file, b"\x1a\x45\xdf\xa3").expect("write");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "video/webm");
}

#[tokio::test]
async fn missing_file_is_404_with_the_ipc_failure_body() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("gone.png");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(resp).await,
        serde_json::json!({ "success": false, "error": "file not found", "code": "NOT_FOUND" })
    );
}

#[tokio::test]
async fn unsupported_extension_is_415() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("secrets.env");
    std::fs::write(&file, b"TOKEN=x").expect("write");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(json_body(resp).await["code"], "UNSUPPORTED_MEDIA");
}

#[tokio::test]
async fn oversized_image_is_413() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("huge.png");
    std::fs::File::create(&file)
        .and_then(|f| f.set_len(25 * 1024 * 1024 + 1))
        .expect("sparse file");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        json_body(resp).await,
        serde_json::json!({
            "success": false,
            "error": "file too large (26214401 bytes, max 26214400)",
            "code": "FILE_TOO_LARGE",
            "size": 26214401,
            "limit": 26214400
        })
    );
}

#[tokio::test]
async fn parent_dir_component_is_400_path_traversal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).expect("mkdir");
    std::fs::write(dir.path().join("chart.png"), b"PNG").expect("write");
    let traversal = format!("{}/../chart.png", sub.display());

    let resp = get(app(dir.path(), None), &traversal, None).await;

    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(resp).await["code"], "PATH_TRAVERSAL");
}

#[tokio::test]
async fn gated_server_refuses_without_bearer_and_serves_with_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("chart.png");
    std::fs::write(&file, b"PNG").expect("write");
    let path = file.to_str().expect("utf8");

    let refused = get(app(dir.path(), Some("t0ken")), path, None).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(refused).await["code"], "UNAUTHORIZED");

    let served = get(app(dir.path(), Some("t0ken")), path, Some("t0ken")).await;
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(served.headers()["content-type"], "image/png");
}

#[tokio::test]
async fn missing_path_query_is_400_invalid_path_with_the_failure_body() {
    let dir = tempfile::tempdir().expect("tempdir");
    let resp = app(dir.path(), None)
        .oneshot(
            Request::builder()
                .uri("/fs/raw")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(resp).await,
        serde_json::json!({
            "success": false,
            "error": "missing or invalid `path` query parameter",
            "code": "INVALID_PATH"
        })
    );
}

#[cfg(unix)]
#[cfg(unix)]
#[tokio::test]
async fn image_name_linked_to_a_video_is_415() {
    let dir = tempfile::tempdir().expect("tempdir");
    let clip = dir.path().join("clip.mp4");
    std::fs::write(&clip, b"video").expect("write");
    let link = dir.path().join("photo.png");
    std::os::unix::fs::symlink(&clip, &link).expect("symlink");

    let resp = get(app(dir.path(), None), link.to_str().expect("utf8"), None).await;

    assert_eq!(resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(json_body(resp).await["code"], "UNSUPPORTED_MEDIA");
}

#[tokio::test]
async fn multi_chunk_bodies_arrive_whole_and_release_their_read_slot() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("frame.png");
    let payload: Vec<u8> = (0..700 * 1024).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &payload).expect("write");
    let app = app(dir.path(), None);

    for _ in 0..MAX_CONCURRENT_RAW + 2 {
        let resp = get(app.clone(), file.to_str().expect("utf8"), None).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-length"], "716800");
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
        assert_eq!(&bytes[..], &payload[..]);
    }
}

#[tokio::test]
async fn polling_a_finished_multi_chunk_body_again_does_not_panic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("frame.png");
    let payload: Vec<u8> = (0..700 * 1024).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &payload).expect("write");

    let resp = get(app(dir.path(), None), file.to_str().expect("utf8"), None).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let mut stream = resp.into_body().into_data_stream();
    let mut got: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        got.extend_from_slice(&chunk.expect("chunk"));
    }
    assert_eq!(&got[..], &payload[..]);
    // The HTTP stack polls once more after the stream ends; an unfused
    // `unfold` panics on that poll (issue #2128).
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn empty_path_query_is_400_invalid_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let resp = get(app(dir.path(), None), "", None).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(resp).await["code"], "INVALID_PATH");
}

#[tokio::test(start_paused = true)]
async fn a_held_slot_frees_at_its_deadline_and_on_drop() {
    let permits = Arc::new(tokio::sync::Semaphore::new(1));

    let stalled = hold_slot(
        permits.clone().acquire_owned().await.expect("permit"),
        std::time::Duration::from_secs(120),
    );
    tokio::time::sleep(std::time::Duration::from_secs(119)).await;
    assert_eq!(permits.available_permits(), 0);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(permits.available_permits(), 1);
    drop(stalled);
    assert_eq!(permits.available_permits(), 1);

    let finished = hold_slot(
        permits.clone().acquire_owned().await.expect("permit"),
        std::time::Duration::from_secs(120),
    );
    assert_eq!(permits.available_permits(), 0);
    drop(finished);
    assert_eq!(permits.available_permits(), 1);
}

#[tokio::test]
async fn fresh_auth_directory_protects_only_exact_secrets_before_challenges() {
    let dir = tempfile::tempdir().unwrap();
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy").unwrap()));
    auth.challenge_dir.set(dir.path().into()).unwrap();
    let router = router_with_static(
        Arc::new(AcpManager::new(vec![])), crate::web::test_pty_manager(),
        Arc::new(WsRelaySink::new()), Arc::new(ProjectRegistry::new()),
        dir.path(), false, false, Some(auth), OriginPolicy::default(), None,
    );
    std::fs::create_dir_all(dir.path().join("remote")).unwrap();
    for name in ["remote/identity.json", "remote/devices.json", "remote/vapid.json", "remote/push-answer.json", "web-auth-token", "host-local.token", "remote/routes.json", "project.svg"] {
        let path = dir.path().join(name);
        std::fs::write(&path, "{}").unwrap();
        for route in ["read", "raw"] {
            let query: String = url::form_urlencoded::byte_serialize(path.to_str().unwrap().as_bytes()).collect();
            let response = router.clone().oneshot(Request::builder().uri(format!("/fs/{route}?path={query}"))
                .header("authorization", "Bearer legacy").body(Body::empty()).unwrap()).await.unwrap();
            if name == "remote/routes.json" || name == "project.svg" {
                if route == "raw" && name == "remote/routes.json" {
                    assert_eq!(json_body(response).await["code"], "UNSUPPORTED_MEDIA");
                } else {
                    assert_eq!(response.status(), StatusCode::OK);
                    if route == "read" { assert_eq!(json_body(response).await["success"], true); }
                }
            } else {
                assert_eq!(json_body(response).await["code"], if route == "raw" { "READ_ERROR" } else { "FORBIDDEN" });
            }
        }
    }
}

async fn get_query(app: Router, query: &str) -> axum::response::Response {
    app.oneshot(
        Request::builder()
            .uri(format!("/fs/raw?{query}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await
    .expect("response")
}

async fn get_window(
    dir: &tempfile::TempDir,
    path: &str,
    offset: u64,
    length: u64,
) -> axum::response::Response {
    get_query(
        app(dir.path(), None),
        &format!("path={path}&offset={offset}&length={length}"),
    )
    .await
}

fn path_param(path: &std::path::Path) -> String {
    url::form_urlencoded::byte_serialize(path.to_str().expect("utf8").as_bytes()).collect()
}

async fn body_bytes(resp: axum::response::Response) -> Vec<u8> {
    to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec()
}

#[tokio::test]
async fn serves_byte_windows_with_their_content_range() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("clip.webm");
    std::fs::write(&file, b"0123456789").expect("write");
    let path = path_param(&file);

    let first = get_window(&dir, &path, 0, 4).await;
    assert_eq!(first.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(first.headers()["content-range"], "bytes 0-3/10");
    assert_eq!(first.headers()["content-type"], "video/webm");
    assert_eq!(first.headers()["content-length"], "4");
    assert_eq!(body_bytes(first).await, b"0123");

    let tail = get_window(&dir, &path, 8, 4).await;
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.headers()["content-range"], "bytes 8-9/10");
    assert_eq!(body_bytes(tail).await, b"89");

    let past = get_window(&dir, &path, 10, 4).await;
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(past.headers()["content-range"], "bytes */10");
}

#[tokio::test]
async fn a_window_holding_the_whole_file_answers_200() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("chart.png");
    std::fs::write(&file, b"png").expect("write");

    let resp = get_query(
        app(dir.path(), None),
        &format!("path={}&offset=0&length=2097152", path_param(&file)),
    )
    .await;

    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("content-range").is_none());
    assert_eq!(body_bytes(resp).await, b"png");
}

#[tokio::test]
async fn refuses_a_half_or_empty_window() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("chart.png");
    std::fs::write(&file, b"png").expect("write");
    let path = path_param(&file);

    for query in [
        format!("path={path}&offset=0"),
        format!("path={path}&length=4"),
        format!("path={path}&offset=0&length=0"),
    ] {
        let resp = get_query(app(dir.path(), None), &query).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(json_body(resp).await["code"], "INVALID_PATH", "{query}");
    }
}

#[tokio::test]
async fn refuses_every_window_of_a_file_over_the_cap() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("huge.png");
    std::fs::File::create(&file)
        .expect("create")
        .set_len(25 * 1024 * 1024 + 1)
        .expect("sparse length");

    let resp = get_query(
        app(dir.path(), None),
        &format!("path={}&offset=0&length=4", path_param(&file)),
    )
    .await;

    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = json_body(resp).await;
    assert_eq!(body["code"], "FILE_TOO_LARGE");
    assert_eq!(body["size"], 25 * 1024 * 1024 + 1);
}
