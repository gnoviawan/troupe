//! One file of a row: what stands for its bytes, and how it fares.
//!
//! A file is opened first and looked at then, by what was opened. So a link that
//! somebody puts in its place, or in that of a folder on the way, leads nowhere.

use std::fs::{self, File, Metadata};
use std::io::{self, Read as _, Seek as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use troupe_protocol::ws::CrewMadeState;

use super::{look, told, Kind, Stamped, Told, HEAD_BYTES};
use crate::browser_automation::engine::files::opened_path;
use crate::crew::home::{open_regular, LET_GO_DIR};
use crate::crew::rooms::files::clean_name;
use crate::crew::store::now_ms;

/// The mark of a file up to this size is made of its bytes, that of a larger one
/// of its size and time.
pub(super) const MAX_READ: u64 = 50 * 1024 * 1024;
/// The same for one of many files.
pub(super) const MAX_READ_OF_MANY: u64 = 4 * 1024 * 1024;
/// A file written so shortly ago can be written again without another time.
const SETTLES_MS: u64 = 2_000;
const MARK_CHARS: usize = 16;

/// The bytes of a file as they were last seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Print {
    pub size: u64,
    /// Stands for the bytes.
    pub mark: String,
    /// The times and the number on the disk that go with them. While these stay,
    /// nobody has to read the bytes. `None` when they do not prove it.
    stamp: Option<String>,
}

impl Print {
    /// That of `file`, which was `was` before.
    pub fn of(file: &mut File, was: Option<&Self>, max_read: u64) -> io::Result<Self> {
        let is = file.metadata()?;
        let stamp = stamp(&is);
        let is_same = |was: &&Self| was.size == is.len() && was.stamp.as_ref() == Some(&stamp);
        if let Some(was) = was.filter(is_same) {
            return Ok(was.clone());
        }
        let mut bytes = Sha256::new();
        if is.len() <= max_read {
            file.rewind()?;
            io::copy(&mut file.by_ref().take(max_read), &mut bytes)?;
        } else {
            bytes.update(format!("{} {}", is.len(), written(&is)));
        }
        let after = file.metadata()?;
        let is_proof = self::stamp(&after) == stamp && is_settled(&after);
        Ok(Self {
            size: is.len(),
            mark: mark(bytes),
            stamp: is_proof.then_some(stamp),
        })
    }
}

fn mark(bytes: Sha256) -> String {
    let mut mark = format!("{:x}", bytes.finalize());
    mark.truncate(MARK_CHARS);
    mark
}

/// One mark for all of `files`, as the answer left them.
pub(super) fn mark_of_all(files: &[One]) -> String {
    let mut all = Sha256::new();
    for file in files {
        all.update(&file.made);
    }
    mark(all)
}

/// When a file was last written, in nanoseconds.
fn written(file: &Metadata) -> u128 {
    let at = file.modified().ok();
    let since = at.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    since.map_or(0, |since| since.as_nanos())
}

#[cfg(unix)]
fn stamp(file: &Metadata) -> String {
    use std::os::unix::fs::MetadataExt as _;
    let (touched, nanos) = (file.ctime(), file.ctime_nsec());
    format!("{} {touched}.{nanos} {}", written(file), file.ino())
}

#[cfg(not(unix))]
fn stamp(file: &Metadata) -> String {
    let born = file.created().ok();
    let born = born.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{} {}", written(file), born.unwrap_or_default().as_nanos())
}

fn is_settled(file: &Metadata) -> bool {
    let at = u64::try_from(written(file) / 1_000_000).unwrap_or(u64::MAX);
    now_ms().saturating_sub(at) > SETTLES_MS
}

/// What is at a place where a file was.
pub(super) enum There {
    It(File),
    Gone,
    /// Nobody can tell now.
    Away,
}

/// Opens the file `at`, below `home` or a whole path, when it is one that may be
/// shown and handed out.
pub(super) fn open(home: &Path, at: &str) -> There {
    // A whole path takes the place of `home`.
    let path = home.join(at);
    let is_file = |path: &Path| fs::symlink_metadata(path).map(|there| there.is_file());
    let file = match open_regular(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let is_below = !Path::new(at).is_absolute();
            let holder = if is_below { Some(home) } else { path.parent() };
            let is_there = holder.is_some_and(Path::is_dir);
            return if is_there { There::Gone } else { There::Away };
        }
        // A link or a folder is there instead.
        Err(_) if is_file(&path).is_ok_and(|is_file| !is_file) => return There::Gone,
        Err(_) => return There::Away,
    };
    let is_at_its_place = opened_path(&file).is_ok_and(|real| real == path);
    let below = path.strip_prefix(home).ok();
    if is_at_its_place && !look::is_closed(&path, below, &usual_home(home)) {
        There::It(file)
    } else {
        There::Gone
    }
}

/// The home folder of a member who was let go is one folder deeper than it was.
/// What is elsewhere is judged from where it was.
fn usual_home(home: &Path) -> PathBuf {
    let holder = home.parent().filter(|holder| holder.ends_with(LET_GO_DIR));
    let crew = holder.and_then(Path::parent);
    crew.zip(home.file_name())
        .map_or_else(|| home.to_path_buf(), |(crew, name)| crew.join(name))
}

/// The first bytes of `file`.
pub(super) fn head(file: &mut File) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    file.rewind()?;
    file.take(HEAD_BYTES as u64).read_to_end(&mut head)?;
    Ok(head)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct One {
    /// Below the home folder, or its whole path when it is elsewhere.
    pub at: String,
    pub kind: Kind,
    pub fits: bool,
    /// The mark of what the answer made.
    pub made: String,
    /// What was last seen there.
    pub now: Print,
    pub state: CrewMadeState,
}

impl One {
    /// The file that an answer just made. `None` when it is there no more.
    pub fn new(home: &Path, file: &Stamped, max_read: u64) -> Option<Self> {
        let at = file.below.as_ref().unwrap_or(&file.path).to_str()?;
        let There::It(mut file) = open(home, at) else {
            return None;
        };
        let now = Print::of(&mut file, None, max_read).ok()?;
        let Told { kind, fits } = told(&name(at), &head(&mut file).ok()?);
        Some(Self {
            at: at.to_string(),
            kind,
            fits,
            made: now.mark.clone(),
            now,
            state: CrewMadeState::Here,
        })
    }

    pub fn is_elsewhere(&self) -> bool {
        Path::new(&self.at).is_absolute()
    }

    /// What it is called, without marks nobody sees: one of them can make the
    /// name of a program read like that of a PDF.
    pub fn name(&self) -> String {
        clean_name(&name(&self.at))
    }

    /// Looks at the file again.
    pub fn look(&mut self, home: &Path, max_read: u64) {
        self.state = match open(home, &self.at) {
            There::It(mut file) => match self.see(&mut file, max_read) {
                Ok(()) if self.now.mark == self.made => CrewMadeState::Here,
                Ok(()) => CrewMadeState::Changed,
                Err(_) => CrewMadeState::Away,
            },
            There::Gone => CrewMadeState::Gone,
            There::Away => CrewMadeState::Away,
        };
    }

    fn see(&mut self, file: &mut File, max_read: u64) -> io::Result<()> {
        let now = Print::of(file, Some(&self.now), max_read)?;
        if now.mark != self.now.mark {
            let Told { kind, fits } = told(&self.name(), &head(file)?);
            (self.kind, self.fits) = (kind, fits);
        }
        self.now = now;
        Ok(())
    }

    /// Whether the file is now the one at `at`, which was moved or renamed.
    pub fn follow(&mut self, home: &Path, to: &Stamped, max_read: u64) -> bool {
        let is_as_long = fs::metadata(&to.path).is_ok_and(|to| to.len() == self.now.size);
        let there = is_as_long.then(|| Self::new(home, to, max_read)).flatten();
        let Some(there) = there.filter(|there| there.now.mark == self.now.mark) else {
            return false;
        };
        let state = if there.made == self.made {
            CrewMadeState::Here
        } else {
            CrewMadeState::Changed
        };
        let made = std::mem::take(&mut self.made);
        *self = Self {
            made,
            state,
            ..there
        };
        true
    }
}

pub(super) fn name(at: &str) -> String {
    let name = Path::new(at).file_name();
    name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}
