#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which bytes are handed out for a file under an answer, and as what.

use std::fs::{self, File};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use serde_json::Value;
use tower::ServiceExt;
use troupe_protocol::ws::{CrewMadeFile, CrewMadeKind};

use crate::acp::AcpManager;
use crate::crew::made::answer_for_test;
use crate::crew::{installed_for_test, test_member, MemberId};
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::origin::OriginPolicy;
use crate::web::project_registry::ProjectRegistry;
use crate::web::router::router_with_static;
use crate::web::sink::WsRelaySink;

/// Asks from another computer, which may only look at this host.
async fn get_as(token: Option<&str>, query: &str) -> Response {
    let files = tempfile::tempdir().unwrap();
    let app = router_with_static(
        Arc::new(AcpManager::new(vec![])),
        crate::web::test_pty_manager(),
        Arc::new(WsRelaySink::new()),
        Arc::new(ProjectRegistry::new()),
        files.path(),
        false,
        false,
        token.map(|token| Arc::new(WebAuth::new(WebAuthToken::new(token).unwrap()))),
        OriginPolicy::default(),
        None,
    );
    let peer = SocketAddr::from(([203, 0, 113, 1], 40_000));
    let request = Request::builder()
        .uri(format!("/fs/made-file?{query}"))
        .extension(ConnectInfo(peer));
    app.oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn get(query: &str) -> Response {
    get_as(None, query).await
}

async fn bytes(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

/// The status and the code of an answer that is no file.
async fn refused(query: &str) -> (StatusCode, String) {
    let response = get(query).await;
    let status = response.status();
    let body: Value = serde_json::from_slice(&bytes(response).await).unwrap();
    let code = body["code"].as_str().unwrap_or_default();
    (status, code.to_string())
}

/// The home folder of the new member `id`.
fn home(id: &str) -> PathBuf {
    let store = installed_for_test();
    let member = MemberId::parse(id).unwrap();
    store.upsert_member(test_member(id), None).unwrap();
    let hire = store.state().member(id).unwrap().created_at;
    store.set_member_chat(&member, hire, Some(id)).unwrap();
    store.homes().removable_home(&member).unwrap()
}

/// The row of the file `name` with `bytes`, which the new member `id` made.
fn made(id: &str, name: &str, bytes: &[u8]) -> (PathBuf, CrewMadeFile) {
    let path = home(id).join(name);
    fs::write(&path, bytes).unwrap();
    (path, row(id, name))
}

fn row(id: &str, name: &str) -> CrewMadeFile {
    let store = installed_for_test();
    let mut rows = answer_for_test(&store, id, id, &format!("It is in `{name}`."));
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows.remove(0)
}

fn of(row: &CrewMadeFile) -> String {
    format!("id={}&mark={}", row.id, row.mark)
}

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

#[tokio::test]
async fn a_picture_and_a_pdf_are_served_as_such_whole_and_in_windows() {
    let (_, picture) = made("made-picture", "Flyer.png", PICTURE);
    let whole = get(&of(&picture)).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.headers()["content-type"], "image/png");
    assert_eq!(whole.headers()["x-content-type-options"], "nosniff");
    assert!(whole.headers().get("content-disposition").is_none());
    assert_eq!(bytes(whole).await, PICTURE);

    let (_, pdf) = made("made-pdf", "Invoice.pdf", b"%PDF-1.7 ten");
    let part = get(&format!("{}&offset=5&length=3", of(&pdf))).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-type"], "application/pdf");
    assert_eq!(part.headers()["content-range"], "bytes 5-7/12");
    assert_eq!(bytes(part).await, b"1.7");
}

/// Also what is called a picture and is none.
#[tokio::test]
async fn anything_else_is_only_ever_saved() {
    for (id, name) in [("made-page", "Page.html"), ("made-false", "Flyer.png")] {
        let (_, row) = made(id, name, b"<script>alert(1)</script>");
        let page = get(&of(&row)).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert_eq!(page.headers()["content-type"], "application/octet-stream");
        assert_eq!(page.headers()["content-disposition"], "attachment");
        let csp = page.headers()["content-security-policy"].to_str().unwrap();
        assert!(csp.contains("sandbox"));
    }
}

#[tokio::test]
async fn a_mark_is_good_for_its_bytes_only() {
    let (path, old) = made("made-changed", "Prices.csv", b"Gayo,95000");
    fs::write(&path, b"Gayo,98000").unwrap();
    let changed = (StatusCode::CONFLICT, "CREW_FILE_CHANGED".to_string());
    assert_eq!(refused(&of(&old)).await, changed);
    // The row shows by now what is there, and the next answer has a row too.
    let new = row("made-changed", "Prices.csv");
    let shown: troupe_protocol::ws::CrewMade =
        serde_json::from_value(installed_for_test().made.value()).unwrap();
    let old = shown.files.into_iter().find(|row| row.id == old.id);
    let old = old.unwrap();
    assert_eq!(
        (&old.mark, old.changed_by.as_deref()),
        (&new.mark, Some("made-changed"))
    );
    for row in [old, new] {
        assert_eq!(bytes(get(&of(&row)).await).await, b"Gayo,98000");
    }
}

#[tokio::test]
async fn what_no_row_names_is_not_there() {
    let (path, row) = made("made-named", "Prices.csv", b"Gayo,95000");
    fs::write(path.with_file_name("Private.csv"), b"x").unwrap();
    let gone = (StatusCode::NOT_FOUND, "NOT_FOUND".to_string());
    let made_up = uuid::Uuid::new_v4();
    for query in [
        format!("id={made_up}&mark={}", row.mark),
        format!("id=..%2F..%2Fcrew.json&mark={}", row.mark),
        format!("{}&item=0", of(&row)),
        "id=".to_string(),
    ] {
        assert_eq!(refused(&query).await, gone, "{query}");
    }
    for query in [format!("id={}", row.id), format!("mark={}", row.mark)] {
        let (status, _) = refused(&query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
    fs::remove_file(&path).unwrap();
    assert_eq!(refused(&of(&row)).await, gone);
}

/// The link leads to the same bytes, so that only the look at it can tell.
#[cfg(unix)]
#[tokio::test]
async fn a_link_that_somebody_put_there_later_leads_nowhere() {
    use std::os::unix::fs::symlink;
    let gone = (StatusCode::NOT_FOUND, "NOT_FOUND".to_string());
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("Prices.csv"), b"Gayo,95000").unwrap();

    let (path, file) = made("made-link", "Prices.csv", b"Gayo,95000");
    fs::remove_file(&path).unwrap();
    symlink(outside.path().join("Prices.csv"), &path).unwrap();
    assert_eq!(refused(&of(&file)).await, gone);

    let folder = home("made-link-above").join("June");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Prices.csv"), b"Gayo,95000").unwrap();
    let file = row("made-link-above", "June/Prices.csv");
    fs::remove_dir_all(&folder).unwrap();
    symlink(outside.path(), &folder).unwrap();
    assert_eq!(refused(&of(&file)).await, gone);
}

#[tokio::test]
async fn the_files_of_a_folder_are_listed_and_served_one_by_one() {
    let folder = home("made-folder").join("Invoices");
    fs::create_dir(&folder).unwrap();
    for n in 1..=5 {
        fs::write(folder.join(format!("{n}.txt")), format!("Invoice {n}")).unwrap();
    }
    let row = row("made-folder", "Invoices/");
    assert_eq!((row.kind, row.count), (CrewMadeKind::Folder, Some(5)));
    fs::write(folder.join("2.txt"), "Another").unwrap();
    let list = get(&format!("id={}", row.id)).await;
    assert_eq!(list.status(), StatusCode::OK);
    let list: Value = serde_json::from_slice(&bytes(list).await).unwrap();
    // In the same envelope as every JSON answer, or no client can read it.
    assert_eq!(list["success"], true);
    let list = &list["data"];
    assert_eq!(list["count"], 5);
    let items = list["items"].as_array().unwrap();
    let states: Vec<&Value> = items.iter().map(|item| &item["state"]).collect();
    assert_eq!(states, ["here", "changed", "here", "here", "here"]);
    let mark = items[2]["mark"].as_str().unwrap();
    let third = get(&format!("id={}&item=2&mark={mark}", row.id)).await;
    assert_eq!(bytes(third).await, b"Invoice 3");
    let none = refused(&format!("id={}&item=5&mark={mark}", row.id)).await;
    assert_eq!(none.0, StatusCode::NOT_FOUND);
}

/// Its bytes are not read for that: it has holes, and is as large all the same.
#[tokio::test]
async fn a_file_that_is_too_large_has_a_row_and_no_bytes() {
    let path = home("made-large").join("Film.mp4");
    File::create(&path).unwrap().set_len(101 << 20).unwrap();
    let film = row("made-large", "Film.mp4");
    assert_eq!(film.size, 101 << 20);
    let too_large = StatusCode::PAYLOAD_TOO_LARGE;
    assert_eq!(refused(&of(&film)).await.0, too_large);
}

#[tokio::test]
async fn a_file_on_a_disk_that_was_taken_out_cannot_be_reached_now() {
    home("made-away");
    let dir = tempfile::Builder::new().prefix("disk").tempdir().unwrap();
    let disk = dir.path().canonicalize().unwrap().join("disk");
    fs::create_dir(&disk).unwrap();
    let path = disk.join("Report.txt");
    fs::write(&path, "All is well.").unwrap();
    let file = row("made-away", path.to_str().unwrap());
    fs::rename(&disk, disk.with_file_name("drawer")).unwrap();
    let away = (
        StatusCode::SERVICE_UNAVAILABLE,
        "CREW_FILE_AWAY".to_string(),
    );
    assert_eq!(refused(&of(&file)).await, away);
}

#[tokio::test]
async fn nobody_reads_a_file_without_signing_in() {
    let (_, file) = made("made-signed", "Prices.csv", b"Gayo,95000");
    let refused = get_as(Some("secret"), &of(&file)).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
}
