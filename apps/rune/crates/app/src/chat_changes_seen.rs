//! What this device has seen of each chat's changed files (`stores/changes-seen-store.ts`,
//! `termul.changes-seen` in React's localStorage): a record kept per device on the host's
//! store under `changes-seen`, so the blue dot on a chat's Changes segment stays off for files
//! already looked at after a restart. At most [`MAX_SEEN_SESSIONS`] chats are kept; the one
//! seen longest ago drops first. A fingerprint lists every changed file's path, so the record
//! keeps a 64-bit digest of it: 200 chats of long paths would pass the host store's value limit.

use std::collections::BTreeMap;

use client::link::Status;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::sync::{CLOSED, Pending};

/// This device's key for the record (`CHANGES_SEEN_STORAGE_KEY`).
pub(crate) const SEEN_KEY: &str = "changes-seen";

/// `MAX_SEEN_SESSIONS`.
pub const MAX_SEEN_SESSIONS: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Read {
    #[default]
    Unasked,
    Asked,
    /// The read failed for a reason other than a lost link: the record may exist, so a mark
    /// must not be written over it. Asked again on the next link or the next new mark.
    Failed,
    /// Read, or not there: a mark may be written.
    Settled,
}

/// A stable 64-bit digest (FNV-1a) of a fingerprint, as 16 hex digits. A raw fingerprint
/// holds `:` (`path:added:removed:status`), so it never reads as a digest.
fn digest(fingerprint: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in fingerprint.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn is_digest(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The record: chat id to the fingerprint last looked at, and the chats oldest first.
#[derive(Debug, Default)]
pub struct Seen {
    map: BTreeMap<String, String>,
    order: Vec<String>,
    read: Read,
    /// The latest marks were not written yet, or the last write failed.
    dirty: bool,
}

impl Seen {
    /// The stored digest of the fingerprint last looked at in `session`.
    #[must_use]
    pub fn get(&self, session: &str) -> Option<&str> {
        self.map.get(session).map(String::as_str)
    }

    /// Whether `fingerprint` is what `session` showed when last looked at.
    #[must_use]
    pub fn is_seen(&self, session: &str, fingerprint: &str) -> bool {
        self.get(session) == Some(digest(fingerprint).as_str())
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// `markSeen`: moves `session` to the newest place and drops the oldest past the cap.
    /// False when nothing changed.
    pub fn mark(&mut self, session: &str, fingerprint: &str) -> bool {
        let fingerprint = digest(fingerprint);
        if self.get(session) == Some(fingerprint.as_str()) && self.order.last().map(String::as_str) == Some(session) {
            return false;
        }
        self.order.retain(|id| id != session);
        self.order.push(session.to_owned());
        self.map.insert(session.to_owned(), fingerprint);
        self.dirty = true;
        self.trim();
        true
    }

    fn trim(&mut self) {
        let extra = self.order.len().saturating_sub(MAX_SEEN_SESSIONS);
        for dropped in self.order.drain(..extra) {
            self.map.remove(&dropped);
        }
    }

    /// The stored record's `partialize`: `{ seen, order }`.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({ "seen": self.map, "order": self.order })
    }

    /// Folds a stored record in under what this run marked already: a chat marked here
    /// keeps its fresher fingerprint and place, the stored ones go before it. A record that
    /// is not `{ seen, order }` of text is ignored; a fingerprint saved whole (older records)
    /// is digested as marks are; ids missing from `order` come after the
    /// ordered ones, by id.
    pub fn load(&mut self, stored: &Value) {
        let Some(seen) = stored.get("seen").and_then(Value::as_object) else { return };
        let mut order: Vec<String> = stored
            .get("order")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        order.retain(|id| seen.get(id).is_some_and(Value::is_string));
        let mut seen_ids: Vec<&String> = seen.keys().filter(|id| !order.contains(id)).collect();
        seen_ids.sort();
        order.extend(seen_ids.into_iter().filter(|id| seen[id.as_str()].is_string()).cloned());
        let mut merged = BTreeMap::new();
        let mut merged_order = Vec::new();
        for id in order {
            if !self.map.contains_key(&id) && !merged.contains_key(&id) {
                let stored = seen[id.as_str()].as_str().unwrap_or_default();
                merged.insert(id.clone(), if is_digest(stored) { stored.to_owned() } else { digest(stored) });
                merged_order.push(id);
            }
        }
        merged_order.append(&mut self.order);
        merged.append(&mut self.map);
        self.map = merged;
        self.order = merged_order;
        self.trim();
    }
}

impl State {
    /// Asks for the saved record once, while the link is up.
    pub(crate) fn read_changes_seen(&mut self) {
        // Only on a live link: a read queued while the host is offline is dropped with the old
        // host on reconnect and would leave the record `Asked` for the rest of the run.
        if self.session.status != Status::Live || self.session.chat.changes.seen.read != Read::Unasked {
            return;
        }
        self.session.chat.changes.seen.read = Read::Asked;
        let key = self.device_key(SEEN_KEY);
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadChangesSeen);
    }

    pub(crate) fn changes_seen_loaded(&mut self, saved: Option<Value>) {
        let seen = &mut self.session.chat.changes.seen;
        if seen.read != Read::Asked {
            return;
        }
        seen.read = Read::Settled;
        if let Some(value) = &saved {
            seen.load(value);
        }
        log::info!("[changes-seen] {} chats read", seen.len());
        // Marks made before the read landed are written over what it held.
        if seen.dirty {
            self.write_changes_seen();
        }
    }

    /// A lost read is asked again on the next link. Any other failure keeps writes blocked, as
    /// the record may be there unread: the read is asked again on the next link or the next
    /// mark that changes something, not on every frame.
    pub(crate) fn changes_seen_unread(&mut self, code: &str) {
        log::warn!("[changes-seen] reading the record failed: {code}");
        let seen = &mut self.session.chat.changes.seen;
        if seen.read == Read::Asked {
            seen.read = if code == CLOSED { Read::Unasked } else { Read::Failed };
        }
    }

    /// A write that failed leaves the record unsaved; it goes again on the next link or the
    /// next mark that changes something.
    pub(crate) fn changes_seen_written(&mut self, failure: Option<&str>) {
        if let Some(code) = failure {
            log::warn!("[changes-seen] saving the record failed: {code}");
            self.session.chat.changes.seen.dirty = true;
        }
    }

    /// A new link: a failed read is asked again, and marks not saved yet are written.
    pub(crate) fn changes_seen_reconnected(&mut self) {
        let seen = &mut self.session.chat.changes.seen;
        match seen.read {
            Read::Failed => seen.read = Read::Unasked,
            Read::Settled if seen.dirty => self.write_changes_seen(),
            _ => {}
        }
    }

    /// `markSeen` for `session`: kept in memory at once, written once the saved record has
    /// been read (a write before would replace it).
    pub(crate) fn mark_seen_files(&mut self, session: &str, fingerprint: &str) {
        if !self.session.chat.changes.seen.mark(session, fingerprint) {
            return;
        }
        let seen = &mut self.session.chat.changes.seen;
        if seen.read == Read::Failed {
            seen.read = Read::Unasked;
            self.read_changes_seen();
        } else if seen.read == Read::Settled {
            self.write_changes_seen();
        }
    }

    fn write_changes_seen(&mut self) {
        self.session.chat.changes.seen.dirty = false;
        let value = self.session.chat.changes.seen.to_value();
        self.write(SEEN_KEY, value, Pending::Write(SEEN_KEY.to_owned()));
    }
}
