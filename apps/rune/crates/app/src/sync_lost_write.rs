//! A write of a shared key whose reply was lost (the socket dropped, or the link was replaced),
//! and a newer value that waited while the host merged a write.
//!
//! The host may or may not have taken a lost write. It keeps every field newer than the revision
//! a write was derived from, so the next write over the old revision would lose to this client's
//! own lost one. The key is read first. The fields the user changed since this client and the
//! host last agreed then go over what the host holds now, and the rest stays as the host has it,
//! so another device's change is not undone. When another device changed the same field, its
//! value stands over the lost write's, as it would have on the host, but not over a change the
//! user made after that write.
//!
//! A list (the agent configs, the pinned commands) has no fields to merge. When the host holds
//! what the lost write sent, that write landed and a newer list goes over the revision just read;
//! otherwise it goes over the old one and the host decides.

use serde_json::Value;

use crate::State;
use crate::sync::{CLOSED, Shared};

/// `sent` with each field that changed on the host since `agreed`: by `sent` itself, or by
/// another device, whose value then stands.
fn uncontested(agreed: &Value, theirs: &Value, sent: &Value) -> Option<Value> {
    let mut out = sent.as_object()?.clone();
    for (field, held) in theirs.as_object()?.iter().filter(|(field, held)| agreed.get(*field) != Some(*held)) {
        out.insert(field.clone(), held.clone());
    }
    Some(Value::Object(out))
}

/// `under` with the fields of `over` laid over it, or `over` when they aren't both records.
fn overlay(under: &Value, over: &Value) -> Value {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            let mut out = under.clone();
            out.extend(over.iter().map(|(field, value)| (field.clone(), value.clone())));
            Value::Object(out)
        }
        _ => over.clone(),
    }
}

/// `theirs` with what `ours` changed since `agreed`, and the fields only the loader gave a value;
/// `None` unless all three are records.
fn merge(agreed: &Value, theirs: &Value, ours: &Value) -> Option<Value> {
    let (agreed, theirs, ours) = (agreed.as_object()?, theirs.as_object()?, ours.as_object()?);
    let mut out = theirs.clone();
    out.retain(|field, _| ours.contains_key(field) || !agreed.contains_key(field));
    for (field, value) in ours.iter().filter(|(field, value)| agreed.get(*field) != Some(*value) || !theirs.contains_key(*field)) {
        out.insert(field.clone(), value.clone());
    }
    Some(Value::Object(out))
}

impl State {
    /// A write of `shared` failed. When its reply was lost, the key is read before the next
    /// write: true. The key counts as being written until then. The agent configs' screens take
    /// a lost save back themselves, so theirs is only held for a newer value.
    pub(crate) fn hold_lost_write(&mut self, shared: Shared, code: &str) -> bool {
        if code != CLOSED || (shared == Shared::AcpAgents && !self.session.sync.queued.contains_key(&shared)) {
            return false;
        }
        log::info!("[app] reading {} to see whether its last write landed", shared.host_key());
        self.session.sync.lost_writes.insert(shared);
        self.reread_lost_writes();
        true
    }

    /// The host's value of `shared` was read. While this client's own change is on its way,
    /// returns the value to show with that change; the write's reply brings the revision. After
    /// a lost write, the change goes out now unless the host has it.
    pub(crate) fn own_change_over_read(&mut self, shared: Shared, revision: u64, read: Option<&Value>) -> Option<Value> {
        let sync = &mut self.session.sync;
        if !sync.lost_writes.remove(&shared) {
            return sync.queued.get(&shared).or_else(|| sync.writing.get(&shared)).cloned();
        }
        let sent = sync.writing.remove(&shared)?;
        let landed = read == Some(&sent);
        let queued = sync.queued.remove(&shared);
        // First what the lost write changed, then what the user changed after it, which may
        // take a field back to the value it had before.
        let merged = sync.agreed.get(&shared).zip(read).and_then(|(agreed, read)| {
            let with_sent = merge(agreed, read, &uncontested(agreed, read, &sent)?)?;
            queued.as_ref().map_or(Some(with_sent.clone()), |newest| merge(&sent, &with_sent, newest))
        });
        let by_field = merged.is_some();
        let next = merged.or(queued).unwrap_or(sent);
        let held = read == Some(&next);
        if landed || by_field || held || read.is_none() {
            sync.revisions.insert(shared, revision);
            if let Some(read) = read {
                // The fields the host lacks keep the values the loader gave them.
                let agreed = sync.agreed.get(&shared).map_or_else(|| read.clone(), |agreed| overlay(agreed, read));
                sync.agreed.insert(shared, agreed);
            }
        }
        if !held {
            self.write_shared(shared, next.clone());
            return Some(next);
        }
        log::info!("[app] the host already holds {}", shared.host_key());
        if shared == Shared::AcpAgents {
            // No write goes out whose reply would end the save on these screens.
            self.selector_agents_saved(Ok(()));
            self.agents_saved(Ok(()));
        }
        Some(next)
    }

    /// A read of `shared` failed: true when it was asked after a lost write, whose value stays
    /// on screen. A dropped link asks again; after any other failure the newest value goes out
    /// over the old revision.
    pub(crate) fn lost_write_unread(&mut self, shared: Shared, code: &str) -> bool {
        if !self.session.sync.lost_writes.contains(&shared) {
            return false;
        }
        if code == CLOSED {
            self.reread_lost_writes();
            return true;
        }
        let sync = &mut self.session.sync;
        sync.lost_writes.remove(&shared);
        let sent = sync.writing.remove(&shared);
        if let Some(next) = sync.queued.remove(&shared).or(sent) {
            self.write_shared(shared, next);
        }
        true
    }

    /// The host answered a write of `shared` with `merged`, when it kept another device's
    /// fields. Returns the value that waited, which was made before that: it takes those fields
    /// unless the user changed them since, and the screen shows them.
    pub(crate) fn waiting_after_write(&mut self, shared: Shared, merged: Option<Value>) -> Option<Value> {
        let sync = &mut self.session.sync;
        let sent = sync.writing.remove(&shared);
        let waiting = sync.queued.remove(&shared);
        if let Some(agreed) = merged.clone().or_else(|| sent.clone()) {
            sync.agreed.insert(shared, agreed);
        }
        let waiting = waiting?;
        let Some(next) = sent.zip(merged).and_then(|(sent, merged)| merge(&sent, &merged, &waiting)) else {
            return Some(waiting);
        };
        self.shared_changed(shared, next.clone());
        Some(next)
    }

    /// `shared` was read and its screen loaded it, with `held` changes of the user laid over it
    /// or not. What the user changes is counted against the record as loaded: the loader adds
    /// the fields the host doesn't have.
    pub(crate) fn note_agreed(&mut self, shared: Shared, read: Option<&Value>, held: bool) {
        let loaded = self.unread_screen(shared).filter(|_| !held);
        let agreed = loaded.or_else(|| match (self.unread_baseline(shared), read) {
            (Some(baseline), Some(read)) => Some(overlay(&baseline, read)),
            (baseline, read) => read.cloned().or(baseline),
        });
        self.session.sync.agreed.extend(agreed.map(|agreed| (shared, agreed)));
    }

    /// Reads each key whose write was lost, unless a read of it is on the wire.
    pub(crate) fn reread_lost_writes(&mut self) {
        let waiting: Vec<Shared> = self.session.sync.lost_writes.iter().copied().collect();
        for shared in waiting {
            if !self.shared_read_in_flight(shared) {
                self.request_shared_read(shared);
            }
        }
    }
}
