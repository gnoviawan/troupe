//! What the host finds of a proof by itself, without an AI and without opening
//! any address. A person has to be able to check a part that is shown as
//! proven, so only two things prove one: a file in the member's home folder,
//! and links that a tool of the member really opened.
//!
//! It is a hard no only when the member names a file that is not there. The
//! host never says anything of a file outside the home folder, not even whether
//! there is one.

use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use troupe_protocol::ws::CrewWorkFound;

use super::opened::addresses;
use crate::acp::quick_chat::home_dir;

/// Some disks keep the time of a file only in steps of two seconds.
const CLOCK_STEP_MS: u64 = 2_000;
/// What ends a web address without a page, and looks like the end of a file.
const DOMAINS: [&str; 14] = [
    "com", "org", "net", "io", "co", "id", "dev", "app", "ai", "me", "info", "biz", "shop", "edu",
];

/// Where a proof is looked for.
pub struct Look<'a, F: Fn(&str) -> bool> {
    /// The member's home folder, as the disk names it and as the member may.
    pub home: &'a Path,
    pub home_is_also: &'a [PathBuf],
    /// When the job began (epoch ms). An older file is no work of it.
    pub since: u64,
    /// Whether a tool opened an address ([`addresses`]).
    pub is_opened: F,
}

/// What was found of one proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judged {
    Seen,
    Unchecked,
    /// A file that is not there or empty.
    NotThere,
    /// A link that no tool was seen with.
    NotOpened,
}

impl Judged {
    #[must_use]
    pub const fn found(self) -> CrewWorkFound {
        match self {
            Self::Seen => CrewWorkFound::Seen,
            Self::Unchecked | Self::NotOpened => CrewWorkFound::Unchecked,
            Self::NotThere => CrewWorkFound::Missing,
        }
    }
}

impl<F: Fn(&str) -> bool> Look<'_, F> {
    pub fn judge(&self, proof: &str) -> Judged {
        let links = addresses(proof);
        if !links.is_empty() {
            let is_opened = links.iter().all(|link| (self.is_opened)(link));
            return if is_opened {
                Judged::Seen
            } else {
                Judged::NotOpened
            };
        }
        let name = file_in(proof);
        in_home(self.home, self.home_is_also, name)
            .map_or(Judged::Unchecked, |path| self.judge_file(name, &path))
    }

    fn judge_file(&self, name: &str, path: &Path) -> Judged {
        let not_there = || {
            if is_file_name(name, path) {
                Judged::NotThere
            } else {
                Judged::Unchecked
            }
        };
        let mut at = self.home.to_path_buf();
        let mut last = None;
        for part in path.components() {
            at.push(part);
            // Of the link itself: where one leads is not looked at.
            match std::fs::symlink_metadata(&at) {
                Ok(file) if file.is_symlink() => return Judged::Unchecked,
                Ok(file) => last = Some(file),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return not_there(),
                Err(_) => return Judged::Unchecked,
            }
        }
        let Some(file) = last.filter(std::fs::Metadata::is_file) else {
            return Judged::Unchecked;
        };
        if file.len() == 0 {
            return not_there();
        }
        let changed = file.modified().ok();
        let changed = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let is_new = changed.is_some_and(|at| {
            let at = u64::try_from(at.as_millis()).unwrap_or(u64::MAX);
            at.saturating_add(CLOCK_STEP_MS) >= self.since
        });
        if is_new {
            Judged::Seen
        } else {
            Judged::Unchecked
        }
    }
}

/// The path below the folder `home`, which `also` has under its other names, that
/// `name` means; `None` when it leads anywhere else.
pub(in crate::crew) fn in_home(home: &Path, also: &[PathBuf], name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let mut homes = std::iter::once(home).chain(also.iter().map(|p| &**p));
    let below = if path.is_absolute() || name.starts_with('~') {
        homes.find_map(|home| path.strip_prefix(home).ok())?
    } else {
        path
    };
    let mut found = PathBuf::new();
    for part in below.components() {
        match part {
            Component::Normal(part) => found.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!found.as_os_str().is_empty()).then_some(found)
}

/// The other ways a member writes `home`: with a link in the path, and from the
/// user's folder.
pub(in crate::crew) fn also_named(home: &Path, named: &Path) -> Vec<PathBuf> {
    let users = home_dir();
    let from_users = [home, named].into_iter().filter_map(|home| {
        let below = home.strip_prefix(users.as_deref()?).ok()?;
        Some(Path::new("~").join(below))
    });
    std::iter::once(named.to_path_buf())
        .chain(from_users)
        .collect()
}

/// The file `proof` names, without the marks that a text has around one.
pub(in crate::crew) fn file_in(proof: &str) -> &str {
    let mut name = proof.trim();
    if let Some((_, target)) = name
        .strip_suffix(')')
        .and_then(|name| name.split_once("]("))
    {
        name = target;
    }
    name = name.trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | '<' | '>' | '*'));
    name = name.strip_prefix("file://").unwrap_or(name);
    // `prices.csv:12`
    match name.rsplit_once(':') {
        Some((file, line)) if !file.is_empty() && is_number(line) => file,
        _ => name,
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// Whether `name` can only mean a file. "In my reply" does not, and neither
/// does `shop.com`.
fn is_file_name(name: &str, path: &Path) -> bool {
    let Some(end) = path.extension().and_then(|end| end.to_str()) else {
        return false;
    };
    let is_whole = Path::new(name).is_absolute() || !name.contains(char::is_whitespace);
    let is_domain = !name.contains(['/', '\\']) && DOMAINS.contains(&&*end.to_lowercase());
    is_whole
        && !is_domain
        && (2..=5).contains(&end.len())
        && end.chars().all(|c| c.is_ascii_alphanumeric())
        && end.contains(|c: char| c.is_ascii_alphabetic())
}

#[cfg(test)]
#[path = "proofs_tests.rs"]
mod tests;
