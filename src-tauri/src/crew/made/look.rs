//! Which files of a member's home folder are new or changed since a turn began:
//! one walk after its end, and a look at each file that is named in full.

use std::collections::VecDeque;
use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{How, Stamped, Turn};
use crate::browser_automation::core::local_files::is_secret;
use crate::crew::rooms::works::in_home;
use crate::path_validation::{is_on_this_computer, strip_verbatim_prefix};
use crate::web::host_secrets;

/// Some disks keep the time of a file only in steps of two seconds.
pub(super) const CLOCK_STEP_MS: u64 = 2_000;
const MAX_ENTRIES: usize = 5_000;
const MAX_LEVELS: usize = 6;
const MAX_TIME: Duration = Duration::from_millis(400);
/// The files that tools named in the folders of the user that are looked at.
const MAX_TOOLS: usize = 100;

/// Folders with what programs keep for themselves.
const PARTS: [&str; 5] = ["node_modules", "target", "venv", "__pycache__", "tmp"];
/// How files end that are not there yet as a whole.
const HALF_WRITTEN: [&str; 6] = [".part", ".partial", ".crdownload", ".download", ".tmp", "~"];
/// What an agent reads as its instructions, in whatever folder.
const INSTRUCTIONS: &str = "role.md memory.md agents.md claude.md claude.local.md";

pub struct Walk {
    pub files: Vec<Stamped>,
    /// `false` when a limit was reached, or the folder cannot be read: then
    /// nobody knows what else is there.
    pub is_whole: bool,
}

/// The files of the home folder that count, those near its top first.
pub fn walk(turn: &Turn) -> Walk {
    let began = Instant::now();
    let secrets = host_secrets::snapshot();
    let mut walk = Walk {
        files: Vec::new(),
        is_whole: turn.home.is_dir(),
    };
    let mut entries = 0;
    let mut folders = VecDeque::from([(PathBuf::new(), 1)]);
    'folders: while let Some((folder, level)) = folders.pop_front() {
        let inside = fs::read_dir(turn.home.join(&folder)).into_iter().flatten();
        for entry in inside.flatten() {
            entries += 1;
            if entries > MAX_ENTRIES || began.elapsed() > MAX_TIME {
                walk.is_whole = false;
                break 'folders;
            }
            let below = folder.join(entry.file_name());
            // Of a link itself, which is neither a folder nor a file.
            let Some(kind) = entry.file_type().ok().filter(|_| !is_left_out(&below)) else {
                continue;
            };
            if kind.is_dir() && level < MAX_LEVELS {
                folders.push_back((below, level + 1));
            } else if kind.is_file() {
                let path = turn.home.join(&below);
                let file = entry.metadata().ok();
                let file = file.and_then(|file| stamp(turn, path, Some(below), &file));
                let file = file.filter(|file| !secrets.covers(&file.path));
                walk.files.extend(file);
            }
        }
    }
    walk.files.sort_by(|a, b| a.path.cmp(&b.path));
    walk
}

/// The file that `name` means, wherever it is, when it counts.
pub fn one(turn: &Turn, name: &str) -> Option<Stamped> {
    let path = full(turn, name)?;
    let own = std::iter::once(turn.home).chain(turn.folders.iter().map(PathBuf::as_path));
    // The name may be in the answer because a web page or a mail asked for it.
    if !is_on_this_computer(&path, own) {
        return None;
    }
    let file = fs::symlink_metadata(&path).ok()?;
    let real = path.canonicalize().ok()?;
    let below = real.strip_prefix(turn.home).ok().map(Path::to_path_buf);
    let is_led_out = path.starts_with(turn.home) && below.is_none();
    if !file.is_file() || is_led_out || is_closed(&real, below.as_deref(), turn.home) {
        return None;
    }
    stamp(turn, real, below, &file)
}

/// The file that `name` means in one of the folders of the user, when it counts.
/// `name` begins in the folder or with the folder's own name. Nobody knows which
/// one it is when two have it, or when one of the member's own `files` is called
/// so too.
pub fn in_folders(turn: &Turn, name: &str, files: &[Stamped]) -> Option<Stamped> {
    let mut below = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(part) => below.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let own = below.file_name()?;
    if files.iter().any(|file| file.path.file_name() == Some(own)) {
        return None;
    }
    let places = turn.folders.iter().flat_map(|folder| {
        let from_above = folder.parent().map(|above| above.join(&below));
        let from_above = from_above.filter(|path| path.starts_with(folder));
        [Some(folder.join(&below)), from_above]
    });
    let found = places
        .flatten()
        .filter_map(|path| one(turn, path.to_str()?));
    let mut found: Vec<Stamped> = found
        .filter(|file| folder_of(turn, file).is_some())
        .collect();
    found.dedup();
    let file = found.pop();
    file.filter(|_| found.is_empty())
}

/// The files in the folders of the user that a tool named and that count, each
/// with the names an answer may have for it, in small letters.
pub fn given(turn: &Turn) -> Vec<(Vec<String>, Stamped)> {
    if turn.folders.is_empty() {
        return Vec::new();
    }
    let tools = turn.tools.iter().take(MAX_TOOLS);
    let files = tools.filter_map(|tool| one(turn, tool.to_str()?));
    let given = files.filter_map(|file| {
        let folder = folder_of(turn, &file)?;
        let below = file.path.strip_prefix(folder).ok()?;
        let whole = file.path.to_string_lossy();
        let whole = strip_verbatim_prefix(&whole).into_owned();
        let from_above = folder.file_name().map(|name| Path::new(name).join(below));
        let others = [
            from_above.as_deref(),
            Some(below),
            below.file_name().map(Path::new),
        ];
        let others = others.into_iter().flatten();
        let others = others.map(|name| name.to_string_lossy().into_owned());
        let names = std::iter::once(whole).chain(others);
        let names: Vec<String> = names
            .map(|name| name.replace('\\', "/").to_ascii_lowercase())
            .collect();
        Some((names, file.clone()))
    });
    given.collect()
}

/// The folder of the user that `file` is in, when it is not in the home folder.
fn folder_of<'a>(turn: &Turn<'a>, file: &Stamped) -> Option<&'a Path> {
    let mut folders = turn.folders.iter().filter(|_| file.below.is_none());
    folders
        .find(|folder| file.path.starts_with(folder))
        .map(PathBuf::as_path)
}

/// Whether the file with this real path is nothing to show or to hand out.
/// `below` is its path below the home folder, `None` for a file elsewhere.
pub fn is_closed(real: &Path, below: Option<&Path>, home: &Path) -> bool {
    let elsewhere = || is_closed_elsewhere(real, home);
    below.map_or_else(elsewhere, is_left_out) || host_secrets::exposed(real)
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
    let at = new.max(written).max(touched(file).filter(counts))?;
    let how = match (new, written, born) {
        (Some(_), _, _) => How::New,
        (None, Some(_), Some(_)) => How::Changed,
        (None, Some(_), None) => How::Written,
        (None, None, _) => How::Placed,
    };
    let is_right_before = at < turn.since && at.saturating_add(CLOCK_STEP_MS) >= turn.since;
    Some(Stamped {
        path,
        below,
        how,
        at,
        in_turn: at.saturating_add(CLOCK_STEP_MS) >= turn.since,
        is_doubtful: turn.follows_others && is_right_before,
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
/// anybody: its skills, what people sent it, and what programs keep.
fn is_left_out(below: &Path) -> bool {
    let parts = small_parts(below);
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let is_sent = matches!(parts[..], ["phone", ..] | ["groups", _, "files", ..]);
    is_sent
        || parts.first() == Some(&"skills")
        || parts.iter().any(|part| PARTS.contains(part))
        || is_no_work(below)
}

/// The same for the real path of a file outside the home folder. Members' homes
/// are in one folder, and that one is in the folder of Troupe.
fn is_closed_elsewhere(real: &Path, home: &Path) -> bool {
    let homes = home.parent();
    if let Some(below) = homes.and_then(|homes| real.strip_prefix(homes).ok()) {
        return is_left_out(&below.components().skip(1).collect::<PathBuf>());
    }
    let troupes = homes.and_then(Path::parent);
    troupes.is_some_and(|troupes| real.starts_with(troupes)) || is_no_work(real)
}

/// Whether a file is hidden, which the protected ones are too, holds keys or
/// passwords by its name, is not there yet as a whole, or is for the member
/// itself.
fn is_no_work(path: &Path) -> bool {
    let parts = small_parts(path);
    parts.iter().any(|part| part.starts_with('.'))
        || is_secret(path)
        || parts.last().is_none_or(|name| {
            INSTRUCTIONS.split(' ').any(|own| own == name)
                || name.starts_with("~$")
                || HALF_WRITTEN.iter().any(|end| name.ends_with(end))
        })
}

fn small_parts(path: &Path) -> Vec<String> {
    let parts = path.components().map(|part| part.as_os_str());
    let small = parts.map(|part| part.to_string_lossy().to_lowercase());
    small.collect()
}
