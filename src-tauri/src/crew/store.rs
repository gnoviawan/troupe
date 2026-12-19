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

use super::home::{CrewHomes, LET_GO_DIR};
use super::load::{load, settle_moves, Loaded};
use super::model::{
    validate_group, validate_member, validate_role, CrewError, CrewGroup, CrewMember, CrewState,
    MemberId, PendingMove, CREW_SCHEMA_VERSION, MAX_GROUPS, MAX_MEMBERS,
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
    /// Members whose ROLE.md is longer than the read cap; their `roles`
    /// entry is the start of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated_roles: Vec<String>,
    /// The record is kept as found: every change is refused.
    pub read_only: bool,
    /// Why the record is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_reason: Option<String>,
}

type Listener = Box<dyn Fn(&CrewView) + Send + Sync>;

pub struct CrewStore {
    path: PathBuf,
    homes: CrewHomes,
    /// Why the record must never be written (a newer schema, an unreadable
    /// file, a backup that failed). It still loads for reading.
    read_only: Option<String>,
    writer: Mutex<()>,
    state: Mutex<CrewState>,
    listeners: Mutex<Vec<Listener>>,
}

pub(super) fn now_ms() -> u64 {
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
    /// Load `<data_dir>/crew.json` (see [`super::load`] for what a bad file
    /// does) and finish any let-go folder move a crash interrupted, before
    /// the store answers anything.
    #[must_use]
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let homes = CrewHomes::new(data_dir.join(HOMES_DIR));
        let Loaded {
            mut state,
            read_only,
        } = load(&path);
        if read_only.is_none() && settle_moves(&mut state.pending_moves, &homes) {
            // The folders already moved; a failed save only leaves entries
            // the next write or boot clears.
            if let Err(error) = persist(&path, &state) {
                log::warn!("[crew] could not clear finished let-go moves: {error}");
            }
        }
        log::info!(
            "[crew] loaded {} members and {} groups{}",
            state.members.len(),
            state.groups.len(),
            if read_only.is_some() {
                " (read-only)"
            } else {
                ""
            }
        );
        Self {
            path,
            homes,
            read_only,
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
        let mut roles = BTreeMap::new();
        let mut truncated_roles = Vec::new();
        for member in &state.members {
            // Loaded and upserted members are checked; this only guards
            // the path boundary.
            let Ok(id) = MemberId::parse(&member.id) else {
                continue;
            };
            let role = self.homes.read_role(&id);
            if role.truncated {
                truncated_roles.push(member.id.clone());
            }
            roles.insert(member.id.clone(), role.text);
        }
        CrewView {
            state,
            roles,
            truncated_roles,
            read_only: self.read_only.is_some(),
            read_only_reason: self.read_only.clone(),
        }
    }

    /// Call `listener` with the new view after every change.
    pub fn on_change(&self, listener: impl Fn(&CrewView) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// The record to edit, with finished let-go moves cleared. Refused
    /// when the store is read-only. Call with the writer lock held.
    fn prepare(&self) -> Result<CrewState, CrewError> {
        if let Some(reason) = &self.read_only {
            log::warn!("[crew] a change was refused: the crew is read-only ({reason})");
            return Err(CrewError::ReadOnly {
                reason: reason.clone(),
            });
        }
        let mut next = self.state();
        settle_moves(&mut next.pending_moves, &self.homes);
        Ok(next)
    }

    /// Save `next` when it differs from the stored record and store it.
    /// Answers whether it changed. Call with the writer lock held.
    fn save(&self, next: CrewState) -> Result<bool, CrewError> {
        let changed = next != *self.state.lock();
        if changed {
            persist(&self.path, &next)?;
            *self.state.lock() = next;
        }
        Ok(changed)
    }

    /// Send the current view to every listener and answer it. Call with
    /// the writer lock held, so listeners see the writes in order.
    fn announce(&self) -> CrewView {
        let view = self.view();
        for listener in self.listeners.lock().iter() {
            listener(&view);
        }
        view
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
        let mut next = self.prepare()?;
        let id = validate_member(&mut member, &next)?;
        if let Some(role) = &role {
            validate_role(role)?;
        }
        if next
            .pending_moves
            .iter()
            .any(|moving| moving.id == member.id)
        {
            return Err(CrewError::Io(format!(
                "the old home of {id} is still being moved to {LET_GO_DIR}; try again"
            )));
        }
        let existing = next.member(&member.id).cloned();
        if existing.is_none() && next.members.len() >= MAX_MEMBERS {
            return Err(CrewError::TooLarge {
                what: "the crew (members)".into(),
                limit: MAX_MEMBERS,
            });
        }
        member.created_at = existing
            .as_ref()
            .map_or_else(now_ms, |stored| stored.created_at);
        member.chat_id = existing.and_then(|stored| stored.chat_id);
        let new_role = role.as_deref().filter(|role| {
            let current = self.homes.read_role(&id);
            current.truncated || *role != current.text
        });
        match next
            .members
            .iter_mut()
            .find(|stored| stored.id == member.id)
        {
            Some(stored) => *stored = member,
            None => next.members.push(member),
        }
        // The record first, then the home. ROLE.md is not in the record, so
        // a failed ROLE.md write after the record saved needs no rollback:
        // the file is replaced by rename, the old role stays, the caller
        // gets the error and watchers still hear the record change that
        // landed. Writing ROLE.md first would leave a new role beside an
        // old record, unseen by watchers, whenever the record save failed.
        let changed = self.save(next)?;
        let home = self.homes.ensure(&id, new_role);
        let role_written = new_role.is_some() && home.is_ok();
        let view = if changed || role_written {
            self.announce()
        } else {
            self.view()
        };
        home.map_err(|error| io_error(&format!("writing the home of {id}"), &error))?;
        Ok(view)
    }

    /// Remove the member from the record, its groups and every `canAsk`,
    /// and park its home folder under `.let-go/`. The member's chat stays.
    ///
    /// Crash-safe in three steps: one save removes the member and records
    /// the move as pending; the folder moves; a second save clears the
    /// entry. A crash or a failed move leaves the entry, and the next boot
    /// or write finishes the move. A failure after the first save never
    /// rolls the record back.
    pub fn let_go(&self, id: &str) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let Ok(member_id) = MemberId::parse(id) else {
            return Err(CrewError::UnknownMember(id.to_string()));
        };
        if !next.remove_member(id) {
            return Err(CrewError::UnknownMember(id.to_string()));
        }
        let parked = self.homes.plan_let_go(&member_id, now_ms());
        if let Some(name) = &parked {
            next.pending_moves.push(PendingMove {
                id: id.to_string(),
                from: id.to_string(),
                to: format!("{LET_GO_DIR}/{name}"),
            });
        }
        self.save(next)?;
        match parked {
            Some(name) => match self.homes.park(&member_id, &name) {
                Ok(()) => {
                    let mut cleared = self.state();
                    cleared.pending_moves.retain(|moving| moving.id != id);
                    if let Err(error) = self.save(cleared) {
                        log::warn!("[crew] the let-go of {id} stays pending: {error}");
                    }
                    log::info!("[crew] let go of {id}; home moved to {LET_GO_DIR}/{name}");
                }
                Err(error) => {
                    log::warn!(
                        "[crew] let go of {id}, but its home could not be moved yet ({error}); \
                         the next write or boot retries"
                    );
                }
            },
            None => log::info!("[crew] let go of {id}; it had no home folder"),
        }
        Ok(self.announce())
    }

    /// Add or replace the group with `group.id`.
    pub fn upsert_group(&self, mut group: CrewGroup) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        validate_group(&mut group, &next)?;
        let full = next.groups.len() >= MAX_GROUPS;
        match next.groups.iter_mut().find(|stored| stored.id == group.id) {
            Some(stored) => *stored = group,
            None if full => {
                return Err(CrewError::TooLarge {
                    what: "the crew (groups)".into(),
                    limit: MAX_GROUPS,
                });
            }
            None => next.groups.push(group),
        }
        self.finish(next)
    }

    /// Delete a group; deleting one that is gone changes nothing.
    pub fn delete_group(&self, id: &str) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.groups.retain(|group| group.id != id);
        self.finish(next)
    }

    /// Pause the whole crew until `until` (epoch ms), or resume it (`None`).
    pub fn set_paused_until(&self, until: Option<u64>) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.paused_until = until;
        self.finish(next)
    }

    /// Save `next` and announce it when it changed.
    fn finish(&self, next: CrewState) -> Result<CrewView, CrewError> {
        if self.save(next)? {
            Ok(self.announce())
        } else {
            Ok(self.view())
        }
    }
}

/// Write the record atomically. A failure after the rename (the folder
/// sync) still left the new record on disk: that counts as saved, so the
/// caller never rolls back a change that landed.
fn persist(path: &Path, state: &CrewState) -> Result<(), CrewError> {
    let mut state = state.clone();
    state.version = CREW_SCHEMA_VERSION;
    let bytes = serde_json::to_vec_pretty(&state)
        .map_err(|error| CrewError::Io(format!("encoding the crew failed: {error}")))?;
    match atomic_file::replace(path, &bytes) {
        Ok(()) => Ok(()),
        Err(error) if std::fs::read(path).is_ok_and(|on_disk| on_disk == bytes) => {
            log::warn!("[crew] saved the crew, but syncing its folder failed: {error}");
            Ok(())
        }
        Err(error) => Err(io_error("saving the crew", &error)),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
