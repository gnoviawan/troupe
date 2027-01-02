//! A member's home folder, `<data dir>/crew/<member-id>/`: `ROLE.md` (the
//! source of truth for the role text) and `MEMORY.md`. A member who is let
//! go has the folder moved to `crew/.let-go/<id>-<epoch ms>/`; files are
//! never deleted.
//!
//! Every path here is built from a [`MemberId`], which only exists for an id
//! that passed the slug check. A checked name is not enough on disk, where a
//! folder can be swapped for a link: [`CrewHomes::checked_home`] and
//! [`CrewHomes::checked_parked`] answer a folder only when it is a real
//! folder whose real path sits directly in the crew root (or its
//! `.let-go/`), and every write, launch and reopen goes through them.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::model::{MemberId, MAX_PARKED_NAME_BYTES, MAX_ROLE_BYTES};
use crate::acp::atomic_file;
use crate::path_validation::plain_windows_client_path;

pub const ROLE_FILE: &str = "ROLE.md";
pub const MEMORY_FILE: &str = "MEMORY.md";
/// Where let-go folders go, below the crew root.
pub const LET_GO_DIR: &str = ".let-go";

/// A member's ROLE.md as a view carries it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleText {
    pub text: String,
    /// The file is longer than the reader's cap; `text` holds only part of it.
    pub truncated: bool,
}

/// The crew root: `<data dir>/crew/`.
#[derive(Debug, Clone)]
pub struct CrewHomes {
    root: PathBuf,
    /// The root's real path, worked out once from its parent (which exists
    /// before the root does), so a recorded path is matched against it with
    /// no disk read. `None` when the parent could not be resolved.
    real_root: Option<PathBuf>,
}

impl CrewHomes {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        let real_root = root
            .parent()
            .zip(root.file_name())
            .and_then(|(parent, name)| {
                let real = std::fs::canonicalize(parent).ok()?;
                let text = crate::path_validation::strip_verbatim_prefix(&real.to_string_lossy())
                    .into_owned();
                Some(PathBuf::from(text).join(name))
            });
        Self { root, real_root }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether `path` is in the crew folder, by its text alone (as given, or
    /// below the root's real path): no disk read.
    #[must_use]
    pub fn holds_path(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
            || self
                .real_root
                .as_ref()
                .is_some_and(|real| path.starts_with(real))
    }

    /// Whether `path` is the home of a member itself, by its text alone. What
    /// lies in a home can come from anywhere, as a repository the member got.
    #[must_use]
    pub fn is_home(&self, path: &Path) -> bool {
        if cfg!(windows) {
            let roots = [Some(&self.root), self.real_root.as_ref()];
            let path = path.to_string_lossy();
            let mut roots = roots
                .into_iter()
                .flatten()
                .map(|root| root.to_string_lossy());
            return roots.any(|root| windows_is_home(&path, &root));
        }
        let named = path.file_name().and_then(|name| name.to_str());
        named.is_some_and(|name| !name.starts_with('.'))
            && path.parent().is_some_and(|parent| {
                parent == self.root || self.real_root.as_deref() == Some(parent)
            })
    }

    /// The member's home folder.
    #[must_use]
    pub fn home_dir(&self, id: &MemberId) -> PathBuf {
        self.root.join(id.as_str())
    }

    /// A let-go folder below `.let-go/`, by its checked name (see
    /// [`is_parked_name`]).
    #[must_use]
    pub fn parked_dir(&self, name: &str) -> PathBuf {
        self.root.join(LET_GO_DIR).join(name)
    }

    /// The member's home, made when missing, as its real path. Refused when
    /// the home is a link or a file, or its real path is not directly in the
    /// real crew root.
    pub fn checked_home(&self, id: &MemberId) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.root)?;
        let home = self.home_dir(id);
        match std::fs::create_dir(&home) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        contained(&home, &std::fs::canonicalize(&self.root)?)
    }

    /// The real path of the let-go folder `.let-go/<name>`, refused like
    /// [`Self::checked_home`] when it is not a real folder in the real
    /// `.let-go/`, itself a real folder in the crew root.
    pub fn checked_parked(&self, name: &str) -> io::Result<PathBuf> {
        let root = std::fs::canonicalize(&self.root)?;
        let parked_root = contained(&self.root.join(LET_GO_DIR), &root)?;
        contained(&self.parked_dir(name), &parked_root)
    }

    /// Create the folder and its files when missing, then write `role` to
    /// ROLE.md when given. ROLE.md is replaced through a temp file and a
    /// rename. A pre-rename failure keeps the old role; a sync failure can
    /// leave the new role visible. An existing MEMORY.md
    /// is never touched. Returns whether ROLE.md was replaced.
    pub fn ensure(
        &self,
        id: &MemberId,
        role: Option<&str>,
    ) -> Result<bool, atomic_file::ReplaceError> {
        let home = self.checked_home(id)?;
        let memory_path = home.join(MEMORY_FILE);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&memory_path)
        {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let role_path = home.join(ROLE_FILE);
        match role {
            Some(role) => atomic_file::replace_tracked(&role_path, role.as_bytes())?,
            None if !role_path.try_exists()? => atomic_file::replace_tracked(&role_path, b"")?,
            None => return Ok(false),
        }
        Ok(true)
    }

    /// The member's ROLE.md, read up to [`MAX_ROLE_BYTES`]; empty when the
    /// file is missing or unreadable, or is not a regular file (a link, a
    /// pipe or a device is never opened for reading). Blocking: async
    /// callers run it on a blocking thread.
    #[must_use]
    pub fn read_role(&self, id: &MemberId) -> RoleText {
        self.role_if_readable(id).unwrap_or_default()
    }

    /// [`Self::read_role`], but `None` when there is a file that could not be
    /// read.
    #[must_use]
    pub fn role_if_readable(&self, id: &MemberId) -> Option<RoleText> {
        let home =
            std::fs::canonicalize(&self.root).and_then(|root| contained(&self.home_dir(id), &root));
        match home.and_then(|home| read_capped(&home.join(ROLE_FILE))) {
            Ok(role) => Some(role),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Some(RoleText::default()),
            Err(error) => {
                log::warn!("[crew] could not read the role of {id}: {error}");
                None
            }
        }
    }

    /// The real path of the member's existing home, for removing it.
    /// Refused like [`Self::checked_home`], and also when the crew root
    /// itself is a link or a file, so nothing outside Crew is removed.
    pub fn removable_home(&self, id: &MemberId) -> io::Result<PathBuf> {
        if !std::fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(io::Error::other(format!(
                "{} is a link or a file, not a folder",
                self.root.display()
            )));
        }
        contained(&self.home_dir(id), &std::fs::canonicalize(&self.root)?)
    }

    /// A free name below `.let-go/` for the member's folder, or `None`
    /// when the member has no folder to move.
    pub fn plan_let_go(&self, id: &MemberId, at: u64) -> io::Result<Option<String>> {
        if !self.home_dir(id).try_exists()? {
            return Ok(None);
        }
        let mut name = format!("{id}-{at}");
        let mut attempt = 1_u64;
        while self.parked_dir(&name).try_exists()? {
            name = format!("{id}-{at}-{attempt}");
            attempt = attempt
                .checked_add(1)
                .ok_or_else(|| io::Error::other("no free parked name"))?;
        }
        if !is_parked_name(id, &name) {
            return Err(io::Error::other("parked name exceeds the limit"));
        }
        Ok(Some(name))
    }

    /// Move the member's folder to `.let-go/<name>` and make the move
    /// durable (both parent folders are synced on Unix). Refused, moving
    /// nothing, when `.let-go/` is a link or a file, or its real path is not
    /// directly in the real crew root: the files never leave Crew.
    pub fn park(&self, id: &MemberId, name: &str) -> io::Result<()> {
        let root = std::fs::canonicalize(&self.root)?;
        let parked_root = self.root.join(LET_GO_DIR);
        match std::fs::create_dir(&parked_root) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        contained(&parked_root, &root)?;
        let home_real = contained(&self.home_dir(id), &root)?;
        let parked_real = contained(&parked_root, &root)?;
        std::fs::rename(home_real, parked_real.join(name))?;
        self.sync_parked()
    }

    /// The names of the folders under `.let-go/`; none when it is missing,
    /// a link, or not a folder.
    pub fn parked_names(&self) -> io::Result<Vec<String>> {
        let parked_root = self.root.join(LET_GO_DIR);
        let metadata = match std::fs::symlink_metadata(&parked_root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        if !metadata.is_dir() {
            return Ok(Vec::new());
        }
        let entries = std::fs::read_dir(&parked_root)?;
        let mut names = Vec::new();
        for entry in entries {
            if let Ok(name) = entry?.file_name().into_string() {
                names.push(name);
            }
        }
        Ok(names)
    }
    /// Retry both durability barriers even when the rename already landed.
    pub fn sync_parked(&self) -> io::Result<()> {
        atomic_file::sync_directory(&self.root)?;
        atomic_file::sync_directory(&self.root.join(LET_GO_DIR))
    }
}

/// The Windows half of [`CrewHomes::is_home`], for every system to test. There the
/// real path of a folder begins with `\\?\`, and capitals in a path make no difference.
fn windows_is_home(path: &str, root: &str) -> bool {
    let spelled = |path: &str| plain_windows_client_path(path).to_lowercase();
    let (path, root) = (spelled(path), spelled(root));
    let named = path.strip_prefix(root.trim_end_matches('\\'));
    let named = named.and_then(|rest| rest.strip_prefix('\\'));
    named.is_some_and(|name| !name.is_empty() && !name.starts_with('.') && !name.contains('\\'))
}

/// Whether `name` is a let-go folder name this build makes for `id`:
/// `<id>-<digits>` with an optional `-<digits>` suffix. The stamp has no
/// minimum length, so `ana-2-17` is a name for both `ana` and `ana-2`: each
/// is kept from being hired again.
#[must_use]
pub fn is_parked_name(id: &MemberId, name: &str) -> bool {
    name.len() <= MAX_PARKED_NAME_BYTES
        && name
            .strip_prefix(id.as_str())
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|stamp| {
                let mut parts = stamp.split('-');
                let numeric =
                    |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
                parts.next().is_some_and(numeric)
                    && parts.next().is_none_or(numeric)
                    && parts.next().is_none()
            })
}

/// When the member `id` was let go (epoch ms), as the let-go folder name
/// `name` proves; `None` for a name that could be another member's. Stricter
/// than [`is_parked_name`], which only refuses a hire: here the part right
/// after `<id>-` is a real stamp and the attempt after it is not, so
/// `ana-2-1766380000000` proves the let-go of `ana-2` and says nothing of
/// `ana`.
#[must_use]
pub fn let_go_stamp(id: &MemberId, name: &str) -> Option<u64> {
    /// The digits of an epoch ms from 2001 to 2286.
    const STAMP_DIGITS: usize = 13;
    if !is_parked_name(id, name) {
        return None;
    }
    let mut parts = name
        .strip_prefix(id.as_str())?
        .strip_prefix('-')?
        .split('-');
    let stamp = parts.next()?;
    let attempt = parts.next().unwrap_or("");
    if stamp.len() != STAMP_DIGITS || stamp.starts_with('0') || attempt.len() >= STAMP_DIGITS {
        return None;
    }
    stamp.parse().ok()
}

/// Whether a let-go folder (or a record naming one) called `name` keeps
/// `id` from being hired again. A name that is no let-go name for any id
/// blocks every id it starts with, so a folder whose owner cannot be told
/// is never handed to a new hire.
#[must_use]
pub fn parked_name_blocks(id: &MemberId, name: &str) -> bool {
    let starts_with_id = name
        .strip_prefix(id.as_str())
        .is_some_and(|rest| rest.starts_with('-'));
    starts_with_id && (is_parked_name(id, name) || !has_parked_owner(name))
}

/// Whether `name` is a let-go name for some valid member id.
fn has_parked_owner(name: &str) -> bool {
    name.match_indices('-')
        .any(|(at, _)| MemberId::parse(&name[..at]).is_ok_and(|owner| is_parked_name(&owner, name)))
}

/// `path` as its real path when it is a real folder (not a link) whose
/// real parent is `parent`, which the caller passes already real.
pub(super) fn contained(path: &Path, parent: &Path) -> io::Result<PathBuf> {
    if !std::fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::other(format!(
            "{} is a link or a file, not a folder",
            path.display()
        )));
    }
    let real = std::fs::canonicalize(path)?;
    if real.parent() != Some(parent) {
        return Err(io::Error::other(format!(
            "{} is outside the crew folder",
            path.display()
        )));
    }
    Ok(real)
}

pub(super) fn read_capped(path: &Path) -> io::Result<RoleText> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let file = open_regular(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_ROLE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > MAX_ROLE_BYTES;
    if truncated {
        bytes.truncate(MAX_ROLE_BYTES);
        // The cut may split a character: keep the whole ones before it.
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() {
                bytes.truncate(error.valid_up_to());
            }
        }
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(RoleText { text, truncated })
}

/// `path` as its last `cap` bytes rather than its start, with the same
/// regular-file and no-link-open checks as [`read_capped`]. When the cut
/// starts inside a UTF-8 character, the partial character is dropped. Bytes
/// that are not UTF-8 read as replacement characters, so the text is for
/// showing only: never write it back.
pub(super) fn read_capped_tail(path: &Path, cap: usize) -> io::Result<RoleText> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut file = open_regular(path)?;
    let len = file.metadata()?.len();
    let cap = cap as u64;
    let start = len.saturating_sub(cap);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(cap + 1).read_to_end(&mut bytes)?;
    let truncated = start > 0 || bytes.len() as u64 > cap;
    bytes.truncate(cap as usize);
    if start > 0 {
        let boundary = bytes
            .iter()
            .position(|byte| (*byte & 0xC0) != 0x80)
            .unwrap_or(bytes.len());
        bytes.drain(..boundary);
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(RoleText { text, truncated })
}

/// The first `cap` bytes of `path` as they are, with the checks of
/// [`read_capped`].
pub(super) fn read_start(path: &Path, cap: usize) -> io::Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    open_regular(path)?
        .take(cap as u64)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Open `path` for reading without following a link or waiting on a pipe,
/// and refuse anything but a regular file: the check before the open can be
/// raced.
pub(super) fn open_regular(path: &Path) -> io::Result<std::fs::File> {
    open_checked(path, std::fs::OpenOptions::new().read(true))
}

/// `path` opened to read it and add to its end, made when missing, with the
/// checks of [`open_regular`]. Each write goes after what is there by then.
pub(super) fn open_to_append(path: &Path) -> io::Result<std::fs::File> {
    open_checked(
        path,
        std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true),
    )
}

fn open_checked(path: &Path, options: &mut std::fs::OpenOptions) -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.file_type().is_symlink() {
        return Err(io::Error::other("not a regular file"));
    }
    Ok(file)
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod home_tests;
