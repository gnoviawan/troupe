//! The fetch client against a local HTTP server: a slow trickle finishes, a stalled transfer
//! fails as stalled, and a bad signature keeps nothing. The server is `std`-only, so the tests
//! need no network access and no async runtime.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::archive::{self, Asset};
use crate::fetch::{download, Timeouts};

const TEST_PUBKEY: &str = include_str!("../fixtures/test.key.pub");

fn key() -> minisign_verify::PublicKey {
    crate::resolve_public_key(TEST_PUBKEY).expect("test key")
}

fn archive_fixture() -> (&'static [u8], &'static str, &'static str) {
    if cfg!(windows) {
        (
            include_bytes!("../fixtures/good.zip"),
            include_str!("../fixtures/good.zip.sig"),
            "zip",
        )
    } else {
        (
            include_bytes!("../fixtures/good.tar.gz"),
            include_str!("../fixtures/good.tar.gz.sig"),
            "tar.gz",
        )
    }
}

fn other_signature() -> &'static str {
    if cfg!(windows) {
        include_str!("../fixtures/good.tar.gz.sig")
    } else {
        include_str!("../fixtures/good.zip.sig")
    }
}

fn asset_for(version: &str, bytes: &[u8], signature: &str, ext: &str) -> Asset {
    let platform = archive::platform_key().unwrap_or("linux-x64");
    Asset {
        file: format!("troupe-rune-{version}-{platform}.{ext}"),
        url: format!("http://127.0.0.1/troupe-rune-{version}-{platform}.{ext}"),
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size: bytes.len() as u64,
        signature: signature.to_owned(),
    }
}

/// A connection within 5 s and a read within 0.5 s, so the trickle below outlives the stall
/// limit while every gap stays under it.
fn timeouts() -> Timeouts {
    Timeouts { connect: Duration::from_secs(5), stall: Duration::from_millis(500) }
}

fn read_request(stream: &mut TcpStream) {
    let mut seen = Vec::new();
    let mut buf = [0u8; 1024];
    while seen.len() < 8192 {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        seen.extend_from_slice(&buf[..n]);
        if seen.windows(4).any(|w| w == b"\r\n\r\n") {
            return;
        }
    }
}

fn header(body: &[u8]) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
}

/// Serves one `GET` with `body` in `chunk`-sized pieces, `gap` apart.
fn serve(body: Vec<u8>, chunk: usize, gap: Duration) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/archive", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_request(&mut stream);
        let _ = stream.write_all(header(&body).as_bytes());
        for piece in body.chunks(chunk.max(1)) {
            if stream.write_all(piece).is_err() {
                return;
            }
            let _ = stream.flush();
            thread::sleep(gap);
        }
    });
    (url, handle)
}

/// Serves `send` bytes of `body`, holds the connection open for `hold`, then sends the rest.
fn serve_stall(body: Vec<u8>, send: usize, hold: Duration) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/archive", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_request(&mut stream);
        let split = send.min(body.len());
        let _ = stream.write_all(header(&body).as_bytes());
        let _ = stream.write_all(&body[..split]);
        let _ = stream.flush();
        thread::sleep(hold);
        let _ = stream.write_all(&body[split..]);
    });
    (url, handle)
}

#[test]
fn a_slow_download_that_keeps_arriving_finishes() {
    let body: Vec<u8> = (0..64 * 1024).map(|i| (i % 251) as u8).collect();
    // Eight pieces, 100 ms apart: about 0.8 s on the wire, longer than the 0.5 s stall limit,
    // yet every gap is under it.
    let (url, server) = serve(body.clone(), body.len() / 8, Duration::from_millis(100));
    let dir = tempfile::tempdir().unwrap();
    let mut seen = Vec::new();
    let download = download(
        &url,
        body.len() as u64,
        1024 * 1024,
        dir.path(),
        timeouts(),
        |got, total| seen.push((got, total)),
    )
    .unwrap();

    assert_eq!(fs::read(download.path()).unwrap(), body);
    assert!(seen.len() > 1, "progress was reported while the body arrived");
    assert!(seen.iter().all(|(_, total)| *total == body.len() as u64));
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "progress never goes backwards");
    assert_eq!(seen.last().unwrap().0, body.len() as u64);
    server.join().unwrap();

    drop(download);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "the temp archive is removed");
}

#[test]
fn a_download_that_stops_arriving_fails_as_stalled() {
    let body = vec![7u8; 32 * 1024];
    let (url, server) = serve_stall(body.clone(), 128, Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let error = download(
        &url,
        body.len() as u64,
        1024 * 1024,
        dir.path(),
        timeouts(),
        |_, _| {},
    )
    .unwrap_err();

    assert!(format!("{error:#}").contains("stalled"), "{error:#}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "the partial file is removed");
    server.join().unwrap();
}

#[test]
fn a_downloaded_archive_verifies_from_the_file() {
    let (bytes, sig, ext) = archive_fixture();
    let asset = asset_for("9.9.1", bytes, sig, ext);
    let (url, server) = serve(bytes.to_vec(), bytes.len(), Duration::ZERO);
    let dir = tempfile::tempdir().unwrap();
    let download = download(&url, bytes.len() as u64, 1024 * 1024, dir.path(), timeouts(), |_, _| {})
        .unwrap();

    archive::verify_file(download.path(), &asset, &key()).expect("the fixture verifies from its file");
    server.join().unwrap();
}

#[test]
fn a_download_sweeps_partial_files_left_by_other_processes() {
    let dir = tempfile::tempdir().unwrap();
    // A `.part` from a process that crashed mid-download, and one from this process, which a
    // download in flight may still be writing and so must be left alone. The crashed pid is
    // above any pid_max, so no live process can own it.
    const CRASHED_PID: u32 = 4_000_000_000;
    let stale = dir.path().join(format!(".rune-update-{CRASHED_PID}-1.part"));
    let own = dir.path().join(format!(".rune-update-{}-1.part", std::process::id()));
    fs::write(&stale, b"partial").unwrap();
    fs::write(&own, b"partial").unwrap();

    // An unparseable URL fails inside the client, before any connection, so no network is used.
    let _ = download(
        "not a url",
        1,
        1024,
        dir.path(),
        timeouts(),
        |_, _| {},
    );

    assert!(!stale.exists(), "stale download file was left behind: {}", stale.display());
    assert!(own.exists(), "a partial file of this process is kept");
}

/// A child process that stays alive for about 30 s, on Unix and Windows.
fn long_running_child() -> std::process::Child {
    let mut cmd = if cfg!(windows) {
        let mut cmd = std::process::Command::new("ping");
        cmd.args(["-n", "30", "127.0.0.1"]);
        cmd
    } else {
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("30");
        cmd
    };
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn a_download_keeps_partial_files_of_a_live_process() {
    let dir = tempfile::tempdir().unwrap();
    // Another Rune instance is still running: its in-flight partial file must survive.
    let mut other = long_running_child();
    let live = dir.path().join(format!(".rune-update-{}-1.part", other.id()));
    fs::write(&live, b"partial").unwrap();

    let _ = download("not a url", 1, 1024, dir.path(), timeouts(), |_, _| {});

    let _ = other.kill();
    let _ = other.wait();
    assert!(live.exists(), "a partial file of a live process was deleted: {}", live.display());
}

#[test]
fn a_bad_signature_is_rejected_and_the_temp_file_removed() {
    let (bytes, _, ext) = archive_fixture();
    let asset = asset_for("9.9.1", bytes, other_signature(), ext);
    let (url, server) = serve(bytes.to_vec(), bytes.len(), Duration::ZERO);
    let dir = tempfile::tempdir().unwrap();
    let download = download(&url, bytes.len() as u64, 1024 * 1024, dir.path(), timeouts(), |_, _| {})
        .unwrap();
    let path = download.path().to_path_buf();

    let error = archive::verify_file(&path, &asset, &key()).unwrap_err();
    assert!(format!("{error:#}").contains("signature verification failed"), "{error:#}");
    server.join().unwrap();

    drop(download);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "the rejected archive is removed");
}
