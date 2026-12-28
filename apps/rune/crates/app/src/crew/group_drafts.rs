//! What is half written in a group: kept in this device's store under `crew/group-draft/<group>`,
//! by the rules of a chat's draft (`composer_drafts`), so it is there after a restart. The draft
//! in memory stays the source of truth.

use std::ops::Range;

use model::crew_mentions;
use model::crew_routines::Status;
use rune::TextEdit;
use serde_json::{json, Value};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::members::Call;
use super::rooms::{GroupRoom, RoomCall};
use crate::composer_drafts::{add_below, step, track, Step, READ_RETRY};
use crate::sync::Pending;
use crate::State;

fn store_key(group: &str) -> String {
    format!("crew/group-draft/{group}")
}

/// The draft as the store holds it: its text, and where the names in it are. Empty for no draft.
fn stored(edit: &TextEdit) -> String {
    if edit.text.is_empty() {
        return String::new();
    }
    let names: Vec<Value> = edit
        .pills()
        .map(|(at, id)| json!([at.start, at.end, id]))
        .collect();
    json!({"text": edit.text, "names": names}).to_string()
}

fn read_stored(value: &str) -> Option<(String, Vec<(Range<usize>, String)>)> {
    let value: Value = serde_json::from_str(value).ok()?;
    let text = value.get("text")?.as_str()?.to_owned();
    let names = value.get("names").and_then(Value::as_array);
    let name = |row: &Value| {
        let at = |n: usize| row.get(n)?.as_u64().and_then(|at| usize::try_from(at).ok());
        let range = at(0)?..at(1)?;
        text.get(range.clone()).filter(|name| !name.is_empty())?;
        Some((range, row.get(2)?.as_str()?.to_owned()))
    };
    let names = names.into_iter().flatten().filter_map(name).collect();
    Some((text, names))
}

/// Put `text` in the field with each of `names` as a pill, and the caret at its end. A focused
/// field stays focused.
pub(super) fn fill(edit: &mut TextEdit, text: &str, names: &[(Range<usize>, String)]) {
    let focused = edit.focused;
    *edit = TextEdit::new("").rich();
    let mut from = 0;
    for (at, id) in names {
        if at.start < from || at.end > text.len() {
            continue;
        }
        edit.insert(&text[from..at.start]);
        let end = edit.text.len();
        edit.replace_with_pill(end..end, id.clone(), &text[at.clone()]);
        from = at.end;
    }
    edit.insert(&text[from..]);
    edit.focused = focused;
    let end = edit.text.len();
    edit.set_caret(end);
}

impl GroupRoom {
    pub(super) fn draft_is_saved(&self) -> bool {
        !self.saved.in_flight && self.saved.stored.as_deref() == Some(stored(&self.draft).as_str())
    }

    /// The link was replaced: a read on the old one never answers, and a write may not have landed.
    pub(super) fn relink_draft(&mut self) {
        let saved = &mut self.saved;
        if std::mem::take(&mut saved.reading) {
            saved.unread = true;
            saved.retry_at = 0.0;
        }
        if std::mem::take(&mut saved.in_flight) {
            saved.stored = None;
        }
    }
}

impl State {
    /// Read the saved draft of each group whose conversation is here, once, then write its changes.
    /// Returns when the next one is due.
    pub(crate) fn group_drafts_tick(&mut self) -> Option<f64> {
        if self.session.status != client::link::Status::Live || !self.crew.loaded {
            return None;
        }
        let ready = |id: &&String| {
            self.crew_ui
                .rooms
                .group(id)
                .is_some_and(|room| room.status == Status::Ready)
        };
        let ids: Vec<String> = self
            .crew
            .groups
            .iter()
            .map(|group| &group.id)
            .filter(ready)
            .cloned()
            .collect();
        ids.iter()
            .filter_map(|id| self.group_draft_tick(id))
            .reduce(f64::min)
    }

    fn group_draft_tick(&mut self, id: &str) -> Option<f64> {
        let now = self.now;
        let room = self.crew_ui.rooms.groups.get_mut(id)?;
        let saved = &mut room.saved;
        if saved.reading {
            return None;
        }
        if saved.key.is_none() || saved.unread {
            if saved.unread && saved.retry_at > now {
                return Some(saved.retry_at);
            }
            let key = store_key(id);
            saved.key = Some(key.clone());
            saved.reading = true;
            saved.unread = false;
            saved.read_seq += 1;
            let call = RoomCall::DraftRead(id.to_owned(), saved.read_seq);
            let payload = json!({ "key": self.device_key(&key) });
            self.call(
                WsRequestType::StoreRead,
                payload,
                Pending::Crew(Call::Room(call, 0)),
            );
            return None;
        }
        let text = stored(&room.draft);
        if saved.in_flight {
            // The reply wakes the app; only a pause that still runs needs a wake of its own.
            track(saved, &text, now);
            return saved
                .waiting
                .as_ref()
                .map(|(_, due)| *due)
                .filter(|due| *due > now);
        }
        let action = step(saved, &text, now);
        let due = saved.waiting.as_ref().map(|(_, due)| *due);
        let text = match action {
            Step::Nothing => return due,
            Step::Write(text) => Some(text),
            Step::Delete => None,
        };
        saved.in_flight = true;
        let key = self.device_key(&store_key(id));
        let (kind, payload) = match text {
            Some(text) => {
                let value = model::persistence::stored(Value::from(text));
                (
                    WsRequestType::StoreWrite,
                    json!({ "key": key, "value": value }),
                )
            }
            None => (WsRequestType::StoreDelete, json!({ "key": key })),
        };
        log::debug!("[crew.rooms] the draft of group {id} goes to the store");
        self.call(
            kind,
            payload,
            Pending::Crew(Call::Room(RoomCall::DraftWritten(id.to_owned()), 0)),
        );
        due
    }

    /// The saved draft came back, and the words that waited for it go under it.
    pub(super) fn group_draft_read(
        &mut self,
        id: &str,
        seq: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        self.group_draft_fill(id, seq, result);
        let room = self.crew_ui.rooms.groups.get_mut(id);
        let Some(room) = room.filter(|room| !room.saved.reading && !room.saved.unread) else {
            return;
        };
        if let Some(words) = room.saved.add.take() {
            add_below(&mut room.draft, &words);
            self.group_draft_changed(id);
        }
    }

    /// The saved draft fills a field that is still empty and untouched.
    fn group_draft_fill(&mut self, id: &str, seq: u64, result: Result<Option<Value>, WsError>) {
        let now = self.now;
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else {
            return;
        };
        let saved = &mut room.saved;
        if !saved.reading || saved.read_seq != seq {
            return;
        }
        saved.reading = false;
        let Ok(reply) = result else {
            // Unknown is not empty: nothing is written over it before a read works.
            saved.unread = true;
            saved.retry_at = now + READ_RETRY;
            return;
        };
        let value = crate::sync::stored_value(reply).and_then(|v| v.as_str().map(str::to_owned));
        let value = value.unwrap_or_default();
        saved.stored = Some(value.clone());
        if saved.touched || !room.draft.text.is_empty() {
            return;
        }
        let Some((text, mut names)) = read_stored(&value) else {
            return;
        };
        // Somebody who left the group keeps their name in the text and is not asked.
        let group = self.crew.groups.iter().find(|group| group.id == id);
        names.retain(|(_, member)| group.is_some_and(|group| group.members.contains(member)));
        log::info!("[crew.rooms] the draft of group {id} is back");
        fill(&mut room.draft, &text, &names);
    }

    pub(super) fn group_draft_written(
        &mut self,
        id: &str,
        result: &Result<Option<Value>, WsError>,
    ) {
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else {
            return;
        };
        room.saved.in_flight = false;
        if result.is_err() {
            room.saved.stored = None;
        }
    }

    /// The group is deleted, and what was half written in it with it.
    pub(super) fn forget_group_draft(&mut self, id: &str) {
        let kept = self
            .crew_ui
            .rooms
            .group(id)
            .is_some_and(|room| room.saved.stored.as_deref() != Some(""));
        if kept {
            let payload = json!({ "key": self.device_key(&store_key(id)) });
            let call = RoomCall::DraftWritten(id.to_owned());
            self.call(
                WsRequestType::StoreDelete,
                payload,
                Pending::Crew(Call::Room(call, 0)),
            );
        }
    }

    /// Put `words` in the group's field, under what is typed or saved there.
    pub(super) fn group_words_add(&mut self, id: &str, words: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        let saved = &mut room.saved;
        let read = saved.key.is_some() && !saved.reading && !saved.unread;
        if read || !room.draft.text.is_empty() {
            add_below(&mut room.draft, words);
            self.group_draft_changed(id);
        } else {
            saved.hold(words);
        }
    }

    /// The host stopped the last message before anybody read it: its words are back in an empty
    /// field. The message stays in the conversation, because the host keeps it.
    pub(super) fn put_group_words_back(&mut self, id: &str, words: &str) {
        let Some(group) = self.shown_group(id) else {
            return;
        };
        let (text, names) = {
            let (text, names) = crew_mentions::shown(words, &self.group_people(&group));
            let names: Vec<_> = names
                .into_iter()
                .map(|(at, m)| (at, m.id.clone()))
                .collect();
            (text, names)
        };
        let room = self.crew_ui.rooms.group_mut(id);
        if room.draft.text.trim().is_empty() {
            fill(&mut room.draft, &text, &names);
            self.group_draft_changed(id);
        }
    }
}

#[cfg(test)]
#[path = "group_drafts_tests.rs"]
mod tests;
