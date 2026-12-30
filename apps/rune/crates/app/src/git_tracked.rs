//! The git store's reach into the other stores (`stores/git-status-store.ts`): the poll that
//! refreshes every tracked working copy (`refreshTracked`, from `git-status-sources.ts`), the
//! refusal of writes in a working copy that is unresolved for its project (`isGitWriteBlocked`,
//! surfaced as the panel's busy state in `use-git-actions.ts`), and `updateStoresWithBranch`.

use model::git::{self, Event};
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use model::workspace::normalize_path;

use crate::State;

impl State {
    /// `refreshAllTracked`, asked at most once a frame: a second ask in the same frame would
    /// only queue a trailing run that reads everything again.
    pub(crate) fn git_refresh_tracked(&mut self) {
        if self.session.git.tracked_asked == Some(self.now) {
            return;
        }
        self.session.git.tracked_asked = Some(self.now);
        self.git_step(Event::RefreshTracked);
    }

    /// `isGitWriteBlocked(cwd, projects)`: a managed worktree folder no listed worktree holds.
    pub(crate) fn git_write_blocked(&self, cwd: &str) -> bool {
        git::is_write_blocked(Some(cwd), &self.session.projects.store.projects)
    }

    /// `isMutating` of `use-git-actions` for `cwd`: a write or generation in flight, or a
    /// working copy that refuses writes.
    pub(crate) fn git_busy_in(&self, cwd: &str) -> bool {
        self.session.git.busy() || self.git_write_blocked(cwd)
    }

    /// `updateStoresWithBranch`: the project whose folder is `cwd` takes the new branch name.
    pub(crate) fn branch_synced(&mut self, cwd: &str, name: &str) {
        let key = normalize_path(cwd);
        let ids: Vec<String> = self
            .session.projects
            .store
            .projects
            .iter()
            .filter(|p| p.path.as_deref().is_some_and(|path| normalize_path(path) == key))
            .map(|p| p.id.clone())
            .collect();
        for id in ids {
            log::info!("[git] branch synced into project {id}");
            let client = ClientFields { git_branch: Some(name.to_owned()), ..ClientFields::default() };
            self.projects_step(ProjectEvent::UpdateProject(id, ProjectUpdates { client, ..ProjectUpdates::default() }));
        }
    }
}
