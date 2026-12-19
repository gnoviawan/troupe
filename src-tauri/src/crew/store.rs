//! The Crew store: the record in one atomic JSON file in the data dir, the
//! member home folders beside it, and the listeners every change reaches.
//!
//! Every write runs under one writer lock: read, edit, validate, save,
//! store, then announce. Listeners are called under that lock too, so the
//! snapshots they see follow the order of the writes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::Serialize;

use super::home::CrewHomes;
use super::model::{
    validate_group, validate_member, validate_role, CrewError, CrewGroup, CrewMember, CrewState,
    CREW_SCHEMA_VERSION,
};
use crate::acp::atomic_file;

/// The record file, in the data dir.
pub const FILE_NAME: &str = "crew.json";
/// The folder of the member homes, in the data dir.
pub const HOMES_DIR: &str = "crew";

/// What `crew_list`, every change reply and the `crew` watch carry: the
/// record plus each member's ROLE.md text by member id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewView {
    #[serde(flatten)]
    pub state: CrewState,
    pub roles: BTreeMap<String, String>,
    /// The record was saved by a newer Troupe; changes are refused.
    pub read_only: bool,
}

type Listener = Box<dyn Fn(&CrewView) + Send + Sync>;

pub struct CrewStore {
    path: PathBuf,
    homes: CrewHomes,
    /// The version of a record written by a newer host. It still loads for
    /// reading, but every write is refused so the file survives.
    newer_schema: Option<u32>,
    writer: Mutex<()>,
    state: Mutex<CrewState>,
    listeners: Mutex<Vec<Listener>>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

fn io_error(what: &str, error: &std::io::Error) -> CrewError {
    log::warn!("[crew] {what} failed: {error}");
    CrewError::Io(format!("{what} failed: {error}"))
}

impl CrewStore {
    /// Load `<data_dir>/crew.json`. A missing file is an empty crew; a
    /// corrupt one is copied aside and an empty crew loads, so a bad file
    /// never blocks the host.
    #[must_use]
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let homes = CrewHomes::new(data_dir.join(HOMES_DIR));
        let (state, newer_schema) = load(&path);
        log::info!(
            "[crew] loaded {} members and {} groups{}",
            state.members.len(),
            state.groups.len(),
            if newer_schema.is_some() {
                " (read-only: newer version)"
            } else {
                ""
            }
        );
        Self {
            path,
            homes,
            newer_schema,
            writer: Mutex::new(()),
            state: Mutex::new(state),
            listeners: Mutex::new(Vec::new()),
        }
    }

    #[must_use]
    pub fn homes(&self) -> &CrewHomes {
        &self.homes
    }

    #[must_use]
    pub fn state(&self) -> CrewState {
        self.state.lock().clone()
    }

    /// The record plus every member's role text.
    #[must_use]
    pub fn view(&self) -> CrewView {
        let state = self.state();
        let roles = state
            .members
            .iter()
            .map(|member| (member.id.clone(), self.homes.read_role(&member.id)))
            .collect();
        CrewView {
            state,
            roles,
            read_only: self.newer_schema.is_some(),
        }
    }

    /// Call `listener` with the new view after every change.
    pub fn on_change(&self, listener: impl Fn(&CrewView) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    fn writable(&self) -> Result<(), CrewError> {
        match self.newer_schema {
            Some(version) => Err(CrewError::NewerSchema(version)),
            None => Ok(()),
        }
    }

    /// Save `next` when it differs from the stored record, then announce
    /// the view when anything changed (`also_changed`: a home file did).
    /// Call with the writer lock held.
    fn commit(&self, next: CrewState, also_changed: bool) -> Result<CrewView, CrewError> {
        let changed = next != *self.state.lock();
        if changed {
            persist(&self.path, &next)?;
            *self.state.lock() = next;
        }
        let view = self.view();
        if changed || also_changed {
            for listener in self.listeners.lock().iter() {
                listener(&view);
            }
        }
        Ok(view)
    }

    /// Add or replace the member with `member.id`. `role`, when given,
    /// becomes ROLE.md. The first upsert creates the home folder. The
    /// stored `createdAt` and `chatId` are kept.
    pub fn upsert_member(
        &self,
        mut member: CrewMember,
        role: Option<String>,
    ) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let mut next = self.state();
        validate_member(&mut member, &next)?;
        if let Some(role) = &role {
            validate_role(role)?;
        }
        let existing = next.member(&member.id).cloned();
        member.created_at = existing
            .as_ref()
            .map_or_else(now_ms, |stored| stored.created_at);
        member.chat_id = existing.and_then(|stored| stored.chat_id);
        let role_changed = role
            .as_deref()
            .is_some_and(|role| role != self.homes.read_role(&member.id));
        self.homes
            .ensure(&member.id, role.as_deref())
            .map_err(|error| io_error(&format!("creating the home of {}", member.id), &error))?;
        match next
            .members
            .iter_mut()
            .find(|stored| stored.id == member.id)
        {
            Some(stored) => *stored = member,
            None => next.members.push(member),
        }
        self.commit(next, role_changed)
    }

    /// Remove the member from the record, its groups and every `canAsk`,
    /// and park its home folder under `.let-go/`. The member's chat stays.
    pub fn let_go(&self, id: &str) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let mut next = self.state();
        if !next.remove_member(id) {
            return Err(CrewError::UnknownMember(id.to_string()));
        }
        let parked = self
            .homes
            .let_go(id, now_ms())
            .map_err(|error| io_error(&format!("moving the home of {id}"), &error))?;
        match self.commit(next, false) {
            Ok(view) => {
                log::info!(
                    "[crew] let go of {id}; home moved to {}",
                    parked
                        .as_deref()
                        .map_or_else(|| "nowhere (none)".into(), |p| p.display().to_string())
                );
                Ok(view)
            }
            Err(error) => {
                if let Some(parked) = parked {
                    if let Err(undo) = self.homes.restore(id, &parked) {
                        log::warn!("[crew] could not move the home of {id} back: {undo}");
                    }
                }
                Err(error)
            }
        }
    }

    /// Add or replace the group with `group.id`.
    pub fn upsert_group(&self, mut group: CrewGroup) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let mut next = self.state();
        validate_group(&mut group, &next)?;
        match next.groups.iter_mut().find(|stored| stored.id == group.id) {
            Some(stored) => *stored = group,
            None => next.groups.push(group),
        }
        self.commit(next, false)
    }

    /// Delete a group; deleting one that is gone changes nothing.
    pub fn delete_group(&self, id: &str) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let mut next = self.state();
        next.groups.retain(|group| group.id != id);
        self.commit(next, false)
    }

    /// Pause the whole crew until `until` (epoch ms), or resume it (`None`).
    pub fn set_paused_until(&self, until: Option<u64>) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let mut next = self.state();
        next.paused_until = until;
        self.commit(next, false)
    }
}

fn load(path: &Path) -> (CrewState, Option<u32>) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (CrewState::default(), None)
        }
        Err(error) => {
            log::warn!("[crew] record unreadable ({error}); an empty crew loaded");
            return (CrewState::default(), None);
        }
    };
    match serde_json::from_slice::<CrewState>(&bytes) {
        Ok(state) if state.version > CREW_SCHEMA_VERSION => {
            let version = state.version;
            log::warn!(
                "[crew] record version {version} is newer than {CREW_SCHEMA_VERSION}; saving is off"
            );
            (state, Some(version))
        }
        Ok(state) => (state, None),
        Err(error) => {
            let backup = atomic_file::backup_corrupt(path, &bytes);
            log::warn!(
                "[crew] record is corrupt ({error}); an empty crew loaded (backup: {})",
                backup.is_ok()
            );
            (CrewState::default(), None)
        }
    }
}

fn persist(path: &Path, state: &CrewState) -> Result<(), CrewError> {
    let mut state = state.clone();
    state.version = CREW_SCHEMA_VERSION;
    let bytes = serde_json::to_vec_pretty(&state)
        .map_err(|error| CrewError::Io(format!("encoding the crew failed: {error}")))?;
    atomic_file::replace(path, &bytes).map_err(|error| io_error("saving the crew", &error))
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
