//! The pictures and files people send to a group. The host keeps the bytes in
//! one folder of its own next to the store, by id and never by name, and puts a
//! copy in the home folder of everybody who is given one.
//!
//! What a client says about a file is only a hint: the host reads the size and
//! the type from the bytes, and takes the name as a label ([`clean_name`]).

use std::collections::HashSet;
use std::fs;
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::store::cut;
use crate::acp::atomic_file;
use crate::crew::home::contained;
use crate::path_validation::is_windows_device_name;

/// The most files one message may have.
pub const MAX_FILES: usize = 8;
/// The most one file may hold, in bytes.
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
/// A name as it is kept, in bytes. A copy's name has nine more.
const MAX_NAME_BYTES: usize = 160;
/// The longest ending a cut name keeps.
const MAX_ENDING_BYTES: usize = 16;
const MAX_TYPE_BYTES: usize = 100;
/// A file nobody can tell more about.
pub const ANY_TYPE: &str = "application/octet-stream";
/// The pictures an agent may be given as such.
const FOR_AGENTS: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// The largest picture an agent is given as such: 5 MiB in base64. The service
/// behind an agent refuses a larger one, and with it the whole message.
const MAX_SHOWN_BYTES: u64 = 3_932_160;
/// The most all pictures of one message may hold that an agent is given as such.
const MAX_ALL_SHOWN_BYTES: u64 = 15 * 1024 * 1024;

/// A copy takes no longer to write than this.
const HALF_WRITTEN_FOR: Duration = Duration::from_secs(60);

/// The host's folder, next to the store.
const FOLDER: &str = "crew-room-files";
/// Where a member keeps what belongs to its groups, below its home.
const GROUPS: &str = "groups";
/// Where the copies go, below the folder of the group.
const COPIES: &str = "files";

/// A file as clients know it. They get no path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomFile {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
}

impl RoomFile {
    #[must_use]
    pub fn is_picture(&self) -> bool {
        self.mime_type.starts_with("image/")
    }

    /// Whether an agent that takes pictures may be given this one as such.
    #[must_use]
    pub fn is_for_agents(&self) -> bool {
        FOR_AGENTS.contains(&self.mime_type.as_str())
    }

    /// The name of its copies. The id keeps two files of one name apart.
    #[must_use]
    pub fn copy_name(&self) -> String {
        format!("{}-{}", cut(&self.id, 8), plain_name(&self.name))
    }

    /// Whether its copies are called as the person called it.
    #[must_use]
    pub fn has_plain_name(&self) -> bool {
        plain_name(&self.name) == self.name
    }
}

/// Whether `id` is an id as this host takes it, which is safe as a file name.
#[must_use]
pub fn is_file_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|known| known.to_string() == id)
}

/// `raw` as a label that names a file on every system: its last part, without
/// control characters and marks nobody sees, not too long, and not a name
/// Windows keeps for itself.
#[must_use]
pub fn clean_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|c| !c.is_control() && !is_unseen(*c))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '`' => '_',
            c => c,
        })
        .collect();
    let name = kept.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return "file".to_string();
    }
    let name = shorten(name);
    if is_windows_device_name(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// `name` as a file is called in a member's home. An agent puts the path into a
/// shell, and whoever made the file chose its name, so only letters of every
/// script, digits, `.`, `-` and `_` stay.
fn plain_name(name: &str) -> String {
    let mut plain = String::with_capacity(name.len());
    for c in name.chars() {
        // An accent may be a character of its own, behind its letter.
        let is_accent = matches!(c, '\u{300}'..='\u{36f}') && !plain.is_empty();
        if c.is_alphanumeric() || c == '_' || is_accent {
            plain.push(c);
        } else if c == '.' {
            plain.truncate(plain.trim_end_matches('-').len());
            if plain.is_empty() {
                plain.push_str("file");
            }
            plain.push('.');
        } else if !plain.is_empty() && !plain.ends_with(['-', '.']) {
            plain.push('-');
        }
    }
    plain.truncate(plain.trim_end_matches(['-', '.']).len());
    if plain.is_empty() {
        return "file".to_string();
    }
    plain
}

/// Marks that change how a name reads without being seen. A model reads the tag
/// characters, from U+E0000 on.
pub(in crate::crew) fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{61c}' | '\u{e0000}'..='\u{e007f}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// The start of a long `name`, and its ending.
fn shorten(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_string();
    }
    let ending = name
        .rsplit_once('.')
        .map(|(_, ending)| ending)
        .filter(|ending| !ending.is_empty() && ending.len() <= MAX_ENDING_BYTES);
    match ending {
        Some(ending) => {
            let stem = cut(name, MAX_NAME_BYTES - ending.len() - 1);
            format!("{}.{ending}", stem.trim_end_matches(['.', ' ']))
        }
        None => cut(name, MAX_NAME_BYTES)
            .trim_end_matches(['.', ' '])
            .to_string(),
    }
}

/// The type of `bytes`. A picture is one only when the bytes say so; for the
/// rest what the client `claimed` is kept as a label.
#[must_use]
pub fn type_of(bytes: &[u8], claimed: &str) -> String {
    let picture = crate::chat_image::mime_of(bytes, None);
    // Two letters or a word make these, and a text may begin with them. What they
    // are has zeros near its start, and no text has one.
    let may_be_text = |picture: &String| {
        matches!(picture.as_str(), "image/bmp" | "image/avif") && !bytes.contains(&0)
    };
    if let Some(picture) = picture.filter(|picture| !may_be_text(picture)) {
        return picture;
    }
    let claimed = claimed.split(';').next().unwrap_or_default().trim();
    let is_part = |part: &str| {
        let is_known = |c: char| c.is_ascii_alphanumeric() || "+-._".contains(c);
        !part.is_empty() && part.chars().all(is_known)
    };
    let is_type = claimed
        .split_once('/')
        .is_some_and(|(kind, rest)| is_part(kind) && is_part(rest));
    if !is_type || claimed.len() > MAX_TYPE_BYTES {
        return ANY_TYPE.to_string();
    }
    match claimed.to_ascii_lowercase() {
        claimed if claimed.starts_with("image/") => ANY_TYPE.to_string(),
        claimed => claimed,
    }
}

/// The ids of those of `files` that an agent is given as pictures: the first ones
/// that fit. It opens the others from its folder.
#[must_use]
pub fn shown_to_agents(files: &[RoomFile]) -> HashSet<&str> {
    let mut left = MAX_ALL_SHOWN_BYTES;
    let mut shown = HashSet::new();
    for file in files.iter().filter(|file| file.is_for_agents()) {
        if file.size <= MAX_SHOWN_BYTES && file.size <= left {
            left -= file.size;
            shown.insert(file.id.as_str());
        }
    }
    shown
}

/// The words that stand for a message without any, for clients and members that
/// know nothing of its files.
#[must_use]
pub fn stand_in(files: &[RoomFile]) -> String {
    let what = if files.iter().all(RoomFile::is_picture) {
        "picture"
    } else {
        "file"
    };
    match files.len() {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}

/// The folder with the bytes, for this user only.
#[derive(Debug)]
pub struct RoomFiles {
    folder: PathBuf,
    /// The threads that wrote or read bytes.
    #[cfg(test)]
    pub(crate) used_on: parking_lot::Mutex<Vec<std::thread::ThreadId>>,
    /// The next one that reads bytes panics.
    #[cfg(test)]
    pub(crate) breaks: std::sync::atomic::AtomicBool,
}

impl RoomFiles {
    /// The folder next to the store at `store`. It is made with the first file.
    #[must_use]
    pub fn beside(store: &Path) -> Self {
        Self {
            folder: store.with_file_name(FOLDER),
            #[cfg(test)]
            used_on: parking_lot::Mutex::default(),
            #[cfg(test)]
            breaks: std::sync::atomic::AtomicBool::default(),
        }
    }

    /// Where the bytes of `id` are. Refused for what is no file id.
    pub fn path(&self, id: &str) -> io::Result<PathBuf> {
        if !is_file_id(id) {
            return Err(io::Error::new(ErrorKind::InvalidInput, "no file id"));
        }
        Ok(self.folder.join(id))
    }

    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.path(id)
            .and_then(fs::symlink_metadata)
            .is_ok_and(|found| found.is_file())
    }

    /// Where `id` waits until all of it is here.
    fn part_path(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.path(id)?.with_extension("part"))
    }

    /// Puts `bytes` behind the first `at` bytes of what waits of `id`, and over
    /// what a write that failed left there. As [`Self::read`]: not for a thread
    /// that serves others.
    pub fn write_part(&self, id: &str, at: u64, bytes: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        self.used_on.lock().push(std::thread::current().id());
        let path = self.part_path(id)?;
        private_folder(&self.folder)?;
        let is_first = at == 0;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(is_first).truncate(is_first);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(bytes)
    }

    /// What waits of `id`.
    pub fn read_part(&self, id: &str) -> io::Result<Vec<u8>> {
        self.read_at(&self.part_path(id)?)
    }

    /// All of `id` is here: what waits of it is the file from here on.
    pub fn keep_part(&self, id: &str) -> io::Result<()> {
        let part = self.part_path(id)?;
        // Windows syncs only what is open for writing.
        let written = fs::OpenOptions::new().write(true).open(&part)?;
        written.sync_all()?;
        drop(written);
        fs::rename(&part, self.path(id)?)?;
        atomic_file::sync_directory(&self.folder)
    }

    /// Fine when nothing waits.
    pub fn remove_part(&self, id: &str) -> io::Result<()> {
        gone_is_fine(fs::remove_file(self.part_path(id)?))
    }

    /// A whole file at once.
    #[cfg(test)]
    pub fn write(&self, id: &str, bytes: &[u8]) -> io::Result<()> {
        self.write_part(id, 0, bytes)?;
        self.keep_part(id)
    }

    pub fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        self.read_at(&self.path(id)?)
    }

    fn read_at(&self, path: &Path) -> io::Result<Vec<u8>> {
        #[cfg(test)]
        {
            self.used_on.lock().push(std::thread::current().id());
            let breaks = self.breaks.swap(false, std::sync::atomic::Ordering::SeqCst);
            assert!(!breaks, "a test wants a panic here");
        }
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        fs::read(path)
    }

    /// Removes every file but those of `ids`: parts, and what a host that
    /// stopped in between left. Answers how many went.
    pub fn keep_only(&self, ids: &HashSet<String>) -> io::Result<usize> {
        match fs::symlink_metadata(&self.folder) {
            Ok(there) if there.is_dir() => {}
            Ok(_) => return Err(io::Error::other("the folder of the files is not a folder")),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error),
        }
        let mut removed = 0;
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let is_known = entry
                .file_name()
                .to_str()
                .is_some_and(|id| ids.contains(id));
            if !is_known && !entry.file_type()?.is_dir() {
                gone_is_fine(fs::remove_file(entry.path()))?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Fine when it is gone already.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        gone_is_fine(fs::remove_file(self.path(id)?))
    }
}

/// Makes `folder` when it is missing and keeps other users out of it. Refused
/// when it is a link or a file.
pub(in crate::crew) fn private_folder(folder: &Path) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut maker = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    match maker.create(folder) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::Error::other("the folder of the files is not a folder"));
    }
    #[cfg(unix)]
    fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

fn gone_is_fine(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Where a member finds the copy `name` of a file of `group`, from its home.
#[must_use]
pub fn copy_path(group: &str, name: &str) -> String {
    format!("{GROUPS}/{group}/{COPIES}/{name}")
}

/// Puts the copy `name` of a file of `group` into `home`, which is real. One
/// that is there stays as it is: it is the member's to change. Nothing is
/// written through a link the member put in the way.
pub fn put_copy(home: &Path, group: &str, name: &str, bytes: &[u8]) -> io::Result<()> {
    put_in(home, &[GROUPS, group, COPIES], name, bytes)
}

/// [`put_copy`] in the folder below `home` that `folders` lead to.
pub fn put_in(home: &Path, folders: &[&str], name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut folder = home.to_path_buf();
    for part in folders {
        let next = folder.join(part);
        match fs::create_dir(&next) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        folder = contained(&next, &folder)?;
    }
    let path = folder.join(name);
    match fs::symlink_metadata(&path) {
        Ok(there) if there.is_file() => Ok(()),
        Ok(_) => Err(io::Error::other("something else has the name of the copy")),
        Err(error) if error.kind() == ErrorKind::NotFound => atomic_file::replace(&path, bytes),
        Err(error) => Err(error),
    }
}

/// Takes the copy `name` out of `home` again, and the folders it was in when
/// nothing is left there. One that is no longer what the host wrote stays: it is
/// the member's own by now.
pub fn remove_copy(home: &Path, group: &str, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut folders = vec![home.to_path_buf()];
    for part in [GROUPS, group, COPIES] {
        let parent = folders[folders.len() - 1].clone();
        let next = parent.join(part);
        match fs::symlink_metadata(&next) {
            Ok(there) if there.is_dir() => folders.push(contained(&next, &parent)?),
            // A link or a file is not the host's.
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        }
    }
    remove_half_written(&folders[3], name)?;
    let path = folders[3].join(name);
    match fs::symlink_metadata(&path) {
        Ok(there) => {
            let is_as_long = there.is_file() && there.len() == bytes.len() as u64;
            if is_as_long && fs::read(&path)? == bytes {
                gone_is_fine(fs::remove_file(&path))?;
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // Only what is empty goes.
    if fs::remove_dir(&folders[3]).is_ok() {
        let _ = fs::remove_dir(&folders[2]);
    }
    Ok(())
}

/// Removes what a host that stopped while it wrote the copy `name` left of it.
fn remove_half_written(folder: &Path, name: &str) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if atomic_file::is_stale_temp(&path, name, HALF_WRITTEN_FOR) {
            gone_is_fine(fs::remove_file(path))?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
