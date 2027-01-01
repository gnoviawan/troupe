//! The shared sidebar layout on the host (issue #2957), as `use-sidebar-layout-sync.ts` and
//! `sidebar-layout-sync.ts` keep it: the project store's groups and project order follow the
//! `sidebar/layout` record every device of the host shares.
//!
//! - With the connection the record is watched; the watch's first frame is the read (a watch
//!   answers with the key's full state, and takes no call of its own). The first time both the
//!   record and the store's first project list are in, the record's arrangement replaces the
//!   store's; a host without a record gets this device's arrangement (the import from
//!   `project-prefs`).
//! - After that, a group or order edit (an `arrangeProjects` op) and the Rail's own ops (folds,
//!   Show more, focus mode) are shown at once and written in order with compare-and-set, one
//!   on the wire at a time. A write another device beat is read again and its op applied to
//!   what it holds, up to [`WRITE_ATTEMPTS`] times; a refused op drops out of what is shown,
//!   except a fold a view-only connection may not write, which stays on this device.
//! - A watched write of another device replaces the store's arrangement.

use model::persistence;
use model::projects::{Event as ProjectEvent, Group, Project};
use std::collections::VecDeque;

use model::sidebar_layout::{
    self, Arrangement, Layout, Op, StoreGroup, apply, arrangement_from_groups, project_arrangement,
};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::sync::Pending;

/// The host key: `sidebar/layout` in the shared compare-and-set scope.
pub(crate) const KEY: &str = "shared/cas/sidebar/layout";
/// Writes lost to another device before an edit is given up.
pub(crate) const WRITE_ATTEMPTS: u32 = 3;
pub(crate) const CAS_FAILED: &str = "STORE_CAS_FAILED";
/// The host refused a write: this connection is view-only.
const FORBIDDEN: &str = "forbidden";

/// The ops a view-only connection keeps on this device when the host refuses them: how the Rail
/// is folded and viewed, not what it holds (`isDeviceOnlyOp` in `sidebar-layout-sync.ts`).
pub(crate) fn is_device_only(op: &Op) -> bool {
    matches!(op, Op::SetCollapsed { .. } | Op::SetShowAll { .. } | Op::FoldProjects { .. } | Op::SetFocusMode { .. } | Op::SetView { .. })
}

/// Waits (seconds) before a read or import that did not land is tried again; the last repeats.
const RETRY_WAITS: [f64; 3] = [1.0, 5.0, 30.0];

/// Where the record's read stands on this link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Read {
    #[default]
    Idle,
    Reading,
    /// Read (the record or its absence).
    Done,
}

/// What a write on the wire is for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Write {
    /// The first record of the host, from this device. Losing the race shows the winner's.
    Import,
    /// The oldest pending op, at this attempt.
    Op(u32),
}

#[derive(Debug, Default)]
pub struct SidebarSync {
    pub(crate) read: Read,
    /// The record as the host last confirmed it; `None` while the host has none.
    pub(crate) layout: Option<Layout>,
    /// The stored value the host holds, as a write's precondition (`Null`: the key is absent).
    expected: Value,
    /// The record has been shown in, or imported from, the store on this link.
    pub(crate) settled: bool,
    pub(crate) writing: bool,
    /// Ops shown but not confirmed yet, oldest first; the oldest is the one on the wire.
    pending: VecDeque<Op>,
    /// Folds the host refused because this connection is view-only: they stay on this device,
    /// shown over the record, until a write of this device lands (it may change the shared
    /// record then, which every device follows).
    device_only: Vec<Op>,
    /// `layout` with `device_only` and `pending` applied: what the Rail draws.
    shown: Option<Layout>,
    /// Bumped whenever `shown` changes, for the rail's list stamp.
    pub(crate) generation: u64,
    /// The store is taking the record's arrangement: its step must not write back.
    applying: bool,
    /// The store's project ids (sorted) when the arrangement last settled: a step that changes
    /// the set is a registry refresh, which takes the record's arrangement instead of writing.
    known_ids: Vec<String>,
    /// A watch frame came while a write or read was out: read again once it settles.
    missed: bool,
    /// This device's `project-prefs` could not be read: its saved groups are unknown, so it
    /// does not import its arrangement (a groupless import would reach every device).
    pub(crate) prefs_unread: bool,
    /// The project list was reordered here while the prefs were unreadable: the saved order
    /// read later does not replace that.
    pub(crate) reordered_unread: bool,
    /// A read of the unreadable prefs is out (`Pending::RereadPrefs`).
    prefs_rereading: bool,
    /// When the unreadable prefs are read again (seconds), and how many reads came before.
    prefs_retry_due: Option<f64>,
    prefs_retries: usize,
    /// A read of the record failed: what is held may be stale. The next edit or link reads
    /// again before writing (a host that is down is not asked in a loop).
    reread_owed: bool,
    /// The first import failed without a record made (the host down): it is tried again after
    /// [`RETRY_WAITS`], not only on the next frame or list (chat actions need the record).
    import_failed: bool,
    import_retry_due: Option<f64>,
    import_retries: usize,
    /// The host holds a record this build cannot read (a later version): nothing is written over
    /// it, and the rail keeps its device-only behaviour.
    unsupported: bool,
}

impl SidebarSync {
    fn refresh(&mut self) {
        self.shown = self.layout.as_ref().map(|layout| {
            let mut shown = layout.clone();
            for op in self.device_only.iter().chain(&self.pending) {
                apply(&mut shown, op);
            }
            shown
        });
        self.generation += 1;
    }

    /// The layout the Rail shows, `None` before the record is read (or while the host has none).
    pub(crate) fn shown(&self) -> Option<&Layout> {
        self.shown.as_ref()
    }
}

/// A read reply's stored value as the host keeps it (the envelope), `None` when the key is
/// absent (revision 0).
fn stored_raw(reply: Option<&Value>) -> Option<Value> {
    let reply = reply?;
    if reply.get("revision").and_then(Value::as_u64).unwrap_or(0) == 0 {
        return None;
    }
    reply.get("value").cloned()
}

fn sorted_ids(store: &model::projects::State) -> Vec<String> {
    let mut ids: Vec<String> = store.projects.iter().map(|p| p.id.clone()).collect();
    ids.sort();
    ids
}

pub(crate) fn store_arrangement(store: &model::projects::State) -> (Vec<String>, Arrangement) {
    let ids: Vec<String> = store.projects.iter().map(|p| p.id.clone()).collect();
    let groups: Vec<StoreGroup> = store
        .groups
        .iter()
        .map(|g| StoreGroup {
            id: g.id.clone(),
            name: g.name.clone(),
            color: g.color.clone(),
            is_collapsed: g.is_collapsed,
            project_ids: g.project_ids.clone(),
        })
        .collect();
    let arrangement = arrangement_from_groups(&groups, &ids);
    (ids, arrangement)
}

/// The store's projects in `arrangement`'s order: the ungrouped ones first, then each group's;
/// a project it does not list keeps its place after (`applyArrangementToProjectStore`).
pub(crate) fn arranged_store(store: &model::projects::State, arrangement: &Arrangement) -> (Vec<Project>, Vec<Group>) {
    let groups = arrangement
        .groups
        .iter()
        .map(|g| Group {
            id: g.id.clone(),
            name: g.name.clone(),
            project_ids: g.project_ids.clone(),
            is_collapsed: Some(g.collapsed),
            color: g.color.clone(),
        })
        .collect();
    let mut rest = store.projects.clone();
    let mut ordered = Vec::with_capacity(rest.len());
    let listed = arrangement.ungrouped.iter().chain(arrangement.groups.iter().flat_map(|g| &g.project_ids));
    for id in listed {
        if let Some(at) = rest.iter().position(|p| p.id == *id) {
            ordered.push(rest.remove(at));
        }
    }
    ordered.extend(rest);
    (ordered, groups)
}

impl State {
    /// With the connection: watch the record; its first frame reads it.
    pub(crate) fn sidebar_begin(&mut self) {
        let sync = &mut self.session.sidebar;
        sync.read = Read::Reading;
        sync.settled = false;
        sync.writing = false;
        self.send(client::ws::Command::Watch { watch: WsWatchName::Store, scope: KEY.to_owned() });
    }

    /// Hold `stored` (the host's stored value, `None` when the key is absent) as the record. A
    /// value this build cannot read is held as no record, and marked so it is never imported over.
    fn sidebar_hold(&mut self, stored: Option<Value>) {
        let data = stored.as_ref().map(|value| persistence::unwrap_stored(value.clone()));
        let unsupported = data.as_ref().is_some_and(|data| !sidebar_layout::is_supported(data));
        if unsupported && !self.session.sidebar.unsupported {
            log::warn!("[sidebar-layout] the shared layout is a version this build cannot read; leaving it alone");
        }
        let sync = &mut self.session.sidebar;
        sync.unsupported = unsupported;
        sync.layout = data.filter(|_| !unsupported).map(|data| sidebar_layout::parse(&data));
        sync.expected = stored.unwrap_or(Value::Null);
        sync.refresh();
    }

    /// Another device changed the project arrangement (`before` → the record held now): an
    /// arrangement queued before that is not written over it (React skips it the same way).
    /// A record that went (or turned unreadable) takes every queued edit with it: none was made
    /// on whatever replaces it.
    fn sidebar_drop_stale_arrangements(&mut self, before: Option<&Layout>) {
        let Some(before) = before else { return };
        let sync = &mut self.session.sidebar;
        if sync.layout.is_none() {
            if !sync.pending.is_empty() {
                sync.pending.clear();
                sync.refresh();
            }
            return;
        }
        if !sync.pending.iter().any(|op| matches!(op, Op::ArrangeProjects { .. })) {
            return;
        }
        let Some(now) = sync.layout.as_ref() else { return };
        let (ids, _) = store_arrangement(&self.session.projects.store);
        if project_arrangement(before, &ids) == project_arrangement(now, &ids) {
            return;
        }
        log::warn!("[sidebar-layout] another device changed the project list first; showing its order");
        let sync = &mut self.session.sidebar;
        sync.pending.retain(|op| !matches!(op, Op::ArrangeProjects { .. }));
        sync.refresh();
        self.sidebar_push();
    }

    /// A read failed while no record is held (a lost import's read): nothing can be shown or
    /// written until one lands, and the next edit asks for it (no polling of a host that is down).
    fn sidebar_read_owed_without_record(&self) -> bool {
        let sync = &self.session.sidebar;
        sync.reread_owed && sync.layout.is_none() && sync.settled && !sync.writing && !sync.unsupported
    }

    /// A new link: what failed to read on the last one is read again (`project-prefs` this
    /// device could not read, a record read that failed).
    pub(crate) fn sidebar_reconnected(&mut self) {
        if self.session.sidebar.prefs_unread && self.prefs_answered() {
            self.sidebar_reread_prefs();
        }
        if self.session.sidebar.reread_owed && !self.session.sidebar.writing && self.session.sidebar.read == Read::Done {
            self.sidebar_reconcile();
        }
    }

    /// This device's `project-prefs`, read again after they were unreadable. Once they read, a
    /// host with no shared record imports this device's arrangement with its saved groups (they
    /// join the store first, as React's `mergeRecoveredPrefs` does).
    pub(crate) fn sidebar_prefs_reread(&mut self, result: Result<Option<Value>, WsError>) {
        self.session.sidebar.prefs_rereading = false;
        let record = match result {
            Ok(reply) => match crate::sync::stored_value(reply).map(serde_json::from_value::<model::prefs::Record>) {
                Some(Ok(record)) => Some(record),
                None => None,
                Some(Err(e)) => return log::warn!("[sidebar-layout] this device's prefs stay unreadable: {e}"),
            },
            Err(e) => return log::warn!("[sidebar-layout] reading this device's prefs again failed: {}", e.code),
        };
        // Only the read that turns them readable brings their groups and order back: a second
        // reply (the link's boot read and the read again can both be out) must not undo a
        // reorder made after the first.
        let recovered = std::mem::replace(&mut self.session.sidebar.prefs_unread, false);
        if recovered {
            self.prefs_fill_projects(record.as_ref());
            self.sidebar_merge_recovered(record.as_ref());
        }
        self.projects_step(model::projects::Event::LoadProjectPrefs(record));
        self.hydrate_project_secrets();
        self.prefs_save_owed();
        self.sidebar_settle();
    }

    /// Reads prefs that hold back a save again now, not after the pause (the app is quitting).
    pub(crate) fn sidebar_reread_prefs_now(&mut self) {
        if self.session.sidebar.prefs_unread && !self.session.sidebar.prefs_rereading && self.prefs_answered() {
            self.sidebar_reread_prefs();
        }
    }

    /// Read this device's unreadable `project-prefs` again.
    fn sidebar_reread_prefs(&mut self) {
        log::info!("[sidebar-layout] reading this device's prefs again");
        self.session.sidebar.prefs_rereading = true;
        self.call(WsRequestType::StoreRead, json!({ "key": self.device_key(crate::sync::PREFS_KEY) }), Pending::RereadPrefs);
    }

    /// While the prefs stay unreadable on a live link, read them again after 1 s, 5 s, then
    /// every 30 s: a store that recovers lets this device import without a new link. Returns
    /// when to wake next.
    pub(crate) fn sidebar_prefs_tick(&mut self, now: f64) -> Option<f64> {
        let live = self.session.status == client::link::Status::Live;
        let sync = &self.session.sidebar;
        if !sync.prefs_unread || !live || !self.prefs_answered() || sync.prefs_rereading {
            if !self.session.sidebar.prefs_unread {
                self.session.sidebar.prefs_retries = 0;
            }
            self.session.sidebar.prefs_retry_due = None;
            return None;
        }
        let due = *self
            .session
            .sidebar
            .prefs_retry_due
            .get_or_insert(now + RETRY_WAITS[self.session.sidebar.prefs_retries.min(RETRY_WAITS.len() - 1)]);
        if due > now {
            return Some(due);
        }
        self.session.sidebar.prefs_retry_due = None;
        self.session.sidebar.prefs_retries += 1;
        self.sidebar_reread_prefs();
        None
    }

    /// A first import that failed without a record made is tried again after 1 s, 5 s, then
    /// every 30 s on a live link (React's `scheduleImportRetry`). Returns when to wake next.
    pub(crate) fn sidebar_import_tick(&mut self, now: f64) -> Option<f64> {
        let live = self.session.status == client::link::Status::Live;
        let sync = &mut self.session.sidebar;
        if !sync.import_failed || sync.settled || sync.writing || sync.read != Read::Done || !live {
            if !sync.import_failed {
                sync.import_retries = 0;
            }
            sync.import_retry_due = None;
            return None;
        }
        let due = *sync.import_retry_due.get_or_insert(now + RETRY_WAITS[sync.import_retries.min(RETRY_WAITS.len() - 1)]);
        if due > now {
            return Some(due);
        }
        sync.import_retry_due = None;
        sync.import_retries += 1;
        sync.import_failed = false;
        log::info!("[sidebar-layout] trying the shared layout import again");
        self.sidebar_settle();
        None
    }

    /// Prefs read again after they were unreadable (`mergeRecoveredPrefs`): with no shared
    /// record held, their saved groups join the store, and their saved order comes back unless
    /// the list was reordered meanwhile, so the first import carries this device's arrangement.
    pub(crate) fn sidebar_merge_recovered(&mut self, record: Option<&model::prefs::Record>) {
        let reordered = std::mem::take(&mut self.session.sidebar.reordered_unread);
        if self.session.sidebar.layout.is_some() || self.session.sidebar.unsupported {
            return;
        }
        let Some(record) = record else { return };
        let store = &mut self.session.projects.store;
        for group in &record.groups {
            if !store.groups.iter().any(|g| g.id == group.id) {
                store.groups.push(group.clone());
            }
        }
        if reordered || record.order.is_empty() || !store.is_loaded {
            return;
        }
        let rank = |id: &str| record.order.iter().position(|o| o == id).unwrap_or(record.order.len());
        let ids: Vec<String> = store.projects.iter().map(|p| p.id.clone()).collect();
        let mut sorted = ids.clone();
        sorted.sort_by_key(|id| rank(id));
        if sorted != ids {
            log::info!("[sidebar-layout] this device's saved project order is back");
            self.projects_step(ProjectEvent::ReorderProjects(sorted));
        }
    }

    /// A read of the record answered (after a lost import).
    pub(crate) fn sidebar_read(&mut self, result: Result<Option<Value>, WsError>) {
        self.session.sidebar.writing = false;
        match result {
            Ok(reply) => {
                self.session.sidebar.reread_owed = false;
                let before = self.session.sidebar.layout.clone();
                self.sidebar_hold(stored_raw(reply.as_ref()));
                self.sidebar_drop_stale_arrangements(before.as_ref());
                self.session.sidebar.read = Read::Done;
                if std::mem::take(&mut self.session.sidebar.missed) {
                    // Another device wrote after the host answered this read: read again.
                    return self.sidebar_reconcile();
                }
                if self.session.sidebar.layout.is_none() && self.session.sidebar.settled {
                    // The record is gone (deleted on the host): settle again, which imports.
                    log::info!("[sidebar-layout] the shared layout is gone; importing this device's order");
                    // Edits made on the gone record are not written over its replacement (this
                    // device's import, or another device's that wins it).
                    let sync = &mut self.session.sidebar;
                    sync.pending.clear();
                    sync.refresh();
                    sync.settled = false;
                    return self.sidebar_settle();
                }
                self.sidebar_push();
                self.sidebar_flush();
            }
            Err(e) => {
                // The last record read stays; the next edit or link reads again first.
                log::warn!("[sidebar-layout] reading the shared layout failed: {}", e.code);
                self.session.sidebar.reread_owed = true;
            }
        }
    }

    /// The first time the record is read and the store has its first list: show the record's
    /// arrangement, or import the store's when the host has none.
    fn sidebar_settle(&mut self) {
        let sync = &self.session.sidebar;
        if sync.settled || sync.read != Read::Done || !self.session.projects.store.is_loaded {
            return;
        }
        self.session.sidebar.settled = true;
        self.session.sidebar.known_ids = sorted_ids(&self.session.projects.store);
        if self.session.sidebar.layout.is_some() {
            self.sidebar_push();
            self.sidebar_flush();
            return;
        }
        if self.session.sidebar.unsupported {
            // Not settled, nothing imported: the host's record stays as it is.
            self.session.sidebar.settled = false;
            return;
        }
        if self.session.sidebar.prefs_unread {
            // Not settled: a record another device imports still shows (watch frame).
            log::warn!("[sidebar-layout] no shared layout, and this device's prefs are unreadable: not importing");
            self.session.sidebar.settled = false;
            return;
        }
        let (ids, arrangement) = store_arrangement(&self.session.projects.store);
        log::info!("[sidebar-layout] no shared layout yet; importing this device's {} projects", ids.len());
        self.session.sidebar.import_failed = false;
        let mut next = Layout::default();
        apply(&mut next, &Op::ArrangeProjects { arrangement });
        self.sidebar_write(next, Write::Import);
    }

    /// Show the record's arrangement in the store, unless the store already has it.
    fn sidebar_push(&mut self) {
        let Some(layout) = self.session.sidebar.shown() else { return };
        let store = &self.session.projects.store;
        if !store.is_loaded {
            return;
        }
        let (ids, current) = store_arrangement(store);
        let wanted = project_arrangement(layout, &ids);
        if wanted == current {
            return;
        }
        let (projects, groups) = arranged_store(store, &wanted);
        let active = Some(store.active_project_id.clone());
        self.session.sidebar.applying = true;
        self.projects_step(ProjectEvent::SetProjects(projects, active, Some(groups)));
        self.session.sidebar.applying = false;
    }

    /// After a project store step: settle on the first list, then send an edit. `before` is the
    /// store's arrangement before the step: a step that leaves it as it was (a selection, a
    /// field) is no edit, even while the store still shows an older arrangement than the record
    /// (React's `observed`). `None`: compare with what is shown (after the import).
    pub(crate) fn sidebar_store_changed(&mut self, before: Option<&Arrangement>) {
        if self.session.sidebar.applying {
            return;
        }
        if !self.session.sidebar.settled {
            return self.sidebar_settle();
        }
        if self.sidebar_read_owed_without_record() {
            // A read failed with no record held (after a lost import): this edit reads first.
            return self.sidebar_reconcile();
        }
        // The project set changed (a registry list, an add or a delete): take the record's
        // arrangement, so a project another device grouped keeps its group here.
        let ids_now = sorted_ids(&self.session.projects.store);
        if ids_now != self.session.sidebar.known_ids {
            self.session.sidebar.known_ids = ids_now;
            return self.sidebar_push();
        }
        let Some(layout) = self.session.sidebar.shown() else { return };
        let (ids, current) = store_arrangement(&self.session.projects.store);
        if before.is_some_and(|before| *before == current) || project_arrangement(layout, &ids) == current {
            return;
        }
        self.sidebar_apply(Op::ArrangeProjects { arrangement: current });
    }

    /// Show `op` at once and write it after the ops before it. `false` when there is no record
    /// to apply it to yet: the caller keeps its device-only behaviour.
    pub(crate) fn sidebar_apply(&mut self, op: Op) -> bool {
        if self.sidebar_read_owed_without_record() {
            // The edit stays on this device; the read it starts brings the record back.
            self.sidebar_reconcile();
            return false;
        }
        // A record held from the last link counts while the new link settles: the op shows at
        // once and goes when the record is read again (`sidebar_settle` flushes it).
        let sync = &mut self.session.sidebar;
        if sync.layout.is_none() {
            return false;
        }
        sync.pending.push_back(op);
        sync.refresh();
        self.sidebar_flush();
        true
    }

    /// Write the oldest pending op unless a write is on the wire.
    fn sidebar_flush(&mut self) {
        let sync = &self.session.sidebar;
        if sync.writing || !sync.settled {
            return;
        }
        if sync.reread_owed && !sync.pending.is_empty() {
            // A read failed earlier: read what the host holds before writing over it.
            return self.sidebar_reconcile();
        }
        let (Some(op), Some(layout)) = (sync.pending.front(), &sync.layout) else { return };
        let mut next = layout.clone();
        apply(&mut next, op);
        self.sidebar_write(next, Write::Op(1));
    }

    fn sidebar_write(&mut self, next: Layout, write: Write) {
        self.session.sidebar.writing = true;
        // Numbers as `JSON.stringify` writes them: the host compares React's `expected` with this.
        let value = persistence::js_numbers(persistence::stored(json!(next)));
        // The host refuses a `shared/cas` write whose payload has no `commandId`. The ledgered
        // path resends this payload as it is after a dropped socket, so a resend keeps the id.
        let payload = json!({
            "key": KEY,
            "value": value,
            "expected": self.session.sidebar.expected,
            "commandId": crate::ids::uuid(),
        });
        self.command(WsRequestType::StoreWrite, payload, Pending::WriteSidebarLayout(Box::new((next, write))));
    }

    /// The oldest pending op is done with (written, refused or given up): it leaves what is shown.
    fn sidebar_drop_front(&mut self) {
        let sync = &mut self.session.sidebar;
        sync.pending.pop_front();
        sync.refresh();
    }

    /// A write answered.
    pub(crate) fn sidebar_written(&mut self, next: Layout, write: Write, result: Result<Option<Value>, WsError>) {
        self.session.sidebar.writing = false;
        match (result, write) {
            (Ok(reply), write) => {
                let stored = reply.as_ref().and_then(|r| r.get("value")).cloned().unwrap_or_else(|| persistence::js_numbers(persistence::stored(json!(next))));
                let sync = &mut self.session.sidebar;
                sync.layout = Some(next);
                sync.expected = stored;
                // This device can change the shared record: the folds it kept to itself give way.
                sync.device_only.clear();
                if write == Write::Import {
                    sync.import_retries = 0;
                    sync.refresh();
                    // An edit made while the import was out goes now.
                    self.sidebar_store_changed(None);
                } else {
                    self.sidebar_drop_front();
                }
                // Another device wrote while this write was out: read what the host holds. If the
                // store change above already sent a write, the read waits for that write's reply
                // (`missed` stays set), so it cannot overlap it.
                if !self.session.sidebar.writing && std::mem::take(&mut self.session.sidebar.missed) {
                    return self.sidebar_reconcile();
                }
            }
            (Err(e), Write::Import) if e.code == CAS_FAILED => {
                log::info!("[sidebar-layout] another device imported the shared layout first; showing its order");
                return self.sidebar_reconcile();
            }
            (Err(e), Write::Import) => {
                // Not settled: the next watch frame or store change tries the import again, and
                // so does a timer (`sidebar_import_tick`).
                log::warn!("[sidebar-layout] importing the shared layout failed: {}; trying again", e.code);
                self.session.sidebar.settled = false;
                self.session.sidebar.import_failed = true;
                return;
            }
            (Err(e), Write::Op(_))
                if e.code == FORBIDDEN && self.session.sidebar.pending.front().is_some_and(is_device_only) =>
            {
                // A view-only connection: the fold holds on this device instead of reverting.
                log::info!("[sidebar-layout] this device is view-only; keeping the fold on this device");
                let sync = &mut self.session.sidebar;
                if let Some(op) = sync.pending.pop_front() {
                    sync.device_only.push(op);
                }
                sync.refresh();
                // Another device wrote while the refused write was out: read what it holds.
                if std::mem::take(&mut sync.missed) {
                    return self.sidebar_reconcile();
                }
            }
            // An arrangement too: the read after it shows whether the other device's write
            // changed the project arrangement (then it goes) or only chats (then it goes again).
            (Err(e), Write::Op(attempt)) if e.code == CAS_FAILED && attempt < WRITE_ATTEMPTS => {
                log::info!("[sidebar-layout] another device wrote the shared layout first; applying the op again");
                self.session.sidebar.writing = true;
                self.call(WsRequestType::StoreRead, json!({ "key": KEY }), Pending::RereadSidebarLayout(attempt + 1));
                return;
            }
            (Err(e), Write::Op(_)) => {
                if e.code == CAS_FAILED {
                    log::warn!("[sidebar-layout] gave up an op after {WRITE_ATTEMPTS} lost races");
                } else {
                    log::warn!("[sidebar-layout] writing the shared layout failed: {}", e.code);
                }
                let arrangement = matches!(self.session.sidebar.pending.front(), Some(Op::ArrangeProjects { .. }));
                self.sidebar_drop_front();
                if arrangement {
                    // As above: the dropped arrangement leaves the store too.
                    self.sidebar_push();
                }
                return self.sidebar_reconcile();
            }
        }
        self.sidebar_flush();
    }

    /// Read the record and show it; pending ops go after (`sidebar_read`).
    fn sidebar_reconcile(&mut self) {
        self.session.sidebar.writing = true;
        self.call(WsRequestType::StoreRead, json!({ "key": KEY }), Pending::ReadSidebarLayout);
    }

    /// The read after a lost race: apply the oldest pending op again to what the host holds.
    pub(crate) fn sidebar_reread(&mut self, attempt: u32, result: Result<Option<Value>, WsError>) {
        self.session.sidebar.writing = false;
        match result {
            Ok(reply) => {
                let before = self.session.sidebar.layout.clone();
                self.sidebar_hold(stored_raw(reply.as_ref()));
                if self.session.sidebar.unsupported || self.session.sidebar.layout.is_none() {
                    // Another device wrote a version this build cannot read, or the record is
                    // gone: nothing pending is written over it. A gone record imports again.
                    let sync = &mut self.session.sidebar;
                    sync.pending.clear();
                    sync.refresh();
                    if !sync.unsupported {
                        sync.settled = false;
                        self.sidebar_settle();
                    }
                    return;
                }
                // The op retries on the newer record. An arrangement (the lost one, or one queued
                // behind it) that the other device's write made stale goes: applied again it
                // would undo that device's group or order edit, so the host's order shows. A race
                // lost to a chat edit alone leaves it to go again.
                let lost_arrangement = matches!(self.session.sidebar.pending.front(), Some(Op::ArrangeProjects { .. }));
                self.sidebar_drop_stale_arrangements(before.as_ref());
                // The store shows what was read (with the edits still pending), so a step made
                // before the retry lands (a project selected) has the host's arrangement under it.
                self.sidebar_push();
                let Some(op) = self.session.sidebar.pending.front().cloned() else {
                    // The lost arrangement was dropped, so nothing is written. A frame that
                    // arrived during the read was kept only as `missed`. Read it now, or the
                    // rail stays on the older snapshot until the next edit.
                    self.sidebar_flush();
                    if !self.session.sidebar.writing && std::mem::take(&mut self.session.sidebar.missed) {
                        return self.sidebar_reconcile();
                    }
                    return;
                };
                // An op behind a dropped arrangement starts its own attempts.
                let attempt = if lost_arrangement && !matches!(op, Op::ArrangeProjects { .. }) { 1 } else { attempt };
                let mut next = self.session.sidebar.layout.clone().unwrap_or_default();
                apply(&mut next, &op);
                self.sidebar_write(next, Write::Op(attempt));
            }
            Err(e) => {
                // The op goes; what is held may be stale (a frame may have been missed while the
                // write was out): the next edit or link reads again first.
                log::warn!("[sidebar-layout] reading the shared layout again failed: {}", e.code);
                // Every queued edit goes, not only the lost one: none of them can be shown as the
                // host's or written until a read lands (the next edit or link reads first).
                let sync = &mut self.session.sidebar;
                sync.pending.clear();
                sync.refresh();
                self.sidebar_push();
                self.session.sidebar.reread_owed = true;
                self.session.sidebar.missed = false;
            }
        }
    }

    /// A frame of the record's watch: the first one reads it; a later one is another device's
    /// write (this client's own write settles it instead).
    pub(crate) fn sidebar_watched(&mut self, state: &Value) {
        let exists = state.get("exists").and_then(Value::as_bool) == Some(true);
        if self.session.sidebar.read == Read::Reading {
            // A new link keeps the edits queued on the last one: another device's arrangement
            // written meanwhile, or a record gone, makes them stale before they are written
            // against the value this frame brings.
            let before = self.session.sidebar.layout.clone();
            self.sidebar_hold(state.get("value").cloned().filter(|_| exists));
            self.session.sidebar.read = Read::Done;
            self.sidebar_drop_stale_arrangements(before.as_ref());
            return self.sidebar_settle();
        }
        if self.session.sidebar.writing {
            self.session.sidebar.missed = true;
            return;
        }
        if self.session.sidebar.read != Read::Done {
            return;
        }
        if !exists {
            if !self.session.sidebar.settled {
                // No record (yet, or a failed import): settle again, which imports.
                self.sidebar_hold(None);
                self.sidebar_settle();
            } else if self.session.sidebar.layout.is_some() || self.session.sidebar.unsupported {
                // The record may be gone (an unreadable one too), or the host failed to read it
                // for the watch: a read tells which (`sidebar_read` imports again when it is gone).
                self.sidebar_reconcile();
            }
            return;
        }
        let before = self.session.sidebar.layout.clone();
        self.sidebar_hold(state.get("value").cloned());
        // An arrangement still queued (its write failed) is not written over another device's.
        self.sidebar_drop_stale_arrangements(before.as_ref());
        if !self.session.sidebar.settled {
            return self.sidebar_settle();
        }
        if !self.session.sidebar.unsupported {
            // The frame is what the host holds: an earlier failed read owes nothing now, and
            // edits held back by it go (an absent frame still reads, as the host may have
            // failed to read the key for the watch).
            self.session.sidebar.reread_owed = false;
        }
        self.sidebar_push();
        self.sidebar_flush();
    }
}

#[cfg(test)]
#[path = "sidebar_sync_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sidebar_sync_props_tests.rs"]
mod props_tests;
