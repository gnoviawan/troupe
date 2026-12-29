//! Which files of a member's home folder are new or changed since a turn began:
//! one walk after its end, and a look at each file that is named in full.

use std::collections::VecDeque;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{How, Stamped, Turn};
use crate::crew::rooms::works::in_home;
use crate::web::host_secrets;

/// Some disks keep the time of a file only in steps of two seconds.
const CLOCK_STEP_MS: u64 = 2_000;

pub struct Limits {
    pub entries: usize,
    pub levels: usize,
    pub time: Duration,
}

pub const LIMITS: Limits = Limits {
    entries: 5_000,
    levels: 6,
    time: Duration::from_millis(400),
};

/// Folders with what programs keep for themselves.
const PARTS: [&str; 5] = ["node_modules", "target", "venv", "__pycache__", "tmp"];
/// How files end that are not there yet as a whole.
const HALF_WRITTEN: [&str; 6] = [".part", ".partial", ".crdownload", ".download", ".tmp", "~"];
/// What an agent reads as its instructions, in whatever folder.
const INSTRUCTIONS: [&str; 5] = [
    "agents.md",
    "claude.md",
    "claude.local.md",
    "memory.md",
    "role.md",
];

pub struct Walk {
    pub files: Vec<Stamped>,
    /// `false` when a limit was reached, or the folder cannot be read: then
    /// nobody knows what else is there.
    pub is_whole: bool,
}

/// The files of the home folder that count, those near its top first.
pub fn walk(turn: &Turn, limits: &Limits) -> Walk {
    let began = Instant::now();
    let secrets = host_secrets::snapshot();
    let mut files = Vec::new();
    let mut entries = 0;
    let mut folders = VecDeque::from([(PathBuf::new(), 1)]);
    while let Some((folder, level)) = folders.pop_front() {
        let Ok(inside) = fs::read_dir(turn.home.join(&folder)) else {
            if level == 1 {
                return Walk {
                    files,
                    is_whole: false,
                };
            }
            continue;
        };
        for entry in inside.flatten() {
            entries += 1;
            if entries > limits.entries || began.elapsed() > limits.time {
                return Walk {
                    files,
                    is_whole: false,
                };
            }
            let below = folder.join(entry.file_name());
            if is_left_out(&below) {
                continue;
            }
            // Of a link itself, which is neither.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && level < limits.levels {
                folders.push_back((below, level + 1));
            } else if kind.is_file() {
                let path = turn.home.join(&below);
                let file = entry.metadata().ok();
                let file = file.and_then(|file| stamp(turn, path, Some(below), &file));
                files.extend(file.filter(|file| !secrets.covers(&file.path)));
            }
        }
    }
    Walk {
        files,
        is_whole: true,
    }
}

/// The file that `name` means, wherever it is, when it counts.
pub fn one(turn: &Turn, name: &str) -> Option<Stamped> {
    let path = full(turn, name)?;
    let file = fs::symlink_metadata(&path).ok()?;
    let real = path.canonicalize().ok()?;
    let below = real.strip_prefix(turn.home).ok().map(Path::to_path_buf);
    let is_led_out = path.starts_with(turn.home) && below.is_none();
    let is_closed = match &below {
        Some(below) => is_left_out(below),
        None => is_closed_elsewhere(&real, turn.home),
    };
    if !file.is_file() || is_led_out || is_closed || host_secrets::exposed(&real) {
        return None;
    }
    stamp(turn, real, below, &file)
}

/// The whole path that `name` means, whether something is there or not. `None`
/// when only a search could tell.
pub fn full(turn: &Turn, name: &str) -> Option<PathBuf> {
    if let Some(below) = in_home(turn.home, turn.home_is_also, name) {
        return Some(turn.home.join(below));
    }
    let path = match name.strip_prefix("~/").or_else(|| name.strip_prefix("~\\")) {
        Some(below) => crate::acp::quick_chat::home_dir()?.join(below),
        None => PathBuf::from(name),
    };
    path.is_absolute().then_some(path)
}

fn stamp(turn: &Turn, path: PathBuf, below: Option<PathBuf>, file: &Metadata) -> Option<Stamped> {
    if file.len() == 0 {
        return None;
    }
    let first = turn.job_since.map_or(turn.since, |job| job.min(turn.since));
    // A time ahead of the clock would count for ever, so it says nothing.
    let counts = |at: &u64| {
        at.saturating_add(CLOCK_STEP_MS) >= first && *at <= turn.now.saturating_add(CLOCK_STEP_MS)
    };
    let born = file.created().ok().and_then(epoch_ms);
    let written = file.modified().ok().and_then(epoch_ms).filter(counts);
    let new = born.filter(counts);
    // What is unpacked or copied may keep the date of the old file.
    let times = [new, written, touched(file).filter(counts)];
    let at = times.into_iter().flatten().max()?;
    let how = match (new, written, born) {
        (Some(_), _, _) => How::New,
        (None, Some(_), Some(_)) => How::Changed,
        (None, Some(_), None) => How::Written,
        (None, None, _) => How::Placed,
    };
    Some(Stamped {
        path,
        below,
        how,
        at,
        in_turn: at.saturating_add(CLOCK_STEP_MS) >= turn.since,
        size: file.len(),
    })
}

fn epoch_ms(at: SystemTime) -> Option<u64> {
    u64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// When the file was last written, moved, renamed or given other rights.
#[cfg(unix)]
fn touched(file: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    u64::try_from(file.ctime() * 1_000 + file.ctime_nsec() / 1_000_000).ok()
}

#[cfg(not(unix))]
fn touched(_file: &Metadata) -> Option<u64> {
    None
}

/// Whether `below`, a path below the home folder, is nothing the member made for
/// anybody: its notes and skills, what people sent it, hidden files, which the
/// protected ones are too, and what programs keep or did not finish.
fn is_left_out(below: &Path) -> bool {
    let parts = below.components().map(|part| part.as_os_str());
    let parts: Vec<String> = parts
        .map(|part| part.to_string_lossy().to_lowercase())
        .collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let is_kept_for_the_member = matches!(
        parts.as_slice(),
        ["skills" | "phone", ..] | ["groups", _, "files", ..]
    );
    is_kept_for_the_member
        || parts
            .iter()
            .any(|part| part.starts_with('.') || PARTS.contains(part))
        || parts.last().is_none_or(|name| is_no_work(name))
}

/// Whether nobody would call a file with this name, in small letters, their work.
fn is_no_work(name: &str) -> bool {
    INSTRUCTIONS.contains(&name)
        || name.starts_with("~$")
        || HALF_WRITTEN.iter().any(|end| name.ends_with(end))
}

/// The same for the real path of a file outside the home folder. Members' homes
/// are in one folder, and that one is in the folder of Troupe.
fn is_closed_elsewhere(real: &Path, home: &Path) -> bool {
    let homes = home.parent();
    if let Some(of_a_member) = homes.and_then(|homes| real.strip_prefix(homes).ok()) {
        let below: PathBuf = of_a_member.components().skip(1).collect();
        return is_left_out(&below);
    }
    let is_troupes = homes
        .and_then(Path::parent)
        .is_some_and(|troupes| real.starts_with(troupes));
    let parts = real
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    let parts: Vec<String> = parts.map(|part| part.to_lowercase()).collect();
    is_troupes
        || parts.iter().any(|part| part.starts_with('.'))
        || parts.last().is_none_or(|name| is_no_work(name))
}
