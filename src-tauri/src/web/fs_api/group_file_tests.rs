#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which files of a group are served, to whom, and as what.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::Router;
use tower::ServiceExt;

use crate::acp::AcpManager;
use crate::crew::rooms::files::RoomFile;
use crate::crew::rooms::store::{GroupFile, RoomStore, Sent, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsEngine, RoomsSink};
use crate::crew::CrewStore;
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::origin::OriginPolicy;
use crate::web::project_registry::ProjectRegistry;
use crate::web::router::router_with_static;
use crate::web::sink::WsRelaySink;

struct Host {
    dir: tempfile::TempDir,
    engine: Arc<RoomsEngine>,
    _installed: test_install::Installed,
}

fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let engine = RoomsEngine::new(
        RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap(),
        Arc::new(CrewStore::open(dir.path())),
        Arc::new(AcpManager::new(vec![])),
        Arc::new(WsRelaySink::new()),
        RoomsSink::new(),
        Box::new(|_| None),
    );
    Host {
        dir,
        _installed: test_install::install(Arc::clone(&engine)),
        engine,
    }
}

impl Host {
    /// Stores a file of the group `launch`, sent when `is_sent`.
    fn file(&self, mime_type: &str, bytes: &[u8], is_sent: bool) -> String {
        let file = RoomFile {
            id: uuid::Uuid::new_v4().to_string(),
            name: "a".to_string(),
            mime_type: mime_type.to_string(),
            size: bytes.len() as u64,
        };
        let store = self.engine.store();
        store.files().write(&file.id, bytes).unwrap();
        let group = "launch".to_string();
        let stored = GroupFile { group, file };
        store.add_file(&stored, 1).unwrap();
        if is_sent {
            let sent = Sent {
                group: "launch",
                text: "Go",
                mentions: &[],
                files: std::slice::from_ref(&stored.file),
                only_files: false,
                command: None,
                via: None,
                routine: None,
                new_topic: false,
                of_ai: false,
                is_for_all: false,
            };
            store.post_message(sent, vec![], 1).unwrap();
        }
        stored.file.id
    }

    fn app(&self, token: Option<&str>) -> Router {
        router_with_static(
            Arc::new(AcpManager::new(vec![])),
            crate::web::test_pty_manager(),
            Arc::new(WsRelaySink::new()),
            Arc::new(ProjectRegistry::new()),
            self.dir.path(),
            false,
            false,
            token.map(|token| Arc::new(WebAuth::new(WebAuthToken::new(token).unwrap()))),
            OriginPolicy::default(),
            None,
        )
    }

    async fn get(&self, token: Option<&str>, query: &str) -> Response {
        let request = Request::builder().uri(format!("/fs/group-file?{query}"));
        self.app(token)
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }
}

async fn bytes(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn a_picture_is_served_whole_and_in_windows() {
    let host = host();
    let id = host.file("image/png", b"0123456789", true);
    let whole = host.get(None, &format!("group=launch&file={id}")).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.headers()["content-type"], "image/png");
    assert_eq!(whole.headers()["x-content-type-options"], "nosniff");
    assert!(whole.headers().get("content-disposition").is_none());
    assert_eq!(bytes(whole).await, b"0123456789");

    let part = host
        .get(None, &format!("group=launch&file={id}&offset=4&length=3"))
        .await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], "bytes 4-6/10");
    assert_eq!(bytes(part).await, b"456");
}

#[tokio::test]
async fn what_is_no_picture_is_only_ever_saved() {
    let host = host();
    let id = host.file("text/html", b"<script>", true);
    let page = host.get(None, &format!("group=launch&file={id}")).await;
    assert_eq!(page.headers()["content-type"], "application/octet-stream");
    assert_eq!(page.headers()["content-disposition"], "attachment");
    let csp = page.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("sandbox"));
}

#[tokio::test]
async fn only_a_file_that_a_message_of_the_group_has_is_served() {
    let host = host();
    let waiting = host.file("image/png", b"x", false);
    let sent = host.file("image/png", b"x", true);
    for query in [
        format!("group=launch&file={waiting}"),
        format!("group=other&file={sent}"),
        "group=launch&file=..%2F..%2Fcrew.json".to_string(),
        "group=launch&file=".to_string(),
    ] {
        let refused = host.get(None, &query).await;
        assert_eq!(refused.status(), StatusCode::NOT_FOUND, "{query}");
    }
    assert_eq!(
        host.get(None, "group=launch").await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn nobody_reads_a_file_without_signing_in() {
    let host = host();
    let id = host.file("image/png", b"x", true);
    let refused = host
        .get(Some("secret"), &format!("group=launch&file={id}"))
        .await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
}
