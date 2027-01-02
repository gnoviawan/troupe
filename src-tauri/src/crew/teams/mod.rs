//! Teams that members suggest (`crew_team_propose`): people to hire, a group for
//! them, or both. Nobody is hired before a person says yes ([`answer`]), and who
//! suggested it hears what became of it ([`tell`]).
//!
//! They are in `crew-teams.json` next to the crew record. A team is made in this
//! order, so that a crash in between is finished by the next start or press and
//! nobody is hired twice:
//!
//! 1. what will be made, with the ids it gets, is saved here (`making`);
//! 2. everybody and the group are saved in one write of the crew record;
//! 3. each role is written into its home folder;
//! 4. the proposal is `made`.
//!
//! An AI wrote the roles, so they are never taken for words of the user
//! ([`CrewStore::user_wrote`]), except for the lines that the user changed.
//!
//! Logs hold ids and codes, never what a team is about.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use troupe_protocol::ws::{
    CrewTeamHire, CrewTeamProposal, CrewTeamRefusal, CrewTeamRefused, CrewTeamState, CrewTeams,
};

use super::model::{CrewError, CrewGroup, CrewMember, CrewState};
use super::place::Place;
use super::store::{io_error, now_ms};
use crate::acp::atomic_file::{self, NewerSchema};

mod answer;
mod check;
mod suggest;
mod tell;

pub use suggest::{NotSuggested, Suggested};
pub use tell::go_on;

/// The watch scope, next to `""` and `"skills"`.
pub const TEAMS_SCOPE: &str = "teams";
const FILE_NAME: &str = "crew-teams.json";
const VERSION: u32 = 1;
/// How long an answered proposal is kept, and how many of them.
const KEPT_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
const MAX_ANSWERED: usize = 200;

/// Why an answer of a person made nothing.
#[derive(Debug)]
pub enum TeamError {
    Crew(CrewError),
    Unknown,
    Refused(Box<CrewTeamRefused>),
}

impl From<CrewError> for TeamError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

impl From<CrewTeamRefused> for TeamError {
    fn from(refused: CrewTeamRefused) -> Self {
        Self::Refused(Box::new(refused))
    }
}

impl TeamError {
    /// The `/ws` error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Crew(error) => error.code(),
            Self::Unknown => "not_found",
            Self::Refused(refused) if refused.reason == CrewTeamRefusal::Closed => {
                "REVISION_CONFLICT"
            }
            Self::Refused(_) => "VALIDATION_ERROR",
        }
    }
}

impl std::fmt::Display for TeamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Crew(error) => error.fmt(f),
            Self::Unknown => f.write_str("there is no such proposal"),
            Self::Refused(refused) => write!(f, "the team was not made: {:?}", refused.reason),
        }
    }
}

/// What a person said yes to, with everything it takes to go on after a crash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    people: Vec<(CrewTeamHire, CrewMember)>,
    group: Option<CrewGroup>,
    /// The proposal as it waited, for when nothing of this was saved.
    before: CrewTeamProposal,
}

impl Plan {
    /// Whether the crew record has it: all of it was saved in one write.
    fn landed(&self, crew: &CrewState) -> bool {
        let is_there = |hired: &CrewMember| {
            let member = crew.member(&hired.id);
            member.is_some_and(|member| member.created_at == hired.created_at)
        };
        let mut people = self.people.iter();
        if self.people.is_empty() {
            let group = self.group.as_ref();
            return group.is_some_and(|made| {
                let group = crew.group(&made.id);
                group.is_some_and(|group| group.revision >= made.revision)
            });
        }
        people.any(|(_, hired)| is_there(hired))
    }
}

/// A proposal and what the host keeps of it beside what a client sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    proposal: CrewTeamProposal,
    /// The hire who suggested it (`createdAt`).
    hire: u64,
    /// The names as they were suggested, in the order of `proposal.people`.
    names: Vec<String>,
    /// Only while it is being made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<Plan>,
    /// Who suggested it knows what became of it.
    #[serde(default)]
    heard: bool,
    /// After a no: the user wrote to them again.
    #[serde(default)]
    asked_since: bool,
}

impl Kept {
    fn is_of(&self, member: &str, hire: u64) -> bool {
        self.proposal.member_id == member && self.hire == hire
    }

    fn place(&self) -> Place {
        self.proposal.from.place.clone().unwrap_or_default()
    }

    /// Nobody can press it any more, so its roles go.
    fn close(&mut self, state: CrewTeamState) {
        self.proposal.state = state;
        self.proposal.closed_at = Some(now_ms());
        self.proposal.missing.clear();
        for person in &mut self.proposal.people {
            person.role.clear();
        }
        self.plan = None;
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    schema_version: u32,
    /// A screen that shows the card was connected once.
    #[serde(default)]
    shown: bool,
    #[serde(default)]
    teams: Vec<Kept>,
}

impl File {
    fn of(&mut self, id: &str) -> Option<&mut Kept> {
        self.teams.iter_mut().find(|kept| kept.proposal.id == id)
    }

    fn value(&self) -> Value {
        let proposals = self.teams.iter().map(|kept| kept.proposal.clone());
        json!(CrewTeams {
            proposals: proposals.collect()
        })
    }
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

/// The proposals of the members on the crew.
pub struct Teams {
    path: PathBuf,
    /// Why the file is never written: a newer Troupe wrote it, or it could not
    /// be read or set aside.
    read_only: Option<String>,
    file: Mutex<File>,
    listeners: Mutex<Vec<Listener>>,
}

impl Teams {
    pub(super) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let (file, read_only) = match load(&path) {
            Ok(file) => (file, None),
            Err(reason) => {
                log::warn!("[crew] the suggested teams are read-only");
                (File::default(), Some(reason))
            }
        };
        Self {
            path,
            read_only,
            file: Mutex::new(file),
            listeners: Mutex::default(),
        }
    }

    /// Call `listener` with the scope after every change a client can see.
    pub fn on_change(&self, listener: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// The state of the scope.
    #[must_use]
    pub fn value(&self) -> Value {
        self.file.lock().value()
    }

    /// A person sees the cards and can press them, so members may suggest teams.
    pub fn are_shown(&self) {
        let told = self.change(|file| file.shown = true);
        if let Err(error) = told {
            log::warn!(
                "[crew] that a screen shows teams was not saved ({})",
                error.code()
            );
        }
    }

    #[must_use]
    pub fn were_shown(&self) -> bool {
        self.file.lock().shown
    }

    fn find(&self, id: &str) -> Option<Kept> {
        self.file.lock().of(id).cloned()
    }

    /// Changes the file, and tells the watchers when they see something else
    /// then. Nothing changed after an error. What a client sees is only changed
    /// under the writer lock of the crew, so the watchers hear it in order.
    fn change<T>(&self, edit: impl FnOnce(&mut File) -> T) -> Result<T, CrewError> {
        let (answer, now) = {
            let mut file = self.file.lock();
            let mut next = file.clone();
            let answer = edit(&mut next);
            if next == *file {
                return Ok(answer);
            }
            self.save(&next)?;
            let now = next.value();
            let is_seen = now != file.value();
            *file = next;
            (answer, is_seen.then_some(now))
        };
        if let Some(now) = now {
            for listener in self.listeners.lock().iter() {
                listener(&now);
            }
        }
        Ok(answer)
    }

    fn save(&self, file: &File) -> Result<(), CrewError> {
        if let Some(reason) = &self.read_only {
            let reason = reason.clone();
            return Err(CrewError::ReadOnly { reason });
        }
        let bytes = serde_json::to_vec(&File {
            schema_version: VERSION,
            ..file.clone()
        });
        let bytes = bytes.map_err(|_| CrewError::Io("encoding the teams failed".into()))?;
        atomic_file::replace_private(&self.path, &bytes)
            .map_err(|error| io_error("saving the suggested teams", &error))
    }

    /// Drops what nobody can be told of any more: who suggested it left, or its
    /// group is gone. What is being made stays until it is. Call it only when
    /// `crew` names everybody.
    pub(super) fn follow(&self, crew: &CrewState) {
        let now = now_ms();
        let changed = self.change(|file| {
            file.teams.retain(|kept| {
                let member = crew.member(&kept.proposal.member_id);
                let is_hired = member.is_some_and(|member| member.created_at == kept.hire);
                let place = kept.place();
                let has_place = place.group().is_none_or(|id| crew.group(id).is_some());
                let closed_at = kept.proposal.closed_at;
                let is_old = closed_at.is_some_and(|at| at.saturating_add(KEPT_MS) < now);
                kept.plan.is_some() || (is_hired && has_place && !is_old)
            });
            let answered = |kept: &Kept| kept.proposal.closed_at.is_some();
            let mut over = file.teams.iter().filter(|kept| answered(kept)).count();
            file.teams.retain(|kept| {
                let goes = over > MAX_ANSWERED && answered(kept);
                over -= usize::from(goes);
                !goes
            });
        });
        if let Err(error) = changed {
            log::warn!("[crew] old teams were not dropped ({})", error.code());
        }
    }
}

/// `Err` says why the file must stay as it is.
fn load(path: &Path) -> Result<File, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
        Err(error) => return Err(format!("the suggested teams could not be read: {error}")),
    };
    if NewerSchema::check(path, &bytes, VERSION).is_err() {
        return Err("a newer Troupe saved the suggested teams".to_string());
    }
    if let Ok(file) = serde_json::from_slice(&bytes) {
        return Ok(file);
    }
    log::warn!("[crew] the suggested teams cannot be used; they are set aside");
    atomic_file::backup_corrupt(path, &bytes)
        .and_then(|_| std::fs::remove_file(path))
        .map_err(|error| format!("the suggested teams could not be set aside: {error}"))?;
    Ok(File::default())
}

#[cfg(test)]
#[path = "teams_tests.rs"]
mod tests;
