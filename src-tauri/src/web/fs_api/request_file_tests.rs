#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Who gets the bytes of a file that a request shows, and until when.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::crew::requests::ApprovalRequest;
use crate::crew::MemberId;

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nweekend";

/// The request `id` of a member of that name waits with the file `name`, and
/// the host has looked at it. Answers the id of the file.
async fn waits(crew: &Arc<CrewStore>, id: &str, name: &str, bytes: &[u8]) -> String {
    let member = crate::crew::test_member(id);
    crew.upsert_member(member, None).unwrap();
    let home = crew.homes().checked_home(&MemberId::parse(id).unwrap());
    std::fs::write(home.unwrap().join(name), bytes).unwrap();
    let mut request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": id, "agentId": id, "sessionId": id, "memberId": id, "createdAt": 1,
        "toolCallId": "call", "title": "Post", "toolName": "mcp__facebook__create_post",
        "options": [], "preview": "", "state": "pending",
    }))
    .unwrap();
    crew.name_files(&mut request, Some(&json!({ "image": name })));
    crew.requests.insert(request).unwrap();
    crew.look_at_files(id);
    let file = || -> Value {
        let view = crew.requests.view();
        let mut requests = view["requests"].as_array().unwrap().iter();
        requests.find(|r| r["requestId"] == id).unwrap()["files"][0].clone()
    };
    let look = async {
        while file()["state"] != "ready" {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let look = tokio::time::timeout(Duration::from_secs(10), look).await;
    look.expect("the host looks at the file");
    file()["id"].as_str().unwrap().to_string()
}

async fn ask(query: &str) -> Response {
    let app = Router::new().route("/fs/request-file", get(request_file));
    let request = Request::builder().uri(format!("/fs/request-file?{query}"));
    let request = request.body(Body::empty()).unwrap();
    app.oneshot(request).await.unwrap()
}

async fn bytes(response: Response) -> Vec<u8> {
    let bytes = to_bytes(response.into_body(), usize::MAX).await;
    bytes.unwrap().to_vec()
}

#[tokio::test]
async fn a_picture_is_served_by_ids_while_its_request_waits() {
    let crew = crate::crew::installed_for_test();
    let file = waits(&crew, "route-picture", "a.png", PICTURE).await;
    let query = format!("request=route-picture&file={file}");
    let whole = ask(&query).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.headers()["content-type"], "image/png");
    assert_eq!(whole.headers()["x-content-type-options"], "nosniff");
    assert_eq!(bytes(whole).await, PICTURE);
    let part = ask(&format!("{query}&offset=8&length=4")).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes(part).await, b"week");

    crew.requests
        .answer("route-picture", Some("no".into()), None, None)
        .unwrap();
    assert_eq!(ask(&query).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn nothing_is_served_that_the_request_does_not_show() {
    let crew = crate::crew::installed_for_test();
    let one = waits(&crew, "route-one", "a.png", PICTURE).await;
    waits(&crew, "route-two", "b.png", PICTURE).await;
    for query in [
        format!("request=route-two&file={one}"),
        "request=route-one&file=a.png".to_string(),
        "request=route-one&file=../route-one/a.png".to_string(),
        format!("request=unknown&file={one}"),
    ] {
        assert_eq!(ask(&query).await.status(), StatusCode::NOT_FOUND, "{query}");
    }
    let wants_both = ask("request=route-one").await;
    assert_eq!(wants_both.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_pdf_is_saved_and_never_opened_on_this_origin() {
    let crew = crate::crew::installed_for_test();
    let file = waits(&crew, "route-pdf", "menu.pdf", b"%PDF-1.7 menu").await;
    let served = ask(&format!("request=route-pdf&file={file}")).await;
    assert_eq!(served.headers()["content-type"], "application/pdf");
    assert_eq!(served.headers()["content-disposition"], "attachment");
}
