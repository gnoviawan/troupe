//! The Crew store: the record in one atomic JSON file in the data dir, the
//! member home folders beside it, and the listeners every change reaches.
//!
//! Every write runs under one writer lock: read, edit, validate, save,
//! store, then announce. Listeners are called under that lock too, so the
//! snapshots they see follow the order of the writes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde::Serialize;

use super::approvals::asks_less;
use super::asking::{Asking, AsksView};
use super::check::{Known, Looks};
use super::failed_opens::FailedOpens;
use super::folders::Folders;
use super::home::{CrewHomes, LET_GO_DIR};
use super::load::{load, settle_moves, Loaded};
use super::made::MadeFiles;
use super::model::{
    validate_group, validate_member, validate_role, CrewError, CrewGroupEdit, CrewMember,
    CrewState, MemberId, PendingMove, CREW_SCHEMA_VERSION, MAX_GROUPS, MAX_MEMBERS,
    MAX_PENDING_MOVES,
};
use super::open_agents::OpenAgents;
use super::place::OpenLocks;
use super::private::Retired;
use super::remembered::Remembered;
use super::rooms::who_first;
use super::seats::ChatIndex;
use super::skills::Skills;
use super::told::Told;
use crate::acp::atomic_file;
use crate::acp::orchestrator::SubagentApprovals;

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
    /// How much "Ask me first" asks, by member and by agent.
    pub asks: AsksView,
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
    pub(super) path: PathBuf,
    pub requests: super::requests::RequestStore,
    pub(super) homes: CrewHomes,
    /// Why the record must never be written (a newer schema, an unreadable
    /// file, a backup that failed). It still loads for reading.
    read_only: Option<String>,
    /// The record was there at boot and all of it loaded.
    pub(super) whole: bool,
    /// See [`super::load::may_miss_some`].
    may_miss_some: bool,
    pub(super) writer: Mutex<()>,
    pub(super) state: Mutex<CrewState>,
    /// `state` counts rule uses the file does not (see [`super::rule_uses`]).
    pub(super) unsaved_uses: AtomicBool,
    /// Derived from `state` each time it is stored.
    chats: Mutex<ChatIndex>,
    pub(super) opening: OpenLocks,
    pub(super) open_agents: OpenAgents,
    /// How many turns run at once outside the personal chats
    /// ([`super::rooms::who_first`]).
    pub(super) turns_at_once: usize,
    pub(super) failed_opens: FailedOpens,
    pub(super) told: Told,
    pub(super) looks: Looks,
    pub(super) folders: Folders,
    /// What the members wrote into their notes, and the way back.
    pub remembered: Remembered,
    /// The files that the members made with their answers.
    pub(crate) made: MadeFiles,
    /// What the members know how to do.
    pub skills: Skills,
    /// The addresses the user wrote or allowed something to.
    pub(super) known: Known,
    /// The newest `createdAt` handed out, so a member re-hired in the same
    /// millisecond it was let go still gets a new one: an open bound to the
    /// old hire can never commit to the new one.
    last_hire: Mutex<u64>,
    committed_view: Mutex<CrewView>,
    pub(super) asking: Asking,
    pub(super) given: super::given::GivenChats,
    pub(super) picked: super::for_group::Picked,
    listeners: Mutex<Vec<Listener>>,
    /// Fields because the store that tests share has room for all of them.
    pub(super) max_members: usize,
    pub(super) max_groups: usize,
}

/// As many as the memory of this machine allows. A test sets the number it is
/// about, so none depends on where it runs.
fn turns_at_once() -> usize {
    if cfg!(test) {
        return usize::MAX;
    }
    let most = who_first::most_with(crate::machine_memory::total_bytes());
    log::info!("[crew] up to {most} turns may run at once outside personal chats");
    most
}

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

pub(super) fn io_error(what: &str, error: &std::io::Error) -> CrewError {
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
            whole,
        } = load(&path);
        let may_miss_some = super::load::may_miss_some(&path, whole, &homes);
        if read_only.is_none()
            && !state.pending_moves.is_empty()
            && matches!(persist(&path, &state), Ok(Durability::Durable))
            && settle_moves(&mut state.pending_moves, &homes)
        {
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
        if read_only.is_none() {
            make_missing_homes(&state, &homes);
        }
        let asking = Asking::open(data_dir, &state);
        let asks = asking.view(&state);
        let committed_view = Mutex::new(build_view(&state, &homes, &read_only, asks));
        let is_read_only = read_only.is_some();
        let is_whole = !is_read_only && !may_miss_some;
        // First, because they say where a skill counts.
        let remembered = Remembered::open(data_dir, &state, is_read_only);
        let groups = remembered.groups();
        let skills = Skills::open(data_dir, &state, &groups, &homes, is_whole, is_read_only);
        let known = Known::open(data_dir, &state, &groups, is_whole, is_read_only);
        let made = MadeFiles::open(data_dir, &state, groups, &homes, is_whole);
        let store = Self {
            asking,
            given: super::given::GivenChats::open(data_dir, &state),
            picked: Default::default(),
            committed_view,
            requests: super::requests::RequestStore::open(data_dir),
            path,
            homes,
            read_only,
            whole,
            may_miss_some,
            writer: Mutex::new(()),
            chats: Mutex::new(ChatIndex::of(&state)),
            opening: OpenLocks::default(),
            open_agents: OpenAgents::here(),
            turns_at_once: turns_at_once(),
            failed_opens: FailedOpens::default(),
            told: Told::default(),
            looks: Looks::default(),
            folders: Folders::default(),
            remembered,
            made,
            skills,
            known,
            last_hire: Mutex::new(
                state
                    .members
                    .iter()
                    .map(|member| member.created_at)
                    .max()
                    .unwrap_or(0),
            ),
            state: Mutex::new(state),
            unsaved_uses: AtomicBool::new(false),
            listeners: Mutex::new(Vec::new()),
            max_members: MAX_MEMBERS,
            max_groups: MAX_GROUPS,
        };
        store.retire_older();
        store.read_after_a_cut();
        store
    }

    #[must_use]
    pub fn homes(&self) -> &CrewHomes {
        &self.homes
    }

    #[must_use]
    pub fn state(&self) -> CrewState {
        self.state.lock().clone()
    }

    pub(super) fn chat_index(&self) -> parking_lot::MutexGuard<'_, ChatIndex> {
        self.chats.lock()
    }

    /// Store `next` as the record and derive the chat index from it. Call
    /// with the writer lock held.
    fn store_state(&self, next: CrewState) {
        self.chats.lock().follow(&next);
        *self.state.lock() = next;
    }

    /// The record plus every member's role text.
    #[must_use]
    pub fn view(&self) -> CrewView {
        self.committed_view.lock().clone()
    }

    /// Refresh only under the writer lock, after record and home mutations.
    fn refresh_view(&self) {
        let state = self.state();
        let asks = self.asking.view(&state);
        let mut view = build_view(&state, &self.homes, &self.read_only, asks);
        self.folders.mark(&mut view.state.members);
        *self.committed_view.lock() = view;
    }

    /// Call `listener` with the new view after every change. The writer stays
    /// locked meanwhile, so a listener must not change this store.
    pub fn on_change(&self, listener: impl Fn(&CrewView) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// Refused when the record is kept as found and never written.
    pub(super) fn writable(&self) -> Result<(), CrewError> {
        match &self.read_only {
            None => Ok(()),
            Some(reason) => Err(CrewError::ReadOnly {
                reason: reason.clone(),
            }),
        }
    }

    /// Whether a member or group that the record does not name is gone. A record
    /// that could not be read, or not all of it, names nobody it lost.
    pub(super) fn names_everybody(&self) -> bool {
        self.read_only.is_none() && !self.may_miss_some
    }

    /// The record to edit, with finished let-go moves cleared. Refused
    /// when the store is read-only. Call with the writer lock held.
    pub(super) fn prepare(&self) -> Result<CrewState, CrewError> {
        self.writable()
            .inspect_err(|_| log::warn!("[crew] a change was refused: the crew is read-only"))?;
        let mut next = self.state();
        if !next.pending_moves.is_empty() {
            // Re-establish journal durability before retrying any folder move.
            if let Durability::VisibleNotDurable(error) = persist(&self.path, &next)? {
                return Err(error);
            }
            settle_moves(&mut next.pending_moves, &self.homes);
        }
        Ok(next)
    }

    /// Save `next` when it differs from the stored record and store it.
    /// Answers whether it changed. Call with the writer lock held.
    fn save(&self, next: CrewState) -> Result<bool, CrewError> {
        let (changed, unsynced) = self.save_visible(next)?;
        if let Some(error) = unsynced {
            // The replacement landed: publish it, never roll it back, but
            // prevent callers (especially let_go) from proceeding to a move.
            self.announce();
            return Err(error);
        }
        Ok(changed)
    }

    /// [`Self::save`] for a caller with more to write once the record landed:
    /// a replacement that landed but was not synced answers its error beside
    /// the change, and the caller announces it.
    fn save_visible(&self, next: CrewState) -> Result<(bool, Option<CrewError>), CrewError> {
        if next == *self.state.lock() {
            return Ok((false, None));
        }
        let durability = persist(&self.path, &next)?;
        self.store_state(next);
        Ok(match durability {
            Durability::Durable => {
                // `next` began as a copy of `state`, so its counts are the
                // newest.
                self.unsaved_uses.store(false, Ordering::Release);
                (true, None)
            }
            Durability::VisibleNotDurable(error) => (true, Some(error)),
        })
    }

    /// Send the current view to every listener and answer it. Call with
    /// the writer lock held, so listeners see the writes in order.
    pub(super) fn announce(&self) -> CrewView {
        self.refresh_view();
        let view = self.view();
        if self.read_only.is_none() {
            self.remembered.follow(&view.state);
            self.follow_skills(&view.state);
            let groups = self.remembered.groups();
            let is_whole = self.names_everybody();
            self.made
                .follow(&view.state, groups.clone(), is_whole, &self.homes);
            self.known.follow(&view.state, groups, is_whole);
        }
        for listener in self.listeners.lock().iter() {
            listener(&view);
        }
        view
    }

    /// Send the view when what it says about asking changed.
    pub(super) fn announce_asks(&self) {
        let _writer = self.writer.lock();
        let asks = self.asking.view(&self.state());
        let changed = asks != self.committed_view.lock().asks;
        if changed {
            self.announce();
        }
    }

    /// Add or replace the member with `member.id`. `role`, when given,
    /// becomes ROLE.md. The first upsert creates the home folder. The
    /// stored `createdAt`, `chatId` and `folders` are kept. A new member may not take
    /// an id a let-go member still uses (see `refuse_a_let_go_id`).
    pub fn upsert_member(
        &self,
        member: CrewMember,
        role: Option<String>,
    ) -> Result<CrewView, CrewError> {
        self.write_member(member, role, true)
    }

    /// [`Self::upsert_member`] for a device that may not approve: a change
    /// that lets the member ask less is [`CrewError::ApproveNotAllowed`], and
    /// nothing is saved.
    pub fn upsert_member_keeping_approvals(
        &self,
        member: CrewMember,
        role: Option<String>,
    ) -> Result<CrewView, CrewError> {
        self.write_member(member, role, false)
    }

    fn write_member(
        &self,
        mut member: CrewMember,
        role: Option<String>,
        may_approve: bool,
    ) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let id = validate_member(&mut member, &next)?;
        if let Some(role) = &role {
            validate_role(role)?;
        }
        let existing = next.member(&member.id).cloned();
        if !may_approve && asks_less(existing.as_ref(), &member, &next.rules) {
            return Err(CrewError::ApproveNotAllowed);
        }
        let hired = existing.is_none();
        if hired {
            self.refuse_a_let_go_id(&id, &next)?;
        }
        if existing.is_none() && next.members.len() >= self.max_members {
            return Err(CrewError::TooLarge {
                what: "the crew (members)".into(),
                limit: self.max_members,
            });
        }
        member.created_at = existing
            .as_ref()
            .map_or_else(|| self.next_hire(), |stored| stored.created_at);
        let kept = existing.map(|stored| (stored.chat_id, stored.folders));
        (member.chat_id, member.folders) = kept.unwrap_or_default();
        let new_role = role.as_deref().filter(|role| {
            let current = self.homes.read_role(&id);
            current.truncated || *role != current.text
        });
        if let Some(role) = new_role {
            self.user_wrote(None, role, &self.homes.read_role(&id).text);
        }
        match next
            .members
            .iter_mut()
            .find(|stored| stored.id == member.id)
        {
            Some(stored) => *stored = member,
            None => next.members.push(member),
        }
        // Save JSON before replacing ROLE.md. Pre-rename errors preserve the
        // old role; post-rename sync errors leave a visible replacement. Both
        // landed JSON and landed role changes must reach watchers on errors.
        // A record that landed gets its home and role also when its sync
        // failed: the member is on the crew, and the typed role is only here.
        let (changed, unsynced) = self.save_visible(next)?;
        if hired {
            crate::telemetry::record(crate::telemetry::catalog::TelemetryEvent::CrewMemberHired);
        }
        let home = self.homes.ensure(&id, new_role);
        let role_written =
            matches!(home, Ok(true)) || home.as_ref().is_err_and(|error| error.landed);
        let view = if changed || role_written {
            self.announce()
        } else {
            self.view()
        };
        let home =
            home.map_err(|error| io_error(&format!("writing the home of {id}"), &error.source));
        if let Some(error) = unsynced {
            return Err(error);
        }
        home?;
        Ok(view)
    }

    /// Remove the member from the record, its groups and every `canAsk`,
    /// and park its home folder under `.let-go/`. The member's chats stay.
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
        let Some(member) = next.member(id).cloned() else {
            return Err(CrewError::UnknownMember(id.to_string()));
        };
        let now = now_ms();
        let parked = self
            .homes
            .plan_let_go(&member_id, now)
            .map_err(|error| io_error("planning let-go", &error))?;
        if parked.is_some() && next.pending_moves.len() >= MAX_PENDING_MOVES {
            return Err(CrewError::TooLarge {
                what: "pending let-go moves".into(),
                limit: MAX_PENDING_MOVES,
            });
        }
        next.remove_member(id);
        // The chats stay: they reopen in the parked folder from now on.
        next.keep_chats_of(&member, parked.as_deref(), now);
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

    /// Record `chat` as the home chat of the member `id` hired at `hire`
    /// (its `createdAt`), or forget it (`None`). Only the host calls this:
    /// an upsert keeps the stored chat. Refused as an unknown member when
    /// that hire was let go, even if the id was hired again; refused when
    /// the chat is another member's, or a let-go member's.
    pub fn set_member_chat(
        &self,
        id: &MemberId,
        hire: u64,
        chat: Option<&str>,
    ) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        if let Some(chat) = chat {
            if let Some(holder) = next
                .members
                .iter()
                .find(|member| member.id != id.as_str() && member.chat_id.as_deref() == Some(chat))
            {
                return Err(CrewError::Invalid(format!(
                    "that chat is already the home chat of {}",
                    holder.id
                )));
            }
            if let Some(kept) = next.retained_chats.iter().find(|kept| kept.chat_id == chat) {
                return Err(CrewError::Invalid(format!(
                    "that chat is the home chat of {}, who was let go",
                    kept.member_id
                )));
            }
            if next.place_chats.iter().any(|other| other.chat_id == chat) {
                return Err(CrewError::Invalid(
                    "that chat is a crew member's chat for something else".into(),
                ));
            }
        }
        let member = next
            .members
            .iter_mut()
            .find(|member| member.id == id.as_str() && member.created_at == hire)
            .ok_or_else(|| CrewError::UnknownMember(id.to_string()))?;
        member.chat_id = chat.map(str::to_string);
        self.finish(next)
    }

    /// Remove an empty home a losing chat open left for an id no member owns.
    /// The writer lock makes the ownership check and the removal one step as
    /// far as Crew writes are concerned; `remove_dir` only takes an empty
    /// folder and never deletes contents.
    pub(super) fn remove_unowned_empty_home(&self, id: &MemberId) {
        let _writer = self.writer.lock();
        if self.state.lock().member(id.as_str()).is_some() {
            return;
        }
        let home = match self.homes.removable_home(id) {
            Ok(home) => home,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                log::warn!("[crew] left the home of {id} in place: {error}");
                return;
            }
        };
        match std::fs::remove_dir(&home) {
            Ok(()) => log::info!("[crew] removed the empty home of {id} after its open lost"),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) => {}
            Err(error) => {
                log::warn!("[crew] could not remove the empty home of {id}: {error}");
            }
        }
    }

    /// A `createdAt` for a new hire: now, or one past the newest handed out.
    fn next_hire(&self) -> u64 {
        let mut last = self.last_hire.lock();
        *last = now_ms().max(last.saturating_add(1));
        *last
    }

    /// Add or replace the group with the edit's id. What the edit leaves out
    /// keeps its stored value. An edit over a revision the group is no longer
    /// at is [`CrewError::RevisionConflict`], and nothing is saved.
    pub fn upsert_group(&self, edit: impl Into<CrewGroupEdit>) -> Result<CrewView, CrewError> {
        self.write_group(edit.into(), true)
    }

    /// [`Self::upsert_group`] for a device that may not approve: a change
    /// that lets the group's members ask less is
    /// [`CrewError::ApproveNotAllowed`], and nothing is saved.
    pub fn upsert_group_keeping_approvals(
        &self,
        edit: CrewGroupEdit,
    ) -> Result<CrewView, CrewError> {
        self.write_group(edit, false)
    }

    fn write_group(&self, edit: CrewGroupEdit, may_approve: bool) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let stored = next.group(&edit.group.id);
        let asked_before = stored.is_none_or(|group| group.approvals == SubagentApprovals::Ask);
        let base = edit.base_revision;
        if base.is_some() && stored.is_none() {
            return Err(CrewError::UnknownGroup(edit.group.id));
        }
        let mut group = edit.over(stored);
        let valid = validate_group(&mut group, &next);
        let changes = stored != Some(&group);
        if let (Some(base), Some(stored)) = (base, stored) {
            // What is stored already is no conflict: a client sends its edit
            // again when the first reply got lost.
            if base != stored.revision && (changes || valid.is_err()) {
                return Err(CrewError::RevisionConflict {
                    current: stored.revision,
                });
            }
        }
        valid?;
        if !may_approve && asked_before && group.approvals == SubagentApprovals::AllowAll {
            return Err(CrewError::ApproveNotAllowed);
        }
        if changes {
            group.touch();
        }
        let is_new = stored.is_none();
        let before = stored.map_or_else(Vec::new, |group| group.members.clone());
        let id = group.id.clone();
        let full = next.groups.len() >= self.max_groups;
        if is_new && !full {
            // Before the group is there, so nothing of an earlier one with its
            // id can ever be taken for its own.
            let gone = Retired::new(&id);
            next.group_deleted(&gone, now_ms());
            self.retire(&gone)?;
        }
        match next.groups.iter_mut().find(|stored| stored.id == group.id) {
            Some(stored) => *stored = group,
            None if full => {
                return Err(CrewError::TooLarge {
                    what: "the crew (groups)".into(),
                    limit: self.max_groups,
                });
            }
            None => next.groups.push(group),
        }
        next.group_changed(&id, &before, now_ms());
        self.finish(next)
    }

    /// Delete a group; deleting one that is gone changes nothing. The same
    /// save marks its members' chats there, which are deleted after that
    /// ([`super::gone`]): this runs under the writer lock and may not wait.
    pub fn delete_group(&self, id: &str) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let gone = Retired::new(id);
        next.group_deleted(&gone, now_ms());
        let view = self.finish(next)?;
        if let Err(error) = self.retire(&gone) {
            log::warn!(
                "[crew] what was learned in a deleted group keeps its id until another \
                 group gets it ({})",
                error.code()
            );
        }
        Ok(view)
    }

    /// Pause the whole crew until `until` (epoch ms), or resume it (`None`).
    pub fn set_paused_until(&self, until: Option<u64>) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.paused_until = until;
        self.finish(next)
    }

    /// Save `next` and announce it when it changed.
    pub(super) fn finish(&self, next: CrewState) -> Result<CrewView, CrewError> {
        if self.save(next)? {
            Ok(self.announce())
        } else {
            Ok(self.view())
        }
    }
}

/// A visible replacement must update memory, but only Durable authorizes
/// moving a home after its recovery journal has been saved.
pub(super) enum Durability {
    Durable,
    VisibleNotDurable(CrewError),
}

pub(super) fn persist(path: &Path, state: &CrewState) -> Result<Durability, CrewError> {
    let mut state = state.clone();
    state.version = CREW_SCHEMA_VERSION;
    let bytes = serde_json::to_vec_pretty(&state)
        .map_err(|error| CrewError::Io(format!("encoding the crew failed: {error}")))?;
    match atomic_file::replace_tracked(path, &bytes) {
        Ok(()) => Ok(Durability::Durable),
        Err(error) if error.landed => Ok(Durability::VisibleNotDurable(io_error(
            "syncing the visible crew replacement",
            &error.source,
        ))),
        Err(error) => Err(io_error("saving the crew", &error.source)),
    }
}

/// Give each member on the crew a home when it has none: a crash can come
/// between saving the record and making the folder.
fn make_missing_homes(state: &CrewState, homes: &CrewHomes) {
    for member in &state.members {
        let Ok(id) = MemberId::parse(&member.id) else {
            continue;
        };
        // An error is no proof that the folder is missing.
        if !matches!(homes.home_dir(&id).try_exists(), Ok(false)) {
            continue;
        }
        match homes.ensure(&id, None) {
            Ok(_) => log::warn!("[crew] made the missing home of {id}; its role is empty"),
            Err(error) => {
                log::warn!(
                    "[crew] the missing home of {id} could not be made: {}",
                    error.source
                );
            }
        }
    }
}

fn build_view(
    state: &CrewState,
    homes: &CrewHomes,
    read_only: &Option<String>,
    asks: AsksView,
) -> CrewView {
    let mut roles = BTreeMap::new();
    let mut truncated_roles = Vec::new();
    for member in &state.members {
        let Ok(id) = MemberId::parse(&member.id) else {
            continue;
        };
        let role = homes.read_role(&id);
        if role.truncated {
            truncated_roles.push(member.id.clone());
        }
        roles.insert(member.id.clone(), role.text);
    }
    CrewView {
        state: state.clone(),
        roles,
        asks,
        truncated_roles,
        read_only: read_only.is_some(),
        read_only_reason: read_only.clone(),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;

#[cfg(test)]
#[path = "fix3_tests.rs"]
mod fix3_tests;

#[cfg(test)]
#[path = "rehire_tests.rs"]
mod rehire_tests;
