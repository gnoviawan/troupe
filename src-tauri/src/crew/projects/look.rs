//! What the host saw last in the folder of a project: where it is, what is to
//! be read first, the branch and the changed files.
//!
//! A disk can hang and git can be slow, so each look runs on a thread of its
//! own, one for a project at a time. Who asks waits for it a moment and takes
//! what was seen before; a look that ends later counts for the next one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::{Projects, MAX_PROJECTS};
use crate::crew::folders::{judge, FolderError, TURN_WAITS};
use crate::crew::home::CrewHomes;
use crate::crew::requests::in_time;
use crate::crew::store::{now_ms, CrewStore};
use crate::trackers::git_tracker::{git_overview, GitOverview};

/// For the turns, a project is not looked at again sooner.
pub(super) const AGAIN: Duration = Duration::from_secs(30);
/// git is ended when it takes longer.
pub(super) const GIT_PATIENCE_MS: u64 = 5_000;
/// What an agent reads before it works in a folder.
const GUIDES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// The folder of a project, as it was `seen_at` (epoch ms).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Folder {
    pub seen_at: u64,
    pub state: FolderState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FolderState {
    /// The project has none.
    Without,
    /// Nobody may look in, or nothing is there.
    Shut(FolderError),
    Open {
        path: String,
        guides: Vec<&'static str>,
        git: Git,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Git {
    /// No repository that git takes.
    Without,
    /// git did not answer in time, and never did before.
    Silent,
    At(GitOverview),
}

/// By the id of the project and the path it has in Troupe: one that moved was
/// not seen yet.
type Key = (String, String);

#[derive(Default)]
pub(super) struct Looks {
    seen: BTreeMap<Key, Folder>,
    /// When the last look began.
    began: BTreeMap<Key, Instant>,
    running: BTreeSet<Key>,
}

impl Looks {
    /// The folder of the project `id`, which Troupe has at `path`. `None` when
    /// it was not seen yet.
    pub(super) fn folder(&self, id: &str, path: Option<&str>) -> Option<Folder> {
        let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
            return Some(Folder {
                seen_at: now_ms(),
                state: FolderState::Without,
            });
        };
        self.seen.get(&(id.to_string(), path.to_string())).cloned()
    }

    #[cfg(test)]
    pub(super) fn forget_when(&mut self) {
        self.began.clear();
    }

    /// As if all of it was seen so many milliseconds earlier.
    #[cfg(test)]
    pub(super) fn seen_ago(&mut self, ms: u64) {
        self.forget_when();
        for folder in self.seen.values_mut() {
            folder.seen_at -= ms;
        }
    }
}

/// The next look at the folder may begin when this is dropped, on whatever way
/// its thread ends.
struct Look {
    key: Key,
    looks: Arc<Mutex<Looks>>,
}

impl Drop for Look {
    fn drop(&mut self) {
        self.looks.lock().running.remove(&self.key);
    }
}

impl Projects {
    fn begin(&self, key: Key, again: Duration) -> Option<Look> {
        let mut looks = self.looks.lock();
        let is_fresh = looks.began.get(&key).is_some_and(|at| at.elapsed() < again);
        if is_fresh || !looks.running.insert(key.clone()) {
            return None;
        }
        looks.began.insert(key.clone(), Instant::now());
        Some(Look {
            key,
            looks: Arc::clone(&self.looks),
        })
    }
}

impl Look {
    /// Blocking, for as long as the disk and git take.
    fn take(self, homes: &CrewHomes) {
        let seen_at = now_ms();
        let state = match judge(Path::new(&self.key.1), homes) {
            Err(error) => FolderState::Shut(error),
            Ok(path) => {
                let is_there = |guide: &&str| Path::new(&path).join(guide).is_file();
                let guides = GUIDES.into_iter().filter(is_there).collect();
                let git = match git_overview(&path, GIT_PATIENCE_MS) {
                    Ok(Some(overview)) => Git::At(overview),
                    Ok(None) => Git::Without,
                    Err(_) => Git::Silent,
                };
                FolderState::Open { path, guides, git }
            }
        };
        let git = |state: &FolderState| match state {
            FolderState::Open { git, .. } => Some(git.clone()),
            _ => None,
        };
        let mut looks = self.looks.lock();
        let before = looks.seen.get(&self.key).map(|before| &before.state);
        // A git that says nothing takes nothing back.
        let keeps =
            git(&state) == Some(Git::Silent) && matches!(before.and_then(git), Some(Git::At(_)));
        if !keeps {
            let folder = Folder { seen_at, state };
            looks.seen.insert(self.key.clone(), folder);
        }
    }
}

impl CrewStore {
    /// Looks at the projects that `member` knows before a turn says how they
    /// are. The first ones only: somebody may have given it dozens.
    pub(in crate::crew) async fn see_projects_of(&self, member: &str) {
        let mut ids = self.ids_known_to(member);
        ids.truncate(MAX_PROJECTS);
        self.see_projects(&ids, AGAIN, TURN_WAITS).await;
    }

    /// Looks at the projects `ids` that nobody looked at for the time `again`,
    /// and waits at most `limit` for it.
    pub(super) async fn see_projects(&self, ids: &[String], again: Duration, limit: Duration) {
        if ids.is_empty() {
            return;
        }
        let listed = self.listed_projects();
        let begun = ids.iter().filter_map(|id| {
            let project = listed.iter().find(|project| project.id == *id)?;
            let path = project.path.as_ref().filter(|path| !path.trim().is_empty());
            let path = path.filter(|_| !project.is_archived)?;
            self.projects.begin((id.clone(), path.clone()), again)
        });
        let looks = begun.map(|look| {
            let homes = self.homes.clone();
            in_time(limit, move |_| look.take(&homes))
        });
        let all = futures::future::join_all(looks);
        // The looks that are not done go on.
        let _ = tokio::time::timeout(limit, all).await;
    }
}
