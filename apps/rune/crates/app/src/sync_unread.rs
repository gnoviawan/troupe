//! A shared key written before it was read (`settings/app`, `settings/keyboard-shortcuts`).
//!
//! A write needs the revision this client read, so the host can tell it from a blind overwrite
//! of what another device saved. When the boot read failed (or has not answered), the user's
//! change cannot be sent yet. It is held here with the toast the React client shows for a
//! refused write (`use-persistence-error-toasts.ts`, `STORE_BASE_REQUIRED` and
//! `STORE_NOT_HYDRATED`), and the read is asked for again (also when the link comes back).
//! Each write records the fields it changed against what the screen showed before it, so a
//! reset or a pick of a default value counts as a change too. When a read lands, the host's
//! record stands except for the fields the user changed, the screen loads that record (the
//! loader may normalize it), and what the screen then holds goes out over the fresh revision.
//! A write is never sent without a base revision, so the guard that keeps one device from
//! overwriting another stays whole.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::sync::{CLOSED, Pending, Shared};

/// The user's writes to a key this client has not read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unread {
    /// The record the key shows while it is unread (the defaults), the start of a merge when
    /// the host has no record.
    baseline: Value,
    /// What the key's screen showed before the newest write.
    shown: Value,
    /// Each field the user set, with its newest value.
    set: Map<String, Value>,
    /// Each field the user removed.
    removed: BTreeSet<String>,
    /// A Reset all the user made: the record it wrote, and the fields it keeps from the host's
    /// record. The merge starts from it, so the host's values do not come back.
    reset: Option<(Value, &'static [&'static str])>,
}

impl Unread {
    /// `shown` is what the screen showed before the first held write: the defaults at boot, or
    /// the previous computer's values kept on screen through an in-place host switch.
    pub(crate) fn new(baseline: Value, shown: Value) -> Self {
        Unread { shown, baseline, set: Map::new(), removed: BTreeSet::new(), reset: None }
    }

    /// Records the fields `data` changes against what the screen showed, then takes it as shown.
    pub(crate) fn record(&mut self, data: &Value) {
        if let (Some(next), Some(shown)) = (data.as_object(), self.shown.as_object()) {
            for (field, value) in next {
                if shown.get(field) != Some(value) {
                    self.set.insert(field.clone(), value.clone());
                    self.removed.remove(field);
                }
            }
            for field in shown.keys().filter(|f| !next.contains_key(*f)) {
                self.set.remove(field);
                self.removed.insert(field.clone());
            }
        }
        self.shown = data.clone();
    }

    /// A Reset all: the merge starts from `data`, apart from the `keep` fields, which stay the
    /// host's unless the user changed them; earlier changes to other fields are replaced by it.
    pub(crate) fn reset(&mut self, data: &Value, keep: &'static [&'static str]) {
        self.set.retain(|field, _| keep.contains(&field.as_str()));
        self.removed.retain(|field| keep.contains(&field.as_str()));
        self.reset = Some((data.clone(), keep));
        self.shown = data.clone();
    }

    #[cfg(test)]
    pub(crate) fn set_field(&self, field: &str) -> Option<&Value> {
        self.set.get(field)
    }
}

/// The `settings/…` stored values' name in the toast (`KEY_LABELS` in
/// `use-persistence-error-toasts.ts`).
const LABEL: &str = "the settings";

impl State {
    /// The record a key shows while it is unread, when a write to it may be held until the
    /// read lands. Keys with their own unread handling (the pinned commands queue their toggles,
    /// the agent configs refuse the save on their own screens) return `None`.
    pub(crate) fn unread_baseline(&self, shared: Shared) -> Option<Value> {
        match shared {
            Shared::AppSettings => Some(Value::Object(model::settings::defaults())),
            Shared::Shortcuts => serde_json::to_value(model::shortcuts::defaults(self.shortcuts.platform)).ok(),
            Shared::PinnedCommands | Shared::AcpAgents | Shared::AcpAuthMethods => None,
        }
    }

    /// Whether a read of the key is on the wire.
    pub(crate) fn shared_read_in_flight(&self, shared: Shared) -> bool {
        self.session.sync.pending.values().any(|p| matches!(p, Pending::ReadShared(s) if *s == shared))
    }

    pub(crate) fn request_shared_read(&mut self, shared: Shared) {
        self.call(WsRequestType::StoreRead, json!({ "key": shared.host_key() }), Pending::ReadShared(shared));
    }

    /// A write to a key this client never read: it is held (the newest value only), the user
    /// is told, and the read is asked for again unless one is already coming.
    pub(crate) fn write_unread_shared(&mut self, shared: Shared, data: Value) {
        let Some(baseline) = self.unread_baseline(shared).filter(|_| data.is_object()) else {
            log::warn!("[app] not writing {}: it was never read", shared.host_key());
            return;
        };
        let first = !self.session.sync.unread.contains_key(&shared);
        let key = shared.host_key();
        let shown = self.session.sync.unread_screens.remove(&shared).unwrap_or_else(|| baseline.clone());
        let resetting = self.session.sync.unread_resetting.remove(&shared);
        let held = self.session.sync.unread.entry(shared).or_insert_with(|| Unread::new(baseline, shown));
        if resetting {
            held.reset(&data, reset_keeps(shared));
        } else {
            held.record(&data);
        }
        let coming = self.shared_read_in_flight(shared);
        log::warn!("[app] holding the write to {key}: it was never read (read in flight: {coming})");
        if !coming {
            self.request_shared_read(shared);
        }
        if first && !coming {
            self.toast_error(
                &format!("Could not save {LABEL}"),
                "This page has not loaded its stored value yet. Retrying.",
            );
        }
    }

    /// A read of a shared key landed: the value goes to its screen, with the user's held
    /// changes laid over it, and the held write goes out over the revision just read.
    pub(crate) fn shared_read_settled(&mut self, shared: Shared, fresh: Option<Value>) {
        let Some(held) = self.session.sync.unread.remove(&shared) else {
            self.shared_loaded(shared, fresh.clone());
            return self.note_agreed(shared, fresh.as_ref(), false);
        };
        let merged = merge_held(fresh.as_ref(), &held);
        log::info!("[app] applying the held write to {} over the stored value", shared.host_key());
        self.shared_loaded(shared, Some(merged.clone()));
        self.note_agreed(shared, fresh.as_ref(), true);
        // The loader may normalize the record and write that itself; otherwise what the screen
        // now holds goes out, so a raw merge never lands over a normalized one.
        let screen = self.unread_screen(shared).unwrap_or(merged);
        if fresh.as_ref() != Some(&screen) && !self.shared_write_in_flight(shared) {
            self.write_shared(shared, screen);
        }
    }

    /// What the key's screen holds now.
    pub(crate) fn unread_screen(&self, shared: Shared) -> Option<Value> {
        match shared {
            Shared::AppSettings => Some(Value::Object(self.settings.settings.clone())),
            Shared::Shortcuts => serde_json::to_value(&self.shortcuts.shortcuts).ok(),
            Shared::PinnedCommands | Shared::AcpAgents | Shared::AcpAuthMethods => None,
        }
    }

    /// After a failed read reset the key's screen (to the defaults), the held changes stay and
    /// the next write's changes count against what the screen shows now, held or not.
    pub(crate) fn unread_rebase(&mut self, shared: Shared) {
        let Some(screen) = self.unread_screen(shared) else { return };
        match self.session.sync.unread.get_mut(&shared) {
            Some(held) => held.shown = screen,
            // Nothing held yet: the first write's changes count against the reset screen, not
            // against a snapshot taken before the failure (an in-place host switch).
            None => {
                self.session.sync.unread_screens.insert(shared, screen);
            }
        }
    }

    /// The link's reads were reset (an in-place host switch) while the screens keep the
    /// previous values: a held write's changes count against what the screen shows now.
    pub(crate) fn unread_note_screens(&mut self) {
        for shared in [Shared::AppSettings, Shared::Shortcuts] {
            if let Some(screen) = self.unread_screen(shared) {
                self.session.sync.unread_screens.insert(shared, screen);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn request_read_for_test(&mut self, shared: Shared) {
        self.request_shared_read(shared);
    }

    /// A Reset all is about to write `shared`: while the key is unread, the held write carries
    /// the reset, so the host's values do not come back when the read lands.
    pub(crate) fn unread_note_reset(&mut self, shared: Shared) {
        if !self.shared_read(shared) {
            self.session.sync.unread_resetting.insert(shared);
        }
    }

    /// The link is live again: a held key whose read was dropped with the old link is read again.
    pub(crate) fn unread_reconnected(&mut self) {
        let held: Vec<Shared> = self.session.sync.unread.keys().copied().collect();
        for shared in held {
            if !self.shared_read_in_flight(shared) {
                log::info!("[app] reading {} again for its held write", shared.host_key());
                self.request_shared_read(shared);
            }
        }
    }

    /// A read of a shared key failed. A held write stays held; the next write to the key (or
    /// the next link) reads again, so a host that is down is not asked in a loop.
    pub(crate) fn shared_read_failed(&mut self, shared: Shared, code: &str) {
        if !self.session.sync.unread.contains_key(&shared) || code == CLOSED {
            return;
        }
        self.toast_error(
            &format!("Could not save {LABEL}"),
            &format!("Their stored value could not be read ({code}). The change is kept and saved once it loads."),
        );
    }
}

/// The stored record (`fresh`, or the unread baseline when the key is absent) with every field
/// the user set replaced by its held value, and every field the user removed dropped.
/// The fields a key's Reset all keeps.
fn reset_keeps(shared: Shared) -> &'static [&'static str] {
    match shared {
        Shared::AppSettings => &model::settings::RESET_KEEPS,
        _ => &[],
    }
}

pub(crate) fn merge_held(fresh: Option<&Value>, held: &Unread) -> Value {
    if let Some((Value::Object(reset), keep)) = &held.reset {
        let mut out = reset.clone();
        let fresh = fresh.and_then(Value::as_object);
        for field in keep.iter() {
            if let Some(value) = fresh.and_then(|f| f.get(*field)) {
                out.insert((*field).to_owned(), value.clone());
            }
        }
        return apply_changes(out, held);
    }
    // A missing or non-object record (the loader reads it as empty) starts from the baseline.
    let out: Map<String, Value> = match (fresh, &held.baseline) {
        (Some(Value::Object(map)), _) | (_, Value::Object(map)) => map.clone(),
        _ => return held.shown.clone(),
    };
    apply_changes(out, held)
}

/// `out` with the user's set fields laid over it and removed fields dropped.
fn apply_changes(mut out: Map<String, Value>, held: &Unread) -> Value {
    for (field, value) in &held.set {
        out.insert(field.clone(), value.clone());
    }
    for field in &held.removed {
        out.remove(field);
    }
    Value::Object(out)
}
