//! For whom the files of rows were that are there no more. A row goes with its
//! group, or when its member has too many, and the file stays: an answer that
//! links it later does not take it to a phone when the group kept to itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::record::{Record, What};
use crate::crew::model::{CrewState, MemberId};
use crate::crew::private::Groups;
use crate::crew::remembered::Hire;

/// The bytes of all paths that are kept. The oldest go first.
const MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    member_id: String,
    hire: u64,
    /// The group it was made for. `None` for one that kept to itself when it was
    /// deleted, because another group can have its id by now.
    group: Option<String>,
    /// When the answer was there (epoch ms).
    made_at: u64,
    /// Below the home folder, or a whole path.
    at: String,
    /// It stands for all that is in the folder `at`.
    is_folder: bool,
}

impl Kept {
    fn hire(&self) -> Hire {
        (self.member_id.clone(), self.hire)
    }

    fn is_at(&self, path: &Path, homes: &HashMap<Hire, PathBuf>) -> bool {
        let place = homes.get(&self.hire()).map(|home| home.join(&self.at));
        place.is_some_and(|place| place == path || (self.is_folder && path.starts_with(place)))
    }
}

fn keeps_to_itself(groups: &Groups, group: &str) -> bool {
    !groups.keeping(&[group.to_string()]).is_empty()
}

/// In the order in which the rows went.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct AllKept(Vec<Kept>);

impl AllKept {
    /// The row `record` goes, which was made for a group.
    pub fn add(&mut self, record: &Record) {
        let Some(group) = &record.group else {
            return;
        };
        let files = record.ones().map(|(_, file)| (file.at.clone(), false));
        let folder = match &record.what {
            What::Folder { below, .. } if record.others() > 0 => Some((below.clone(), true)),
            _ => None,
        };
        for (at, is_folder) in files.chain(folder) {
            self.0.push(Kept {
                member_id: record.member_id.clone(),
                hire: record.hire,
                group: Some(group.clone()),
                made_at: record.from.at,
                at,
                is_folder,
            });
        }
        let mut bytes = 0;
        let newest = self.0.iter().rev();
        let newest = newest.take_while(|kept| {
            bytes += kept.at.len();
            bytes <= MAX_BYTES
        });
        let too_many = self.0.len() - newest.count();
        self.0.drain(..too_many);
    }

    /// Forgets the files of groups that are gone and were open.
    pub fn follow(&mut self, crew: &CrewState, groups: &Groups) {
        self.0.retain_mut(|kept| {
            let gone = kept.group.as_ref();
            let gone = gone.filter(|group| crew.group(group).is_none());
            let Some(gone) = gone else {
                return true;
            };
            let is_private = keeps_to_itself(groups, gone);
            kept.group = None;
            is_private
        });
    }

    /// Whether [`Self::follow`] would change something.
    pub fn has_gone(&self, crew: &CrewState) -> bool {
        let mut groups = self.0.iter().filter_map(|kept| kept.group.as_ref());
        groups.any(|group| crew.group(group).is_none())
    }

    /// When the file at `path` was made for a group that keeps to itself, if the
    /// last row that went says so.
    pub fn since(
        &self,
        path: &Path,
        homes: &HashMap<Hire, PathBuf>,
        groups: &Groups,
    ) -> Option<u64> {
        let of_path = self.0.iter().filter(|kept| kept.is_at(path, homes));
        let last = of_path.max_by_key(|kept| kept.made_at)?;
        let group = last.group.as_ref();
        group
            .is_none_or(|group| keeps_to_itself(groups, group))
            .then_some(last.made_at)
    }

    /// The members with a file here.
    pub fn hires(&self) -> impl Iterator<Item = Hire> + '_ {
        self.0.iter().map(Kept::hire)
    }

    /// A name of a member leads to its folder.
    pub fn retain_members(&mut self) {
        self.0
            .retain(|kept| MemberId::parse(&kept.member_id).is_ok());
    }
}
