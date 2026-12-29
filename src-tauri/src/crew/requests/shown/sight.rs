//! A yes counts for the files that were shown, and for no others. A picture is
//! told from another one by what is in it, and a file that is only named by its
//! size and the time it was written.
//!
//! What a yes does when a disk is slow: it waits [`AT_YES`] at most, and then it
//! does not count. The request still waits and says that the file could not be
//! read, and the next yes goes through without a look. A yes that went through
//! at once would be one for a file nobody knows, and one that waited longer
//! would look as if it was lost.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::disk::{self, At, Look};
use super::{in_time, new_id, ApprovalRequest, Files, Known, RequestStore, State};

/// How long a yes waits for all files together.
const AT_YES: Duration = Duration::from_secs(3);
/// After so many other files the host shows none any more, so nobody answers
/// round and round.
const MOST_CHANGES: u8 = 3;

/// What somebody had before them when they answered a request.
#[derive(Debug, Clone, Copy)]
pub enum Sight<'a> {
    /// Its title, or a part of it: in a notification, in a messenger or in
    /// another program.
    Title,
    /// Its card, with the ids of the files on it. `None` when the client does
    /// not say, as one that knows nothing of files.
    Card(Option<&'a [String]>),
}

/// Why a yes did not count. The request still waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unseen {
    /// It was given where the card is not seen.
    NoCard,
    /// A file is another one than on the card.
    Changed,
    /// A file that was shown cannot be read any more.
    Unreadable,
}

impl Unseen {
    /// The stable `err.code`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoCard => "CREW_NEEDS_SCREEN",
            Self::Changed => "CREW_FILE_CHANGED",
            Self::Unreadable => "CREW_FILE_UNREADABLE",
        }
    }

    #[must_use]
    pub const fn says(self) -> &'static str {
        match self {
            Self::NoCard => "Open this request in Troupe to allow it.",
            Self::Changed => {
                "A file was changed after it came here. Look at the new one and answer again."
            }
            Self::Unreadable => "A file could not be read. Look at it before you say yes.",
        }
    }
}

impl RequestStore {
    /// Whether a yes to the request `id` counts for somebody with that `sight`.
    /// It reads the files again, and shows the new one when one was changed. A
    /// request that does not wait is not for this to say.
    pub async fn is_seen(&self, id: &str, sight: Sight<'_>) -> Result<(), Unseen> {
        let look = |request: &ApprovalRequest| {
            let found = &request.found;
            (found.needs_screen(), found.files.clone())
        };
        let Some((needs_screen, files)) = self.read_waiting(id, look) else {
            return Ok(());
        };
        match sight {
            Sight::Title if needs_screen => return Err(Unseen::NoCard),
            Sight::Title | Sight::Card(None) => {}
            Sight::Card(Some(seen)) => {
                if !files.list.iter().all(|file| seen.contains(&file.id)) {
                    return Err(Unseen::Changed);
                }
            }
        }
        let known = files.known();
        if known.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = known.iter().map(|(id, ..)| id.clone()).collect();
        let folder = Arc::clone(&self.shown.folder);
        let others = move |until| {
            let other = |(id, at, known): (String, At, Known)| {
                if let Known::Copy(kept) = &known {
                    if disk::is_same(&at, &kept.mark, until) == Some(true) {
                        return None;
                    }
                }
                let look = disk::look(&folder, &at, until);
                (!known.is(&look)).then_some((id, look))
            };
            known.into_iter().filter_map(other).collect::<Vec<_>>()
        };
        let others = in_time(AT_YES, others).await;
        // Another device may have answered, or have been shown another file.
        let are_there =
            |request: &ApprovalRequest| ids.iter().all(|id| request.found.files.has(id));
        let Some(are_there) = self.read_waiting(id, are_there) else {
            return Ok(());
        };
        let others = others.unwrap_or_else(|| ids.into_iter().map(|id| (id, Look::No)).collect());
        if others.is_empty() {
            return if are_there {
                Ok(())
            } else {
                Err(Unseen::Changed)
            };
        }
        let is_gone = others.iter().all(|(_, look)| matches!(look, Look::No));
        log::info!(
            "[crew-approvals] a yes did not count: {} files of the request {}",
            others.len(),
            if is_gone {
                "cannot be read any more"
            } else {
                "were changed"
            }
        );
        self.change_files(id, |files| files.replace(others));
        Err(if is_gone {
            Unseen::Unreadable
        } else {
            Unseen::Changed
        })
    }
}

impl Known {
    fn is(&self, look: &Look) -> bool {
        match (self, look) {
            (Self::Copy(kept), Look::Copy(new)) => new.mark == kept.mark,
            (Self::Stamp(known), Look::TooBig { stamp, .. } | Look::Other(stamp)) => stamp == known,
            _ => false,
        }
    }
}

impl Files {
    /// Shows what was found in place of the files with these ids. One that is
    /// not here any more was replaced by the yes of another device.
    fn replace(&mut self, others: Vec<(String, Look)>) {
        let is_change = |(id, look): &(String, Look)| !matches!(look, Look::No) && self.has(id);
        if others.iter().any(is_change) {
            self.changes += 1;
        }
        let is_last = self.changes >= MOST_CHANGES;
        for (id, look) in others {
            let Some(file) = self.file(&id) else {
                continue;
            };
            file.id = new_id();
            file.has_changed = !matches!(look, Look::No);
            match look {
                Look::Copy(_) | Look::TooBig { .. } | Look::Other(_) if !is_last => {
                    file.found(look);
                }
                _ => file.state = State::Unreadable,
            }
        }
    }

    fn has(&self, id: &str) -> bool {
        self.list.iter().any(|file| file.id == id)
    }
}

/// Whether `option` of `options` may let the call run. One that says nothing of
/// itself may.
pub(crate) fn may_allow(options: &Value, option: Option<&str>) -> bool {
    let Some(option) = option else {
        return false;
    };
    let mut options = options.as_array().into_iter().flatten();
    let chosen = options.find(|one| one["optionId"] == option);
    let kind = chosen.and_then(|one| one["kind"].as_str());
    kind.is_none_or(|kind| !kind.starts_with("reject"))
}
