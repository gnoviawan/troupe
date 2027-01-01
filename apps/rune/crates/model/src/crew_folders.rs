//! The folders a person gave a teammate to work in, as the Crew view lists them, and what a page says
//! of them. No path is in a log: [`CrewFolder`] leaves it out of its `Debug`.

use serde::Deserialize as _;
use serde_json::{Value, json};
pub use troupe_protocol::ws::{CrewFolder, CrewFolders};

use crate::crew::CrewMemberView;
use crate::workspace::canonical_path;

/// As many as the host keeps for one teammate.
pub const MAX_FOLDERS: usize = 5;
/// The host's own sentence for one more.
pub const FULL: &str = "A teammate can have 5 folders. Take one away first.";
const KEY: &str = "folders";

/// The folders of `member`, in the order they were given. One this build cannot read is left out.
#[must_use]
pub fn folders(member: &CrewMemberView) -> Vec<CrewFolder> {
    let list = member.rest.get(KEY).and_then(Value::as_array);
    list.into_iter().flatten().filter_map(|folder| CrewFolder::deserialize(folder).ok()).collect()
}

/// Puts what a reply lists in the place of what the last view said.
pub fn set_folders(member: &mut CrewMemberView, folders: &[CrewFolder]) {
    member.rest.insert(KEY.to_owned(), json!(folders));
}

/// The last folder of a path, which is what a person calls it.
#[must_use]
pub fn folder_name(path: &str) -> String {
    let path = canonical_path(path);
    path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(&path).to_owned()
}

/// `path` in about `room` letters: from the person's own home, with whole folders left out of its middle.
/// The last folder is always there in full, also when it alone is longer.
#[must_use]
pub fn short_path(path: &str, room: usize) -> String {
    let path = canonical_path(path);
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let home = match parts.as_slice() {
        ["home" | "Users", _, _, ..] => 2,
        [drive, "Users", _, _, ..] if drive.ends_with(':') => 3,
        _ => 0,
    };
    let lead = if home == 0 && path.starts_with('/') { "/" } else { "" };
    let parts = &parts[home..];
    let Some((last, before)) = parts.split_last() else { return path };
    let whole = format!("{lead}{}", parts.join("/"));
    if whole.chars().count() <= room {
        return whole;
    }
    let mut cut = (1..before.len()).rev().map(|kept| format!("{lead}{}/…/{last}", before[..kept].join("/")));
    cut.find(|short| short.chars().count() <= room).unwrap_or_else(|| {
        if before.is_empty() { whole } else { format!("…/{last}") }
    })
}

/// What a teammate does with a file in a folder they were given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileChanges {
    AskedFirst,
    /// The person said that they need not ask.
    AsYouChose,
    /// Their AI does some things without a request to Troupe.
    Unasked,
}

/// What stands under the folders of `name`. `given` is whether there is one besides their own, and
/// `computer` is "this computer" or "your computer". That it is no lock is said in every case.
#[must_use]
pub fn what_it_means(name: &str, given: bool, changes: FileChanges, computer: &str) -> String {
    let no_lock = format!("This is no lock: for a job, {name} can read other files on {computer} too.");
    if !given {
        return format!("{name} looks in this folder first. {no_lock}");
    }
    let middle = match changes {
        FileChanges::AskedFirst => format!("{name} still asks you before changing a file there."),
        FileChanges::AsYouChose => format!("{name} changes files there without asking, as you chose."),
        FileChanges::Unasked => format!("{name} may change a file there without asking."),
    };
    format!("{name} knows these folders and looks there first. {middle} {no_lock}")
}

#[cfg(test)]
#[path = "crew_folders_tests.rs"]
mod tests;
