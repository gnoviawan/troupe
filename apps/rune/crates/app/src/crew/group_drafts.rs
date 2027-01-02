//! What is half written in a group: kept in this device's store under `crew/group-draft/<group>`,
//! by the rules of a chat's draft (`composer_drafts`), so it is there after a restart. The draft
//! in memory stays the source of truth.

use std::ops::Range;

use model::crew_routines::Status;
use model::crew_via::Reply;
use rune::TextEdit;
use serde_json::{json, Value};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::members::Call;
use super::reply::ToOne;
use super::rooms::{GroupRoom, RoomCall};
use super::take_back;
use crate::composer_drafts::{add_below, step, track, Step, READ_RETRY};
use crate::sync::{Pending, CLOSED};
use crate::State;

fn store_key(group: &str) -> String {
    format!("crew/group-draft/{group}")
}

/// The draft as the store holds it: its text, where the names in it are, the words that are offered
/// over it, the message that is being taken back, the one that it answers, whether it begins a new
/// topic, and what an AI wrote of it. Empty for no draft.
fn stored(room: &GroupRoom) -> String {
    let edit = &room.draft;
    if edit.text.is_empty() && !room.has_words() {
        return String::new();
    }
    let names: Vec<Value> = edit
        .pills()
        .map(|(at, id)| json!([at.start, at.end, id]))
        .collect();
    let mut draft = json!({"text": edit.text, "names": names});
    if let Some(back) = &room.back {
        draft["back"] = json!(back);
        if room.back_topic {
            draft["backTopic"] = json!(true);
        }
    }
    if let Some(taking) = &room.taking {
        draft["taking"] = json!([taking.id, taking.words, taking.files, taking.new_topic, taking.from_ai]);
    }
    if let Some(ToOne { member, quote }) = &room.reply {
        draft["reply"] = json!([quote.name, quote.words, member]);
    }
    if room.new_topic {
        draft["newTopic"] = json!(true);
    }
    if !room.from_ai.is_empty() {
        draft["fromAi"] = json!(room.from_ai);
    }
    draft.to_string()
}

/// Which message the draft answers.
fn read_reply(value: &Value) -> Option<ToOne> {
    let part = |n: usize| value.get("reply")?.get(n)?.as_str();
    Some(ToOne { quote: Reply::to(part(0)?, part(1)?)?, member: part(2)?.to_owned() })
}

fn read_stored(value: &Value) -> Option<(String, Vec<(Range<usize>, String)>)> {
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

/// The message that was being taken back. An older app did not save whether it had files or began a
/// topic.
fn read_taking(value: &Value) -> Option<take_back::Saved> {
    let taking = value.get("taking")?;
    let part = |n: usize| taking.get(n)?.as_str().map(str::to_owned);
    let is = |n: usize| taking.get(n).and_then(Value::as_bool).unwrap_or(false);
    Some(take_back::Saved { id: part(0)?, words: part(1)?, has_files: is(2), new_topic: is(3), from_ai: part(4) })
}

/// Put `text` in the field with each of `names` as a pill, and the caret at its end. A focused
/// field stays focused.
pub(super) fn fill(edit: &mut TextEdit, text: &str, names: &[(Range<usize>, String)]) {
    let focused = edit.focused;
    *edit = TextEdit::new("").rich();
    insert(edit, text, names);
    edit.focused = focused;
    let end = edit.text.len();
    edit.set_caret(end);
}

/// `sent` went out from this field. It leaves, with the space after it, and what was written since
/// stays with its names. A field that does not begin with it any more is left alone.
pub(super) fn take_out(edit: &mut TextEdit, sent: &str) {
    let Some(since) = edit.text.strip_prefix(sent).filter(|_| !sent.is_empty()) else {
        return;
    };
    let since = since.trim_start().to_owned();
    if since.is_empty() {
        edit.clear();
        return;
    }
    let gone = edit.text.len() - since.len();
    let names: Vec<(Range<usize>, String)> =
        edit.pills().filter(|(at, _)| at.end > gone).map(|(at, id)| (at, id.to_owned())).collect();
    if names.iter().any(|(at, _)| at.start < gone) {
        return;
    }
    let names: Vec<_> = names.into_iter().map(|(at, id)| (at.start - gone..at.end - gone, id)).collect();
    let (anchor, focus) = (edit.anchor.saturating_sub(gone), edit.focus.saturating_sub(gone));
    fill(edit, &since, &names);
    edit.set_selection(anchor, focus);
}

/// Put `text` with its names on a line of its own under what is written.
pub(super) fn append(edit: &mut TextEdit, text: &str, names: &[(Range<usize>, String)]) {
    let end = edit.text.len();
    edit.set_caret(end);
    edit.undo_group(|edit| {
        edit.insert("\n");
        insert(edit, text, names);
    });
}

/// Write `text` at the end, where the caret is.
fn insert(edit: &mut TextEdit, text: &str, names: &[(Range<usize>, String)]) {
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
}

impl GroupRoom {
    /// Something is written here that did not go out.
    pub(super) fn has_words(&self) -> bool {
        !self.draft.text.trim().is_empty() || self.reply.is_some() || self.new_topic || self.back.is_some() || self.taking.is_some()
    }

    /// What the store has for the field is known, so the field can be written over.
    pub(super) fn draft_is_read(&self) -> bool {
        self.saved.key.is_some() && !self.saved.reading && !self.saved.unread
    }

    pub(super) fn draft_is_saved(&self) -> bool {
        !self.saved.in_flight && self.saved.stored.as_deref() == Some(stored(self).as_str())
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
        self.relink_take_back();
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
        let text = stored(room);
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
        self.group_draft_write(id, text);
        due
    }

    /// Write each changed draft now rather than after its pause (the app is quitting). One whose
    /// saved copy is not read yet goes right after that.
    pub(crate) fn flush_group_drafts(&mut self) {
        let now = self.now;
        for room in self.crew_ui.rooms.groups.values_mut() {
            let text = stored(room);
            if room.saved.stored.as_deref() != Some(text.as_str()) {
                room.saved.waiting = Some((text, now));
            }
        }
        self.group_drafts_tick();
    }

    /// Save what is here without the pause, before the host is asked for something that ends it
    /// elsewhere.
    pub(super) fn group_draft_save_now(&mut self, id: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        // Nothing goes over a draft that is not read. It is saved right after.
        if !room.draft_is_read() {
            return;
        }
        let text = stored(room);
        room.saved.waiting = None;
        room.saved.stored = Some(text.clone());
        self.group_draft_write(id, Some(text));
    }

    /// Write the draft of a group, or delete it when there is none.
    fn group_draft_write(&mut self, id: &str, text: Option<String>) {
        self.crew_ui.rooms.group_mut(id).saved.in_flight = true;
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
    }

    /// The saved draft came back, and the words that waited for it go under it.
    pub(super) fn group_draft_read(
        &mut self,
        id: &str,
        seq: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        let closed = matches!(&result, Err(e) if e.code == CLOSED);
        self.group_draft_fill(id, seq, result);
        self.ask_held_take_back(id, closed);
        let room = self.crew_ui.rooms.groups.get_mut(id);
        let Some(room) = room.filter(|room| room.draft_is_read()) else {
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
        let value: Value = serde_json::from_str(&value).unwrap_or_default();
        if let Some(saved) = value.get("back").and_then(Value::as_str) {
            // What came back since goes under it.
            if let Some(since) = room.back.replace(saved.to_owned()) {
                room.offer(&since, false);
            }
            room.back_topic |= value.get("backTopic").and_then(Value::as_bool) == Some(true);
        }
        let from_ai = value.get("fromAi").and_then(Value::as_array).into_iter().flatten();
        room.from_ai.extend(from_ai.filter_map(Value::as_str).map(str::to_owned));
        if let Some(taking) = read_taking(&value) {
            self.take_back_missed(id, taking);
        }
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else {
            return;
        };
        if room.saved.touched || !room.draft.text.is_empty() {
            return;
        }
        room.reply = room.reply.take().or_else(|| read_reply(&value));
        room.new_topic |= value.get("newTopic").and_then(Value::as_bool) == Some(true);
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
        if room.draft_is_read() || !room.draft.text.is_empty() {
            add_below(&mut room.draft, words);
            self.group_draft_changed(id);
        } else {
            room.saved.hold(words);
        }
    }
}

#[cfg(test)]
#[path = "group_drafts_tests.rs"]
mod tests;
