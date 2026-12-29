//! The files that an answer links, and whether they may leave this computer.
//!
//! Only a file in the home of the teammate who names it, by its real path: a
//! link that leads out of there is as good as the place it leads to. Not one
//! from the folder of a group that keeps to itself, not one that is hidden, and
//! not the teammate's notes, which may have something from such a group in them.
//! This is looked at when the answer is written down and again when the file is sent,
//! since a day may lie between the two.

use std::path::{Component, Path, PathBuf};

use percent_encoding::percent_decode_str;

use crate::crew::home::{read_start, MEMORY_FILE};
use crate::crew::model::CrewState;
use crate::crew::secrets::contains_secret;

/// So many files go with one answer.
pub(super) const MOST: usize = 5;
/// The folder in a home that has one for each group.
const GROUPS: &str = "groups";
/// A file up to this size is looked through for a password.
const LOOKS_THROUGH: usize = 2 * 1024 * 1024;

/// What a link leads to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// The real path of a file that may go.
    HasIt(PathBuf),
    /// There is one, and it may not.
    StaysHere,
    Nothing,
}

/// Why a file does not go out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stays {
    /// It is not there any more, or is not one that may go.
    NotAllowed,
    TooBig,
    Secret,
}

/// What `address` in an answer leads to, for a teammate whose home really is at
/// `home`.
pub(super) fn find(home: &Path, address: &str, crew: &CrewState) -> Found {
    let address = address.strip_prefix("file://").unwrap_or(address);
    let decoded = percent_decode_str(address).decode_utf8_lossy();
    let bare = without_line(&decoded);
    // As it stands first: a name may have any of these marks in it.
    let paths = [address, &*decoded, bare].map(|path| home.join(path));
    let Some(path) = paths.iter().find(|path| path.is_file()) else {
        return Found::Nothing;
    };
    match may_go(home, path, crew) {
        Some(path) => Found::HasIt(path),
        None => Found::StaysHere,
    }
}

/// `path` without the line it points to: `#L12` or `:12`.
fn without_line(path: &str) -> &str {
    let path = path.split_once('#').map_or(path, |(path, _)| path);
    match path.rsplit_once(':') {
        Some((path, line)) if !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit()) => path,
        _ => path,
    }
}

/// The real path of `path` when it is one that may go.
fn may_go(home: &Path, path: &Path, crew: &CrewState) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    let inside = real.strip_prefix(home).ok()?;
    let mut parts = Vec::new();
    for part in inside.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        let part = part.to_str()?;
        if part.starts_with('.') {
            return None;
        }
        parts.push(part);
    }
    let is_allowed = match parts[..] {
        [name] => name != MEMORY_FILE,
        // One that is not known any more may have been such a group.
        [GROUPS, group, ..] => crew
            .group(group)
            .is_some_and(|group| !group.keeps_to_itself),
        _ => true,
    };
    is_allowed.then_some(real)
}

/// The bytes of the file at `path`, which [`find`] found some time ago, up to
/// `most` of them. It reads the disk.
pub(super) fn read(
    home: &Path,
    path: &Path,
    crew: &CrewState,
    most: u64,
) -> Result<Vec<u8>, Stays> {
    let is_the_same = || may_go(home, path, crew).is_some_and(|real| real == path);
    if !is_the_same() {
        return Err(Stays::NotAllowed);
    }
    let most = usize::try_from(most).unwrap_or(usize::MAX - 1);
    let bytes = read_start(path, most + 1).map_err(|_| Stays::NotAllowed)?;
    if bytes.len() > most {
        return Err(Stays::TooBig);
    }
    // A folder on the way may have become a link in that moment.
    if !is_the_same() {
        return Err(Stays::NotAllowed);
    }
    let text = Some(&bytes).filter(|bytes| bytes.len() <= LOOKS_THROUGH);
    let text = text.and_then(|bytes| std::str::from_utf8(bytes).ok());
    if text.is_some_and(contains_secret) {
        return Err(Stays::Secret);
    }
    Ok(bytes)
}

/// The name that the file at `path` has on the phone.
pub(super) fn name_of(path: &Path) -> String {
    let name = path.file_name().map(|name| name.to_string_lossy());
    crate::crew::rooms::files::clean_name(&name.unwrap_or_default())
}

#[cfg(test)]
#[path = "files_out_tests.rs"]
mod tests;
