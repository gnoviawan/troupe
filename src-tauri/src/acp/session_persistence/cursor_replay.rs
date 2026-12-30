//! Cursor replay that reads only the part of a log a reconnect is missing.
//!
//! A reconnecting client resubscribes with the last seq it holds. The full
//! read ([`load_jsonl`]) costs the whole file: about 5-7 s for a 100 MB
//! session, even when only a dozen events are missing, which pushes a relay
//! reconnect past the client's resubscribe timeout. [`load_jsonl_after`]
//! reads the log from its end backward and stops at the first record at or
//! below the cursor, so the cost follows the replayed tail, not the file.
//! That stop is only sound for a log in seq order, so the first cursor read
//! of a log in this process checks its order with a seq-only scan, caches
//! the verdict, and later reads check only the bytes appended since.

use std::io::{BufRead, Read, Seek, SeekFrom};
use std::ops::ControlFlow;

use super::*;

/// The records of the JSONL log at `path` with `seq > cursor`, in file order.
///
/// The backward read stops at the first record at or below the cursor, which
/// proves every earlier line is older only when the whole log is in strictly
/// ascending seq order. Today's writer refuses a seq at or below `last_seq`,
/// but legacy logs and a reused-seq chain after a crash (`..., 100, 50, 51`)
/// break that, and a record above the cursor can then sit before the stop
/// line. So the log's order is checked first ([`log_is_ordered`]); a log that
/// is not in order gets the old full read, which the caller sorts and
/// validates (and the seq-intruder salvage handles) exactly as before.
///
/// Fails closed like [`load_jsonl`] without torn tail repair: a visited line
/// that is not a record of `session_id` is `CorruptSession`.
pub(super) fn load_jsonl_after(
    path: &Path,
    session_id: &str,
    cursor: u64,
) -> Result<Vec<PersistedEventRecord>> {
    let mut file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    let end = metadata.len();
    let identity = file_identity(&file, &metadata);
    let (ordered, scanned) = log_is_ordered(&mut file, path, end, identity)?;
    note_replay_read(session_id, scanned);
    if !ordered {
        return load_full(path, session_id, "log out of seq order");
    }
    let mut records = Vec::new();
    let mut corrupt = false;
    let mut unordered = false;
    let mut later_seq = u64::MAX;
    let bytes_read = scan_lines_backward(&mut file, end, 0, |line, terminated| {
        // The envelope probe skips the payload, so the stop line (often one
        // large tool output) is never materialized.
        let Some(probe) = probe_record(line, session_id) else {
            corrupt = true;
            return ControlFlow::Break(());
        };
        if probe.seq == 0 || probe.seq >= later_seq {
            unordered = true;
            return ControlFlow::Break(());
        }
        later_seq = probe.seq;
        if probe.seq <= cursor {
            // The order check doesn't cover an unterminated last line, so it
            // proves nothing about the lines before it: compare the next one.
            return if terminated {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            };
        }
        match serde_json::from_slice::<PersistedEventRecord>(line) {
            Ok(record)
                if record.schema_version == SESSION_SCHEMA_VERSION
                    && record.session_id == session_id =>
            {
                records.push(record);
                ControlFlow::Continue(())
            }
            _ => {
                corrupt = true;
                ControlFlow::Break(())
            }
        }
    })?;
    crate::heap_trim::note_read(usize::try_from(bytes_read).unwrap_or(usize::MAX));
    note_replay_read(session_id, bytes_read);
    if corrupt {
        return Err(SessionPersistenceError::CorruptSession);
    }
    if unordered {
        // The order check passed, so only a rewrite of the file between the
        // two reads can get here; the full read is correct either way.
        return load_full(path, session_id, "tail out of seq order");
    }
    records.reverse();
    super::tail_scan::note_full_parses(session_id, records.len());
    Ok(records)
}

fn load_full(path: &Path, session_id: &str, reason: &str) -> Result<Vec<PersistedEventRecord>> {
    log::info!(
        "[acp-history] replay_after session_id={} source=full ({reason})",
        crate::logging::redact_session_id(session_id)
    );
    let records = load_jsonl(path, session_id, false)?;
    note_replay_read(session_id, fs::metadata(path).map_or(0, |meta| meta.len()));
    Ok(records)
}

/// What is known about one log file's seq order.
#[derive(Debug, Clone, Copy)]
struct OrderVerdict {
    identity: FileIdentity,
    /// Bytes `[0, checked)` are whole lines that were checked.
    checked: u64,
    /// The last seq in `[0, checked)` when those lines are in strictly
    /// ascending seq order (no seq 0); `None` when they are not.
    last_seq: Option<u64>,
}

/// One verdict per log path. A log only grows by appends, so a verdict
/// stays true for its prefix, and the next read checks only the bytes
/// appended since. A rewrite (the seq-intruder salvage, the read-path torn
/// tail repair) replaces the file by rename, which changes its identity and
/// drops the verdict. The writer's in-place torn tail repair only cuts or
/// terminates bytes after the last newline, which a verdict never covers.
static ORDER_VERDICTS: std::sync::LazyLock<parking_lot::Mutex<HashMap<PathBuf, OrderVerdict>>> =
    std::sync::LazyLock::new(Default::default);

/// Device and inode of the open file (volume serial and file index on
/// Windows). `None` caches no verdict, so every cursor read checks the
/// whole log (a seq-only scan, still cheaper than the full read).
type FileIdentity = Option<(u64, u64)>;

#[cfg(unix)]
fn file_identity(_file: &fs::File, metadata: &fs::Metadata) -> FileIdentity {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn file_identity(file: &fs::File, _metadata: &fs::Metadata) -> FileIdentity {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    // SAFETY: plain-data struct the call fills in; all-zero is valid.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for the life of `file`, and `info` is a
    // valid out pointer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Some((u64::from(info.dwVolumeSerialNumber), index))
}

#[cfg(not(any(unix, windows)))]
fn file_identity(_file: &fs::File, _metadata: &fs::Metadata) -> FileIdentity {
    None
}

/// Whether the whole lines of `file[..end)` are in strictly ascending seq
/// order, and how many bytes the check read. The same rule as the tail
/// scan's `scan_tool_log` (`Unordered` on seq 0 or a seq not above the one
/// before). A line whose seq cannot be read counts as out of order, so the
/// full read runs and fails closed on it. An unterminated last line is left
/// unchecked; the backward read visits it first, fails closed on a corrupt
/// one and never stops there.
fn log_is_ordered(
    file: &mut fs::File,
    path: &Path,
    end: u64,
    identity: FileIdentity,
) -> io::Result<(bool, u64)> {
    #[derive(Deserialize)]
    struct SeqOnly {
        seq: u64,
    }

    let cached = identity.and_then(|_| {
        ORDER_VERDICTS
            .lock()
            .get(path)
            .copied()
            .filter(|verdict| verdict.identity == identity && verdict.checked <= end)
    });
    let (start, mut last_seq) = match cached {
        Some(OrderVerdict { last_seq: None, .. }) => return Ok((false, 0)),
        Some(OrderVerdict {
            checked,
            last_seq: Some(last_seq),
            ..
        }) => (checked, last_seq),
        None => (0, 0),
    };
    if start == end {
        return Ok((true, 0));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut reader = io::BufReader::with_capacity(256 * 1024, (&*file).take(end - start));
    let mut line = Vec::new();
    let mut checked = start;
    let mut ordered = true;
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 || line.last() != Some(&b'\n') {
            break;
        }
        checked += read as u64;
        line.pop();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice::<SeqOnly>(&line) {
            Ok(SeqOnly { seq }) if seq > last_seq => last_seq = seq,
            _ => {
                ordered = false;
                break;
            }
        }
    }
    let scanned = checked - start;
    if identity.is_some() {
        ORDER_VERDICTS.lock().insert(
            path.to_path_buf(),
            OrderVerdict {
                identity,
                checked,
                last_seq: ordered.then_some(last_seq),
            },
        );
    }
    Ok((ordered, scanned))
}

/// Keep the order verdict of the log at `path` current after the writer
/// appended one record with `seq` at bytes `[start, end)`. Only a verdict
/// that ends exactly at `start` (or a log that was empty) is extended, so a
/// log written by this process never needs the order scan; any other state
/// is left for the next cursor read to check.
pub(super) fn note_append(
    path: &Path,
    file: &fs::File,
    metadata: &fs::Metadata,
    start: u64,
    end: u64,
    seq: u64,
) {
    let identity = file_identity(file, metadata);
    if identity.is_none() {
        return;
    }
    let mut verdicts = ORDER_VERDICTS.lock();
    let previous = match verdicts.get(path) {
        Some(verdict) if verdict.identity == identity && verdict.checked == start => {
            verdict.last_seq
        }
        _ if start == 0 => Some(0),
        _ => return,
    };
    verdicts.insert(
        path.to_path_buf(),
        OrderVerdict {
            identity,
            checked: end,
            last_seq: previous.filter(|previous| seq > *previous).map(|_| seq),
        },
    );
}

/// Drop the cached order verdict of `path`, as a host restart does (test
/// only).
#[cfg(test)]
pub(super) fn forget_order_verdict(path: &Path) {
    ORDER_VERDICTS.lock().remove(path);
}

/// Test-only tally of durable cursor-replay reads per session: how many
/// times `replay_after` read the logs and how many bytes it read, so tests
/// can prove a subscribe served from the ring never touched the disk and a
/// tail read stays proportional to the replay.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ReplayReads {
    pub(crate) reads: usize,
    pub(crate) bytes: u64,
}

#[cfg(test)]
static REPLAY_READS: std::sync::LazyLock<parking_lot::Mutex<HashMap<String, ReplayReads>>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(test)]
pub(super) fn note_replay_read(session_id: &str, bytes: u64) {
    let mut reads = REPLAY_READS.lock();
    let entry = reads.entry(session_id.to_string()).or_default();
    entry.reads += 1;
    entry.bytes += bytes;
}

#[cfg(not(test))]
#[inline]
pub(super) fn note_replay_read(_session_id: &str, _bytes: u64) {}

/// What `replay_after` has read for `session_id` so far (test only).
#[cfg(test)]
pub(crate) fn replay_reads(session_id: &str) -> ReplayReads {
    REPLAY_READS
        .lock()
        .get(session_id)
        .copied()
        .unwrap_or_default()
}
