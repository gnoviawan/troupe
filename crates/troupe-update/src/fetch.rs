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

/// Whether the process with `pid` may still be running. When unsure, answer `true`, so a live
/// download is never deleted. Linux checks `/proc`, other Unix systems use `kill -0`, and
/// Windows asks the OS whether the process has exited. The file is not relied on to stay
/// undeletable: std opens files with `FILE_SHARE_DELETE`, so `remove_file` succeeds on a
/// partial file that a live process is still writing.
fn owner_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        if !Path::new("/proc/self").exists() {
            return true;
        }
        Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(true)
    }
    #[cfg(windows)]
    {
        win::process_running(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        true
    }
}

#[cfg(windows)]
mod win {
    use std::io;

    type Handle = isize;

    const PROCESS_SYNCHRONIZE: u32 = 0x0010;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const WAIT_OBJECT_0: u32 = 0x0000_0000;
    const ERROR_ACCESS_DENIED: i32 = 5;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit_handle: i32, process_id: u32) -> Handle;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    /// Whether `pid` names a process that has not exited. A process that cannot be opened is
    /// gone unless access was denied, which means it exists but cannot be inspected. A wait
    /// that does not report a signalled (exited) process counts as running.
    pub fn process_running(pid: u32) -> bool {
        // SAFETY: plain Win32 calls; the handle is checked for null and closed exactly once.
        unsafe {
            let handle = OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if handle == 0 {
                return io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
            }
            let waited = WaitForSingleObject(handle, 0);
            CloseHandle(handle);
            waited != WAIT_OBJECT_0
        }
    }
}

/// Removes partial downloads whose owning process is gone, left behind after a crash or a
/// quit. A partial file of a live process is kept: its download may still be writing it.
fn sweep_stale_parts(dir: &Path) {
    const PREFIX: &str = ".rune-update-";
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(PREFIX).and_then(|r| r.strip_suffix(".part")) else {
            continue;
        };
        let Some(pid) = rest.split('-').next().and_then(|p| p.parse::<u32>().ok()) else {
            continue;
        };
        if pid != std::process::id() && !owner_alive(pid) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Streams `url` into a temp file in `dir`, at most `cap` bytes, reporting `(received, total)`
/// as it goes. `expected` is the size the caller already knows, so progress has a total when
/// the server sends no `Content-Length`. The file is renamed atomically once complete and is
/// removed if the transfer fails. Partial files left by other processes are swept first.
pub fn download(
    url: &str,
    expected: u64,
    cap: usize,
    dir: &Path,
    timeouts: Timeouts,
    mut progress: impl FnMut(u64, u64),
) -> Result<Download> {
    fs::create_dir_all(dir).context("cannot create the download folder")?;
    sweep_stale_parts(dir);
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
