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
//! The host takes a list as a whole: when another device changed it, it keeps its own and says
//! so. The agent configs are merged here instead, agent by agent, and written again.
//!
//! The pinned commands are plain names in the user's order, so they aren't merged. When the host
//! holds what the lost write sent, that write landed and a newer list goes over the revision just read;
//! otherwise it goes over the old one and the host decides.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::State;
use crate::sync::{CLOSED, Shared};

/// `sent` with each field that changed on the host since `agreed`: by `sent` itself, or by
/// another device, whose value or removal then stands. A field another device changed and set
/// back looks untouched, so `sent` wins there.
fn uncontested(agreed: &Value, theirs: &Value, sent: &Value, filled: &BTreeSet<String>) -> Option<Value> {
    let mut out = sent.as_object()?.clone();
    for (field, held) in theirs.as_object()?.iter().filter(|(field, held)| agreed.get(*field) != Some(*held)) {
        out.insert(field.clone(), held.clone());
    }
    let removed = |field: &String| agreed.get(field).is_some() && theirs.get(field).is_none() && !filled.contains(field);
    out.retain(|field, _| !removed(field));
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

/// `theirs` with what `ours` changed since `agreed`; `None` unless all three are records. A field
/// `theirs` lacks was removed by another device, or is one of the `filled`: the host never had it
/// and the loader gave it a value, which every write carries.
fn merge(agreed: &Value, theirs: &Value, ours: &Value, filled: &BTreeSet<String>) -> Option<Value> {
    if ours.is_array() {
        return merge_configs(agreed, theirs, ours);
    }
    let (agreed, theirs, ours) = (agreed.as_object()?, theirs.as_object()?, ours.as_object()?);
    let mut out = theirs.clone();
    out.retain(|field, _| ours.contains_key(field) || !agreed.contains_key(field));
    for (field, value) in ours.iter().filter(|(field, value)| agreed.get(*field) != Some(*value) || (filled.contains(*field) && !theirs.contains_key(*field))) {
        out.insert(field.clone(), value.clone());
    }
    Some(Value::Object(out))
}

/// The id of an agent config.
fn config_id(config: &Value) -> Option<&str> {
    config.get("id")?.as_str()
}

/// The list `theirs` with the agent configs that `ours` added, changed or removed since
/// `agreed`; `None` when `ours` isn't a list of configs.
fn merge_configs(agreed: &Value, theirs: &Value, ours: &Value) -> Option<Value> {
    fn find<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
        list.iter().find(|config| config_id(config) == Some(id))
    }
    let (agreed, theirs, ours) = (agreed.as_array()?, theirs.as_array()?, ours.as_array()?);
    if !agreed.iter().chain(ours).all(|config| config_id(config).is_some()) {
        return None;
    }
    let changed = |config: &&Value| config_id(config).is_some_and(|id| find(agreed, id) != Some(*config));
    let mut out = Vec::new();
    for config in theirs {
        let Some(id) = config_id(config) else {
            out.push(config.clone());
            continue;
        };
        match find(ours, id) {
            Some(own) => out.push(if changed(&own) { own } else { config }.clone()),
            None if find(agreed, id).is_some() => {}
            None => out.push(config.clone()),
        }
    }
    let new = |config: &&Value| config_id(config).is_some_and(|id| find(theirs, id).is_none());
    out.extend(ours.iter().filter(changed).filter(new).cloned());
    Some(Value::Array(out))
}

/// The ids of the agents that aren't the same in both lists.
fn differing(a: &Value, b: &Value) -> Vec<String> {
    let of = |list: &Value| -> Vec<Value> { list.as_array().cloned().unwrap_or_default() };
    let (a, b) = (of(a), of(b));
    let only = |a: &[Value], b: &[Value]| -> Vec<String> {
        a.iter().filter(|config| !b.contains(config)).filter_map(config_id).map(str::to_owned).collect()
    };
    [only(&a, &b), only(&b, &a)].concat()
}

/// Whether two lists hold the same agent configs, in any order.
fn same_configs(a: &Value, b: &Value) -> bool {
    let (Some(a), Some(b)) = (a.as_array(), b.as_array()) else { return false };
    a.len() == b.len() && a.iter().all(|config| b.contains(config))
}

impl State {
    /// A write of `shared` failed. When its reply was lost, the key is read before the next
    /// write: true. The key counts as being written until then.
    pub(crate) fn hold_lost_write(&mut self, shared: Shared, code: &str) -> bool {
        if code != CLOSED {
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
        let filled = sync.filled.get(&shared).cloned().unwrap_or_default();
        if !sync.lost_writes.remove(&shared) {
            // The values on their way take what another device changed, so the screen (and the
            // time limits it sends to the host) and the next write don't go back on it.
            if let (Some(agreed), Some(read), Some(sent)) = (sync.agreed.get(&shared), read, sync.writing.get_mut(&shared))
                && let Some(merged) = merge(agreed, read, sent, &filled)
            {
                // The waiting value counts from the one sent: it may take a field back.
                if let Some(waiting) = sync.queued.get_mut(&shared)
                    && let Some(over) = merge(sent, &merged, waiting, &filled)
                {
                    *waiting = over;
                }
                *sent = merged;
                // An agent of another device is now in both lists: only what is still different
                // is this client's change.
                if read.is_array() {
                    let read = read.clone();
                    sync.agreed.insert(shared, read);
                }
            }
            return sync.queued.get(&shared).or_else(|| sync.writing.get(&shared)).cloned();
        }
        let sent = sync.writing.remove(&shared)?;
        let landed = read == Some(&sent);
        let queued = sync.queued.remove(&shared);
        let agents_sent = if shared == Shared::AcpAgents { sync.agents_sent.take() } else { None };
        // First what the lost write changed, then what the user changed after it, which may
        // take a field back to the value it had before.
        // The list with this client's version of every agent, to tell whether one was given up.
        let mut own = None;
        let merged = sync.agreed.get(&shared).zip(read).and_then(|(agreed, read)| {
            let with_sent = if sent.is_array() {
                // What changed on the host stands over what was sent. `sent` and `agreed` can
                // hold what was read since; what counts is what went out, and over what.
                let (from, sent) = agents_sent.as_ref().map_or((agreed, &sent), |(from, sent)| (from, sent));
                let with_sent = merge_configs(from, sent, read)?;
                own = merge_configs(from, read, sent);
                with_sent
            } else {
                merge(agreed, read, &uncontested(agreed, read, &sent, &filled)?, &filled)?
            };
            queued.as_ref().map_or(Some(with_sent.clone()), |newest| merge(&sent, &with_sent, newest, &filled))
        });
        if let (Some(own), Some(merged)) = (own, &merged) {
            let own = queued.as_ref().map_or(Some(own.clone()), |newest| merge(&sent, &own, newest, &filled));
            sync.agents_superseded.extend(own.iter().flat_map(|own| differing(own, merged)));
        }
        let by_field = merged.is_some();
        let next = merged.or(queued).unwrap_or(sent);
        let held = read.is_some_and(|read| *read == next || same_configs(read, &next));
        if landed || by_field || held || read.is_none() {
            sync.revisions.insert(shared, revision);
            if let Some(read) = read {
                let mut now = read.clone();
                if let (Value::Object(now), Some(Value::Object(agreed))) = (&mut now, sync.agreed.get(&shared)) {
                    for (field, value) in agreed.iter().filter(|(field, _)| filled.contains(*field)) {
                        now.entry(field.clone()).or_insert_with(|| value.clone());
                    }
                }
                sync.agreed.insert(shared, now);
            }
        }
        if !held {
            self.write_shared(shared, next.clone());
            return Some(next);
        }
        log::info!("[app] the host already holds {}", shared.host_key());
        if shared == Shared::AcpAgents {
            // No write goes out whose reply would end the save on these screens.
            self.agents_all_saved();
        }
        Some(next)
    }

    /// The host holds the agent list with every change made here, unless another device's
    /// version of an agent stood over one: then that is said instead.
    pub(crate) fn agents_all_saved(&mut self) {
        let own = self.session.composer.selector.setup_save.as_ref().map(|save| save.config_id.clone());
        let result = self.agent_kept_here(own.as_deref());
        self.selector_agents_saved(result);
        self.agents_saved(Ok(()));
    }

    /// Whether the host has this client's version of the agent `id`.
    pub(crate) fn agent_kept_here(&self, id: Option<&str>) -> Result<(), String> {
        if id.is_none_or(|id| !self.session.sync.agents_superseded.contains(id)) {
            return Ok(());
        }
        log::warn!("[app] another device's version of an agent stood over a lost save");
        Err("Another device changed this agent at the same time. Its version was kept.".to_owned())
    }

    /// A read of `shared` failed: true when it was asked after a lost write, whose value stays
    /// on screen and is kept. A dropped link asks again now, any other failure with the next change
    /// or the next link. Sent without the read, the host could drop it without a word.
    pub(crate) fn lost_write_unread(&mut self, shared: Shared, code: &str) -> bool {
        if !self.session.sync.lost_writes.contains(&shared) {
            return false;
        }
        if code == CLOSED {
            self.reread_lost_writes();
            return true;
        }
        if shared == Shared::AcpAgents {
            // Its screens wait for the save: they take the list back and show the error.
            let sync = &mut self.session.sync;
            sync.lost_writes.remove(&shared);
            sync.writing.remove(&shared);
            sync.queued.remove(&shared);
            let error = format!("The saved agents could not be read ({code})");
            self.selector_agents_saved(Err(error.clone()));
            self.agents_saved(Err(error));
        } else if shared != Shared::AcpAuthMethods {
            self.toast_error(
                "Failed to save the setting",
                &format!("The saved value could not be read ({code}). The change is kept and saved with the next one."),
            );
        }
        true
    }

    /// The host answered a write of `shared` with `merged`, when it kept another device's
    /// fields. Returns the value that waited, which was made before that: it takes those fields
    /// unless the user changed them since, and the screen shows them. `held` is what the host
    /// holds now: a list can lack an agent that was read while the write was out.
    pub(crate) fn waiting_after_write(&mut self, shared: Shared, merged: Option<Value>, held: Option<Value>) -> Option<Value> {
        let sync = &mut self.session.sync;
        let sent = sync.writing.remove(&shared);
        let waiting = sync.queued.remove(&shared);
        if let (Shared::AcpAgents, Some(theirs), Some(sent)) = (shared, &held, &sent) {
            let ours = waiting.as_ref().unwrap_or(sent);
            // A host that kept its own list took nothing of the one that was sent.
            let base = if merged.is_some() { sync.agreed.get(&shared) } else { Some(sent) };
            let next = base.and_then(|base| merge_configs(base, theirs, ours));
            sync.agreed.insert(shared, theirs.clone());
            let next = next.or(waiting)?;
            if next == *theirs {
                return None;
            }
            log::info!("[app] writing what changed in the agent list over what the host holds");
            self.shared_changed(shared, next.clone());
            return Some(next);
        }
        if let Some(agreed) = merged.clone().or_else(|| sent.clone()) {
            sync.agreed.insert(shared, agreed);
            sync.filled.remove(&shared);
        }
        let waiting = waiting?;
        let Some(next) = sent.zip(merged).and_then(|(sent, merged)| merge(&sent, &merged, &waiting, &BTreeSet::new())) else {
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
        let Some(agreed) = agreed else { return };
        let had = |field: &String| read.is_some_and(|read| read.get(field).is_some());
        let filled = agreed.as_object().map(|agreed| agreed.keys().filter(|field| !had(field)).cloned().collect());
        self.session.sync.filled.insert(shared, filled.unwrap_or_default());
        self.session.sync.agreed.insert(shared, agreed);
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
