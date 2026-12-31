//! Blocking downloads of a Rune manifest and archive over ureq, for a client with no async
//! runtime. Archives are fetched only from the project's GitHub origin, capped at
//! `MAX_ARCHIVE_BYTES`, and must still pass `archive::verify` before anything is unpacked.
//!
//! A slow link is not a failure: the agent limits how long a connection may take to establish
//! and how long one read may wait for bytes, never the total time of a download, so a 116 MB
//! archive that keeps arriving finishes however long it takes. Archives stream to a temp file
//! beside the install (`Download`) instead of sitting in memory, and the caller verifies and
//! unpacks from that file.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, bail, Context, Result};

use crate::archive::{Asset, Manifest, MAX_ARCHIVE_BYTES};
use crate::origin::validate_binary_url;

/// The largest manifest read.
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// The read size for a body stream.
const CHUNK: usize = 64 * 1024;

/// How long a connection may take to establish, and how long one read may wait for bytes.
/// Neither is a total-time limit, so a download that keeps arriving never fails.
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub connect: Duration,
    pub stall: Duration,
}

/// The updater's timeouts: a connection within 30 s, a read within 60 s.
pub const DEFAULT_TIMEOUTS: Timeouts =
    Timeouts { connect: Duration::from_secs(30), stall: Duration::from_secs(60) };

impl Default for Timeouts {
    fn default() -> Self {
        DEFAULT_TIMEOUTS
    }
}

fn agent(timeouts: Timeouts) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(timeouts.connect))
        .timeout_per_read(Some(timeouts.stall))
        .user_agent("troupe-rune-updater")
        .build()
        .into()
}

/// Whether a failed body read was a timeout. ureq's body reader surfaces a per-read timeout as
/// `io::ErrorKind::Other` wrapping `ureq::Error::Timeout`, so check both forms.
fn timed_out(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::TimedOut {
        return true;
    }
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
        .is_some_and(|e| matches!(e, ureq::Error::Timeout(_)))
}

/// The error for a failed read: a stall names its timeout, anything else is a cut-off body.
fn read_error(error: std::io::Error, timeouts: Timeouts) -> anyhow::Error {
    if timed_out(&error) {
        anyhow!("the download stalled: no bytes for {} s", timeouts.stall.as_secs_f64())
    } else {
        anyhow!(error).context("the download was cut off")
    }
}

/// The body length the server announces, or 0 when it sends no `Content-Length`.
fn content_length(response: &ureq::http::Response<ureq::Body>) -> u64 {
    response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Whether the server says that the file of `error`'s request doesn't exist. Any other answer
/// (a 503, say) can be a different one later.
pub fn is_missing(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref::<ureq::Error>(), Some(ureq::Error::StatusCode(404 | 410)))
}

/// Reads `url` into memory, at most `cap` bytes, reporting `(received, total)` as it goes.
pub fn get(url: &str, cap: usize, progress: impl FnMut(u64, u64)) -> Result<Vec<u8>> {
    get_with(url, cap, DEFAULT_TIMEOUTS, progress)
}

/// `get` with explicit timeouts.
pub fn get_with(
    url: &str,
    cap: usize,
    timeouts: Timeouts,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>> {
    let response = agent(timeouts)
        .get(url)
        .call()
        .context("the download failed")?;
    let total = content_length(&response);
    if total > cap as u64 {
        bail!("the download is larger than {cap} bytes");
    }
    let mut reader = response.into_body().into_reader();
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| read_error(e, timeouts))?;
        if n == 0 {
            break;
        }
        if buf.len() + n > cap {
            bail!("the download is larger than {cap} bytes");
        }
        buf.extend_from_slice(&chunk[..n]);
        progress(buf.len() as u64, total);
    }
    Ok(buf)
}

/// A finished archive download: a complete file under a hidden name in the destination folder.
/// Dropping it removes the file, so a failed verify or install leaves no archive behind.
#[derive(Debug)]
pub struct Download {
    path: PathBuf,
}

impl Download {
    /// The downloaded archive.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Removes the partly written file unless the rename finished.
struct PartFile {
    path: PathBuf,
    armed: bool,
}

impl PartFile {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// A unique hidden name for this download, and the name it takes once complete.
fn download_paths(dir: &Path) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let stem = format!(".rune-update-{}-{nanos}", std::process::id());
    (dir.join(format!("{stem}.part")), dir.join(stem))
}

/// Streams `url` into a temp file in `dir`, at most `cap` bytes, reporting `(received, total)`
/// as it goes. `expected` is the size the caller already knows, so progress has a total when
/// the server sends no `Content-Length`. The file is renamed atomically once complete and is
/// removed if the transfer fails.
pub fn download(
    url: &str,
    expected: u64,
    cap: usize,
    dir: &Path,
    timeouts: Timeouts,
    mut progress: impl FnMut(u64, u64),
) -> Result<Download> {
    fs::create_dir_all(dir).context("cannot create the download folder")?;
    let response = agent(timeouts)
        .get(url)
        .call()
        .context("the download failed")?;
    let total = match content_length(&response) {
        0 => expected,
        total => total,
    };
    if total > cap as u64 {
        bail!("the download is larger than {cap} bytes");
    }
    let (part_path, done_path) = download_paths(dir);
    let part = PartFile::new(part_path.clone());
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part_path)
        .context("cannot create the download file")?;
    let mut reader = response.into_body().into_reader();
    let mut chunk = vec![0u8; CHUNK];
    let mut got: u64 = 0;
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| read_error(e, timeouts))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > cap as u64 {
            bail!("the download is larger than {cap} bytes");
        }
        file.write_all(&chunk[..n])
            .context("cannot write the download")?;
        progress(got, total);
    }
    file.sync_all().context("cannot finish the download")?;
    drop(file);
    fs::rename(&part_path, &done_path).context("cannot finish the download")?;
    part.disarm();
    Ok(Download { path: done_path })
}

/// Fetches and parses a Rune manifest.
pub fn fetch_manifest(url: &str) -> Result<Manifest> {
    let bytes = get(url, MAX_MANIFEST_BYTES, |_, _| {})?;
    serde_json::from_slice(&bytes).context("rune-nightly.json is not a manifest")
}

/// Downloads `asset` from the project's GitHub origin into `dir`. The caller verifies it.
pub fn download_archive(
    asset: &Asset,
    dir: &Path,
    timeouts: Timeouts,
    progress: impl FnMut(u64, u64),
) -> Result<Download> {
    validate_binary_url(&asset.url)?;
    download(&asset.url, asset.size, MAX_ARCHIVE_BYTES, dir, timeouts, progress)
}
