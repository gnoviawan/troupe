//! What GitHub's newest release means for a check, and when it is asked at all.

use super::*;

const PAGE: &str = "https://github.com/gnoviawan/troupe/releases/tag/v0.9.0";

fn answer(tag: &str, page: &str, files: &[&str]) -> Vec<u8> {
    let assets: Vec<_> = files.iter().map(|name| serde_json::json!({ "name": name })).collect();
    serde_json::to_vec(&serde_json::json!({ "tag_name": tag, "html_url": page, "assets": assets })).unwrap()
}

#[test]
fn a_newer_release_is_offered_with_its_page() {
    let found = |tag: &str, current: &str| newest(&answer(tag, PAGE, &[]), current, None).unwrap();
    assert_eq!(found("v0.9.0", "0.8.1"), Some(("0.9.0".into(), PAGE.into())));
    assert_eq!(found("v0.9.0", "0.9.0"), None);
    assert_eq!(found("v0.9.0", "0.10.0"), None);
    assert_eq!(found("v0.9.0", "0.9.0-nightly.3").map(|f| f.0).as_deref(), Some("0.9.0"));
    assert!(newest(&answer("nightly", PAGE, &[]), "0.8.1", None).is_err());
    assert!(newest(b"<html>", "0.8.1", None).is_err());
}

#[test]
fn only_a_page_of_the_projects_releases_is_opened() {
    for page in ["", "https://example.com/v0.9.0", "file:///etc/passwd", "https://github.com/gnoviawan/troupe.evil/releases/"] {
        assert_eq!(newest(&answer("v0.9.0", page, &[]), "0.8.1", None).unwrap().unwrap().1, RELEASES_PAGE, "{page}");
    }
}

/// Rune on its own can't be updated with the classic app's installer.
#[test]
fn a_release_without_runes_archive_is_no_update_of_rune_alone() {
    let on = |files: &[&str]| newest(&answer("v0.9.0", PAGE, files), "0.8.1", Some("linux-x64"));
    assert!(on(&["Troupe_0.9.0_amd64.deb", "troupe-rune-0.9.0-macos-x64.tar.gz"]).is_err());
    assert!(on(&["troupe-rune-0.9.0-linux-x64.tar.gz"]).unwrap().is_some());
}

/// The answers of a real server on this computer: 404, 503, and nobody there.
#[test]
fn only_a_stable_feed_the_server_does_not_have_asks_github() {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for status in ["404 Not Found", "503 Service Unavailable"] {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
        }
    });
    let source = Source::Release(url.clone());
    let read = || super::super::shell::read_feed(&source).unwrap_err();
    let (missing, busy) = (read(), read());
    server.join().unwrap();
    assert!(applies(Channel::Stable, &source, &missing));
    assert!(!applies(Channel::Nightly, &source, &missing));
    assert!(!applies(Channel::Stable, &Source::Url(url), &missing), "a feed named by hand");
    assert!(!applies(Channel::Stable, &source, &busy), "it is there, but not now");
    assert!(!applies(Channel::Stable, &source, &read()), "nobody answers");
}
