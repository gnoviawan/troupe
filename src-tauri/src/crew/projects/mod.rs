//! The projects of Troupe that the crew knows: those a person picked for
//! everybody ([`CrewState::projects`]) and those of a member's own `worksIn`.
//!
//! A turn is told of each how it is ([`text`]): its folder and branch
//! ([`look`]) and the chats that go on there ([`chats`]). The tool
//! `crew_projects` tells more ([`detail`]). A project that was not picked is
//! never named, to nobody.
//!
//! Nothing is looked at while nobody asks, and no name, path or title of a
//! project gets into a log.

mod chats;
mod detail;
mod look;
mod text;

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use troupe_protocol::ws::CrewProjects;

use self::look::Looks;
use super::model::{CrewError, CrewMember, CrewState, MAX_KEY_CHARS};
use super::store::{now_ms, CrewStore};
use crate::web::project_registry::{ProjectRegistry, ProjectSummary};
use crate::web::store::WebStore;
use crate::web::WsRelaySink;

pub(crate) use detail::AskError;
pub(super) use text::{Mark, Told};

/// The projects that the whole crew can know.
pub const MAX_PROJECTS: usize = 12;

/// Why the list was not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectsError {
    Limit,
    /// Troupe has no project for an id that is new in the list.
    Unknown,
    Crew(CrewError),
}

impl From<CrewError> for ProjectsError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

impl ProjectsError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Limit => "CREW_PROJECTS_LIMIT",
            Self::Unknown => "CREW_PROJECT_UNKNOWN",
            Self::Crew(error) => error.code(),
        }
    }
}

impl std::fmt::Display for ProjectsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limit => write!(
                f,
                "The crew can know {MAX_PROJECTS} projects. Take one away first."
            ),
            Self::Unknown => f.write_str("This project is not in Troupe any more."),
            Self::Crew(error) => error.fmt(f),
        }
    }
}

/// Where the host keeps what is told of a project.
struct Sources {
    registry: Arc<ProjectRegistry>,
    /// The chats, and what each does now.
    relay: Arc<WsRelaySink>,
    /// Says which chats the person archived.
    layout: Arc<WebStore>,
}

/// What the host knows of the projects.
#[derive(Default)]
pub(super) struct Projects {
    sources: OnceLock<Sources>,
    looks: Arc<Mutex<Looks>>,
}

/// `ids` without the blank ones, each where it comes first.
pub(super) fn each_once(mut ids: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    ids.retain(|id| !id.trim().is_empty() && seen.insert(id.clone()));
    ids
}

impl CrewState {
    /// The projects that `member` knows: the crew's first, then its own.
    pub(super) fn projects_of(&self, member: &CrewMember) -> Vec<String> {
        each_once([self.projects.as_slice(), member.works_in.as_slice()].concat())
    }
}

/// One project as it is told.
struct Project {
    id: String,
    stand: Stand,
}

enum Stand {
    /// Not in Troupe any more.
    Gone,
    Archived {
        name: String,
    },
    There {
        name: String,
        /// `None` when it was not seen yet.
        folder: Option<look::Folder>,
        /// `None` when the host cannot say which of them to tell.
        chats: Option<Vec<chats::Chat>>,
    },
}

impl CrewStore {
    /// Where to read about the projects. Without it nobody is told of any.
    pub fn know_projects(
        &self,
        registry: Arc<ProjectRegistry>,
        relay: Arc<WsRelaySink>,
        layout: Arc<WebStore>,
    ) {
        let sources = Sources {
            registry,
            relay,
            layout,
        };
        if self.projects.sources.set(sources).is_err() {
            log::warn!("[crew] where the projects are was already known");
        }
    }

    /// The whole crew knows the projects `ids`, in that order, and no others.
    /// One that `may_approve` is not said of adds none: its folder opens with
    /// every session, and many agents read there without asking. Blocking: it
    /// waits for whoever changes the crew.
    pub fn set_projects(
        &self,
        ids: Vec<String>,
        may_approve: bool,
    ) -> Result<CrewProjects, ProjectsError> {
        let ids = each_once(ids);
        if ids.len() > MAX_PROJECTS {
            return Err(ProjectsError::Limit);
        }
        if ids.iter().any(|id| id.chars().count() > MAX_KEY_CHARS) {
            return Err(CrewError::Invalid("the id of a project is too long".into()).into());
        }
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let mut new = ids.iter().filter(|id| !next.projects.contains(id));
        if !may_approve && new.clone().next().is_some() {
            return Err(CrewError::ApproveNotAllowed.into());
        }
        let known = self.listed_projects();
        if new.any(|id| known.iter().all(|project| project.id != *id)) {
            return Err(ProjectsError::Unknown);
        }
        next.projects = ids;
        let view = self.finish(next)?;
        let projects = view.state.projects;
        log::info!("[crew] everybody knows {} project(s)", projects.len());
        Ok(CrewProjects { projects })
    }

    fn listed_projects(&self) -> Vec<ProjectSummary> {
        let sources = self.projects.sources.get();
        sources.map_or_else(Vec::new, |sources| sources.registry.snapshot().projects)
    }

    /// The ids of the projects that the member `member` knows.
    fn ids_known_to(&self, member: &str) -> Vec<String> {
        let state = self.state.lock();
        let member = state.member(member);
        member.map_or_else(Vec::new, |member| state.projects_of(member))
    }

    /// How the projects `ids` are, as far as the host knows. Blocking.
    fn projects_now(&self, ids: &[String], now: u64) -> Vec<Project> {
        let listed = self.listed_projects();
        let all = self.chats_of_projects(ids, now);
        let looks = self.projects.looks.lock();
        let project = |id: &String| {
            let stand = match listed.iter().find(|project| project.id == *id) {
                None => Stand::Gone,
                Some(project) if project.is_archived => Stand::Archived {
                    name: project.name.clone(),
                },
                Some(project) => Stand::There {
                    name: project.name.clone(),
                    folder: looks.folder(id, project.path.as_deref()),
                    chats: all.of(id),
                },
            };
            Project {
                id: id.clone(),
                stand,
            }
        };
        ids.iter().map(project).collect()
    }

    /// What a turn of `member` has to know of its projects. `None` when it
    /// knows none. Blocking.
    pub(super) fn projects_told(&self, member: &str) -> Option<Told> {
        let ids = self.ids_known_to(member);
        if ids.is_empty() || self.projects.sources.get().is_none() {
            return None;
        }
        let now = now_ms();
        Some(Told::of(&self.projects_now(&ids, now), now))
    }
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;
