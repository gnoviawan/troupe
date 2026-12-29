//! A look at one file that a request names, and the host's own copy of it.
//!
//! The file is opened, and then the host looks at what it opened: where that
//! really is, and what it is by its bytes. A copy is a picture or a PDF, so no
//! other file ever gets into the folder. Nothing here writes a name or a path
//! into a log.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use sha2::{Digest, Sha256};

use crate::acp::quick_chat::home_dir;
use crate::acp::session::is_protected;
use crate::browser_automation::core::local_files::{
    is_secret, names_a_stream, open_regular, OpenedFile,
};
use crate::crew::rooms::files::{private_folder, type_of};
use crate::media_bytes::{MediaKind, MEDIA_TYPES};
use crate::path_validation::is_on_this_computer;
use crate::web::host_secrets;

/// The largest file that is shown.
pub(super) const MOST_BYTES: u64 = 10 * 1024 * 1024;
/// The most the copies for all requests hold together.
const MOST_OF_ALL: u64 = 40 * 1024 * 1024;
/// So much of a file says what it is.
const HEAD_BYTES: u64 = 1024;
const FOLDER: &str = "crew-request-files";

/// Two files with the same one hold the same.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Mark {
    pub(super) size: u64,
    hash: [u8; 32],
}

/// What tells a file from another one when the host has no copy of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    pub(super) size: u64,
    /// `None` on a disk that keeps no times.
    written: Option<SystemTime>,
}

impl Stamp {
    fn of(meta: &Metadata) -> Self {
        Self {
            size: meta.len(),
            written: meta.modified().ok(),
        }
    }
}

/// A file as the call names it, and the home folder and the folders of the member
/// who asks.
#[derive(Clone)]
pub(super) struct At {
    pub(super) named: String,
    pub(super) home: Option<PathBuf>,
    pub(super) folders: Vec<PathBuf>,
}

/// What a look at a file came to.
pub(super) enum Look {
    Copy(Kept),
    TooBig {
        stamp: Stamp,
        kind: MediaKind,
    },
    /// It is there, and no picture and no PDF.
    Other(Stamp),
    /// It is not there, or closed, or could not be read or copied.
    No,
}

/// The folder with the copies, for this user only.
pub(super) struct Folder {
    path: PathBuf,
    used: AtomicU64,
}

/// A copy. It is gone from the disk with the last one who holds this.
pub(crate) struct Kept {
    folder: Arc<Folder>,
    id: String,
    pub(super) kind: MediaKind,
    pub(crate) mime: &'static str,
    pub(super) mark: Mark,
}

impl PartialEq for Kept {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Kept {}

impl Folder {
    /// The folder below `dir`, without what a host that was stopped left there.
    /// It is made with the first copy.
    pub(super) fn empty(dir: &Path) -> Self {
        let path = dir.join(FOLDER);
        let is_there = fs::symlink_metadata(&path).is_ok_and(|there| there.is_dir());
        if is_there && fs::remove_dir_all(&path).is_err() {
            log::warn!("[crew-approvals] old copies of files in requests could not be removed");
        }
        Self {
            path,
            used: AtomicU64::new(0),
        }
    }

    /// A place for `size` bytes, when there is room for them.
    fn place(self: &Arc<Self>, size: u64, kind: MediaKind, mime: &'static str) -> Option<Kept> {
        let room = |used: u64| used.checked_add(size).filter(|all| *all <= MOST_OF_ALL);
        // `try_update` is newer than the oldest Rust this builds with.
        #[allow(deprecated)]
        let taken = self
            .used
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, room);
        if taken.is_err() {
            log::info!("[crew-approvals] no room for another copy of a file in a request");
            return None;
        }
        Some(Kept {
            folder: Arc::clone(self),
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            mime,
            mark: Mark {
                size,
                hash: [0; 32],
            },
        })
    }
}

impl Kept {
    pub(crate) fn path(&self) -> PathBuf {
        self.folder.path.join(&self.id)
    }

    fn create(&self) -> io::Result<File> {
        private_folder(&self.folder.path)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(self.path())
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.folder.used.fetch_sub(self.mark.size, Ordering::SeqCst);
        match fs::remove_file(self.path()) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                log::warn!("[crew-approvals] a copy of a file in a request could not be removed");
            }
            _ => {}
        }
    }
}

/// Looks at the file and copies it when it can be shown. Gives up at `until`.
pub(super) fn look(folder: &Arc<Folder>, at: &At, until: Instant) -> Look {
    look_at(folder, at, until).unwrap_or(Look::No)
}

fn look_at(folder: &Arc<Folder>, at: &At, until: Instant) -> Option<Look> {
    let OpenedFile { mut file, meta, .. } = open(at)?;
    let stamp = Stamp::of(&meta);
    let size = stamp.size;
    let mut head = Vec::new();
    (&file).take(HEAD_BYTES).read_to_end(&mut head).ok()?;
    let Some((kind, mime)) = shown_as(&head) else {
        return Some(Look::Other(stamp));
    };
    if size > MOST_BYTES {
        return Some(Look::TooBig { stamp, kind });
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut kept = folder.place(size, kind, mime)?;
    let mut copy = kept.create().ok()?;
    kept.mark.hash = read_all(&mut file, size, until, |part| copy.write_all(part))?;
    Some(Look::Copy(kept))
}

/// Whether the file still holds what `mark` was made of. `None` when it cannot
/// be read.
pub(super) fn is_same(at: &At, mark: &Mark, until: Instant) -> Option<bool> {
    let OpenedFile { mut file, meta, .. } = open(at)?;
    if meta.len() != mark.size {
        return Some(false);
    }
    let hash = read_all(&mut file, mark.size, until, |_| Ok(()))?;
    Some(hash == mark.hash)
}

/// Reads `file`, which has `size` bytes. One that grows or shrinks meanwhile is
/// still being written.
fn read_all(
    file: &mut File,
    size: u64,
    until: Instant,
    mut each: impl FnMut(&[u8]) -> io::Result<()>,
) -> Option<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut all = 0;
    loop {
        let read = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        all += read as u64;
        if all > size || Instant::now() > until {
            return None;
        }
        hasher.update(&buffer[..read]);
        each(&buffer[..read]).ok()?;
    }
    (all == size).then(|| hasher.finalize().into())
}

/// What a file that begins with `head` is shown as.
fn shown_as(head: &[u8]) -> Option<(MediaKind, &'static str)> {
    if head.trim_ascii_start().starts_with(b"%PDF-") {
        return Some((MediaKind::Pdf, "application/pdf"));
    }
    let found = type_of(head, "");
    let mut types = MEDIA_TYPES.iter();
    types
        .find(|(_, kind, mime)| *kind == MediaKind::Image && *mime == found)
        .map(|(_, kind, mime)| (*kind, *mime))
}

/// Opens the file when it is one that may be looked at: in the folder that the
/// call names, not through a link to somewhere else, and not closed.
fn open(at: &At) -> Option<OpenedFile> {
    let path = path_of(&at.named)?;
    let home = at.home.as_deref();
    let home = home.and_then(|home| home.canonicalize().ok());
    let is_whole = path.is_absolute();
    let path = if is_whole {
        path
    } else {
        home.as_ref()?.join(path)
    };
    let own = home.iter().chain(&at.folders).map(PathBuf::as_path);
    if !is_on_this_computer(&path, own) || names_a_stream(&path) {
        return None;
    }
    let folder = path.parent()?.canonicalize().ok()?;
    let opened = open_regular(&folder.join(path.file_name()?)).ok()?;
    let real = &opened.real;
    let below = home.and_then(|home| real.strip_prefix(home).ok().map(Path::to_path_buf));
    let is_led_out = real.parent() != Some(folder.as_path()) || (!is_whole && below.is_none());
    let place = below.as_deref().unwrap_or(real);
    let is_closed =
        host_secrets::snapshot().covers(real) || is_protected(place) || is_secret(place);
    (!is_led_out && !is_closed).then_some(opened)
}

/// The path that `named` says. A relative one is meant from the member's home.
fn path_of(named: &str) -> Option<PathBuf> {
    if named.contains("://") {
        let address = url::Url::parse(named).ok()?;
        let is_here = address.scheme() == "file" && address.host_str().is_none_or(str::is_empty);
        return is_here.then(|| address.to_file_path().ok()).flatten();
    }
    match named
        .strip_prefix("~/")
        .or_else(|| named.strip_prefix("~\\"))
    {
        Some(below) => Some(home_dir()?.join(below)),
        None => Some(PathBuf::from(named)),
    }
}
