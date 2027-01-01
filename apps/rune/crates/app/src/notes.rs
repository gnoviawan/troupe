//! Thread notes: the per-chat device record (`thread-notes/<session>`) in the same envelope
//! the React client writes, plus the note editor's transient state. The pure record rules are
//! `model::notes`; this module owns reads, writes, deletion undo and source jumps.
//!
//! A record belongs to one session. An agent switch goes on in a new session, so a chat shows
//! the records of its whole conversation: a new note goes into the shown chat's record, and a
//! change of an older note into the record that note is in.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::log_ids::{redact_in, redact_session_id};
use model::notes::{self, NoteColor, NoteKind, ThreadNote};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::overlay::ToastKind;

use crate::State;
use crate::sync::Pending;

pub const UNDO_SECONDS: f64 = 5.0;

/// How often one save is tried while other windows keep saving first.
const MAX_TRIES: usize = 4;

#[derive(Default)]
pub struct NotesUi {
    /// Notes by chat, in panel order (newest on top unless the user reordered them in React).
    pub by_chat: BTreeMap<String, Vec<ThreadNote>>,
    read: BTreeSet<String>,
    reading: BTreeSet<String>,
    unreadable: BTreeSet<String>,
    /// The note ids of the write on the wire, by chat: one at a time, each over the last one's revision.
    writing: BTreeMap<String, BTreeSet<String>>,
    /// Chats changed since the write on the wire.
    changed: BTreeSet<String>,
    /// The revision each record had when it was last read or written here.
    revisions: BTreeMap<String, u64>,
    /// Chats whose record another window changed before this one's save arrived, and how often in a row.
    behind: BTreeMap<String, usize>,
    /// The note ids each record held when it was last read or written here.
    stored: BTreeMap<String, BTreeSet<String>>,
    /// Chats with a change that waits for their record to be read again.
    unsaved: BTreeSet<String>,
    members: RefCell<Members>,
    /// The chat `notes_tick` last saw open: opening another one retries a failed read.
    opened: Option<String>,
    /// The quick-add draft by chat.
    pub drafts: BTreeMap<String, TextEdit>,
    /// The note open for editing, and edit fields by note id.
    pub editing: Option<String>,
    pub edits: BTreeMap<String, TextEdit>,
    /// Deleted notes while their Undo toast is live: toast id to chat, note and position.
    pub deleted: BTreeMap<u64, (String, ThreadNote, usize)>,
    /// A jump paging older history: chat, pages tried and note id.
    pub jump: Option<(String, usize, String)>,
    /// A target whose page just loaded; `poll` centres it and starts its flash.
    pub jump_ready: Option<(String, String, NoteColor)>,
    /// The flashed message and its note colour until `flash_until`.
    pub flash: Option<(String, NoteColor)>,
    pub flash_until: f64,
    /// The live "Saved to Notes" toast: saving again restarts it instead of stacking.
    pub saved_toast: Option<u64>,
}

/// The conversation of each chat asked for, kept until the chat lists or the live switches move.
#[derive(Default)]
struct Members {
    from: (u64, u64, Vec<(String, String)>),
    of: BTreeMap<String, Vec<String>>,
}

impl NotesUi {
    /// Whether `chat`'s record is read again to save a change.
    pub(crate) fn is_saving_after_read(&self, chat: &str) -> bool {
        self.unsaved.contains(chat)
    }

    pub fn draft_mut(&mut self, chat: &str) -> &mut TextEdit {
        self.drafts.entry(chat.to_owned()).or_insert_with(|| TextEdit::new(""))
    }

    pub fn edit_mut(&mut self, note: &ThreadNote) -> &mut TextEdit {
        self.edits.entry(note.id.clone()).or_insert_with(|| TextEdit::new(&note.comment))
    }

    pub fn is_unreadable(&self, chat: &str) -> bool {
        self.unreadable.contains(chat)
    }

    fn is_loading(&self, chat: &str) -> bool {
        self.reading.contains(chat) && !self.by_chat.contains_key(chat)
    }
}

impl State {
    /// The sessions of `chat`'s conversation, oldest first; an agent switch adds one.
    fn note_members(&self, chat: &str) -> Vec<String> {
        let acp = &self.session.chat.acp;
        let links = acp.live_switches().map(|(target, source)| (target.to_owned(), source.to_owned())).collect();
        let from = (acp.session_index.rev(), self.rail.listed.rev(), links);
        let mut known = self.session.chat.notes.members.borrow_mut();
        if known.from != from {
            *known = Members { from, of: BTreeMap::new() };
        }
        known.of.entry(chat.to_owned()).or_insert_with(|| acp.conversation_member_ids(chat, &self.rail.listed)).clone()
    }

    /// The notes `chat` shows, top first: its own, then those of the other sessions of its
    /// conversation, the newest session first.
    pub(crate) fn notes_of(&self, chat: &str) -> Cow<'_, [ThreadNote]> {
        let members = self.note_members(chat);
        let mut others = members.iter().rev().filter(|id| *id != chat).map(|id| self.own_notes(id)).filter(|notes| !notes.is_empty()).peekable();
        if others.peek().is_none() {
            return Cow::Borrowed(self.own_notes(chat));
        }
        Cow::Owned(std::iter::once(self.own_notes(chat)).chain(others).flatten().cloned().collect())
    }

    /// The notes in `chat`'s own record.
    pub(crate) fn own_notes(&self, chat: &str) -> &[ThreadNote] {
        self.session.chat.notes.by_chat.get(chat).map_or(&[], Vec::as_slice)
    }

    /// The chat of `chat`'s conversation whose record has the note.
    fn note_owner(&self, chat: &str, note_id: &str) -> String {
        let holds = |id: &String| notes::find_note(self.own_notes(id), note_id).is_some();
        self.note_members(chat).into_iter().find(holds).unwrap_or_else(|| chat.to_owned())
    }

    /// Whether no notes of `chat` can be shown because a record could not be read.
    pub(crate) fn notes_unreadable(&self, chat: &str) -> bool {
        let notes = &self.session.chat.notes;
        notes.is_unreadable(chat) || self.notes_of(chat).is_empty() && self.note_members(chat).iter().any(|id| notes.is_unreadable(id))
    }

    /// Whether `chat` has no notes to show yet because a record is still being read.
    pub(crate) fn notes_loading(&self, chat: &str) -> bool {
        let notes = &self.session.chat.notes;
        notes.is_loading(chat) || self.notes_of(chat).is_empty() && self.note_members(chat).iter().any(|id| notes.is_loading(id))
    }

    /// Whether a send or retry naming note pills can resolve them: the chat's note record
    /// has been read (or cannot be). Until then it starts the read, says so and returns false,
    /// so a pill is never dropped as "deleted" just because its record is still loading.
    ///
    /// A record whose read failed sends as React does: `findThreadNote` finds no note, so
    /// `pruneNoteTokens` drops the pill (`use-chat-composer.ts` buildPromptParts). The read is
    /// retried (as React's next `hydrateThreadNotes` does) so a later send can resolve it.
    pub(crate) fn notes_ready_for(&mut self, chat: &str, token_text: &str) -> bool {
        if !token_text.contains(ui::composer::doc::NOTE_START) {
            return true;
        }
        let mut waits = false;
        for id in self.note_members(chat) {
            if self.session.chat.notes.unreadable.contains(&id) {
                log::warn!("[notes] send with note pills while a note record is unreadable");
                self.retry_notes(&id);
            } else if !self.session.chat.notes.read.contains(&id) {
                self.ensure_notes(&id);
                waits = true;
            }
        }
        if !waits {
            return true;
        }
        log::info!("[notes] send waits for the note record");
        self.toasts.push(self.now, ToastKind::Message, "Notes are still loading", Some("Try again in a moment"));
        false
    }

    /// `hydrateThreadNotes` after a failure: forget the failed read and read again.
    pub(crate) fn retry_notes(&mut self, chat: &str) {
        if self.session.chat.notes.unreadable.remove(chat) {
            log::info!("[notes] retrying an unreadable note record");
        }
        self.ensure_notes(chat);
    }

    pub(crate) fn ensure_notes(&mut self, chat: &str) {
        if self.session.status != client::link::Status::Live
            || self.session.chat.notes.read.contains(chat)
            || self.session.chat.notes.reading.contains(chat)
            || self.session.chat.notes.unreadable.contains(chat)
        {
            return;
        }
        self.read_notes(chat);
    }

    fn read_notes(&mut self, chat: &str) {
        self.session.chat.notes.reading.insert(chat.to_owned());
        let key = self.device_key(&format!("thread-notes/{chat}"));
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadNotes(chat.to_owned()));
    }

    pub(crate) fn notes_tick(&mut self) {
        // A lost link took the read with it.
        for chat in self.session.chat.notes.unsaved.clone() {
            self.save_after_read(&chat);
        }
        let active = self.notes_chat();
        if active != self.session.chat.notes.opened {
            self.session.chat.notes.opened = active.clone();
            // `useThreadNotes` re-runs `hydrateThreadNotes` when a chat opens: a failed read
            // is tried again then, not latched for the session.
            for id in active.as_deref().map(|chat| self.note_members(chat)).unwrap_or_default() {
                self.retry_notes(&id);
            }
        }
        if let Some(chat) = active {
            let members = self.note_members(&chat);
            for id in &members {
                self.ensure_notes(id);
            }
            // `useNoteSources`: re-anchor an excerpt when its exact text shows under another
            // message id (a compacted or resent source), but never prove absence from a window.
            let messages = self.session.chat.acp.messages.get(&chat).map_or(&[][..], Vec::as_slice);
            let complete = self.session.chat.acp.history_complete(&chat);
            let reanchors: Vec<(String, String)> = self
                .own_notes(&chat)
                .iter()
                .filter_map(|note| match notes::resolve_source(note, messages, complete, &chat) {
                    notes::NoteSource::Live { message_id } if note.source_message_id.as_deref() != Some(&message_id) => {
                        Some((note.id.clone(), message_id))
                    }
                    _ => None,
                })
                .collect();
            for (note_id, message_id) in reanchors {
                self.set_note_source(&chat, &note_id, |note| note.source_message_id = Some(message_id));
            }
            // `pruneNoteTokens`: once a chat's record is read, pills of notes deleted since the
            // draft was written leave its composer (with their labels, not just on the wire).
            if members.iter().all(|id| self.session.chat.notes.read.contains(id)) {
                let host = crate::composer::Host::Chat(chat.clone());
                let live: BTreeSet<String> = self.notes_of(&chat).iter().map(|n| n.id.clone()).collect();
                if let Some(draft) = self.session.composer.drafts.get_mut(&host) {
                    ui::composer::field::remove_pills(&mut draft.edit, |pill| matches!(pill, ui::composer::Pill::Note { note_id, .. } if !live.contains(note_id)));
                }
            }
        }
    }

    pub(crate) fn notes_loaded(&mut self, chat: String, result: Result<Option<Value>, troupe_protocol::ws::WsError>) {
        self.session.chat.notes.reading.remove(&chat);
        match result {
            Ok(reply) => {
                self.note_revision(&chat, reply.as_ref());
                let data = crate::sync::stored_value(reply).unwrap_or(Value::Null);
                let persisted = notes::sanitize_notes(&data, &chat);
                let live = self.own_notes(&chat).to_vec();
                let stored: BTreeSet<String> = persisted.iter().map(|n| n.id.clone()).collect();
                let first = self.session.chat.notes.read.insert(chat.clone());
                let merged = if first {
                    // Notes added before hydration stayed live; merge persisted notes under them.
                    let live_ids: BTreeSet<String> = live.iter().map(|n| n.id.clone()).collect();
                    [live.clone(), persisted.into_iter().filter(|n| !live_ids.contains(&n.id)).collect()].concat()
                } else {
                    // A record that is gone was not emptied by a user.
                    let known = self.session.chat.notes.stored.get(&chat).filter(|_| !data.is_null()).cloned().unwrap_or_default();
                    notes::merge_stored(&live, &persisted, &known)
                };
                let merged = notes::retain_newest(&merged, notes::MAX_NOTES_PER_CHAT);
                self.session.chat.notes.by_chat.insert(chat.clone(), merged);
                self.session.chat.notes.stored.insert(chat.clone(), stored);
                if self.session.chat.notes.unsaved.remove(&chat) || first && !live.is_empty() {
                    self.put_notes(&chat);
                }
            }
            Err(e) => {
                if e.code == crate::sync::CLOSED {
                    return;
                }
                if self.session.chat.notes.unsaved.remove(&chat) {
                    log::warn!("[notes] reading {chat} to save a change failed: {}: {}", e.code, redact_in(&e.message, &chat), chat = redact_session_id(&chat));
                    self.toast_error("Failed to save notes", &e.message);
                    return;
                }
                log::warn!("[notes] reading {chat} failed: {}: {}", e.code, redact_in(&e.message, &chat), chat = redact_session_id(&chat));
                self.session.chat.notes.unreadable.insert(chat.clone());
            }
        }
    }

    fn write_notes(&mut self, chat: &str) {
        if self.session.chat.notes.unreadable.contains(chat) || !self.session.chat.notes.read.contains(chat) {
            return;
        }
        if self.session.chat.notes.writing.contains_key(chat) {
            self.session.chat.notes.changed.insert(chat.to_owned());
            return;
        }
        // Another window may still show an ended chat and add to its record.
        let ended = self.note_members(chat).last().is_some_and(|newest| newest != chat);
        if ended || self.session.chat.notes.behind.contains_key(chat) {
            self.session.chat.notes.unsaved.insert(chat.to_owned());
            return self.save_after_read(chat);
        }
        self.put_notes(chat);
    }

    /// Reads the chat's record again; its waiting change is saved over what the read finds.
    fn save_after_read(&mut self, chat: &str) {
        if self.session.status == client::link::Status::Live && !self.session.chat.notes.reading.contains(chat) {
            self.read_notes(chat);
        }
    }

    fn put_notes(&mut self, chat: &str) {
        let Some(notes) = self.session.chat.notes.by_chat.get(chat).cloned() else { return };
        let ids = notes.iter().map(|n| n.id.clone()).collect();
        let value = model::persistence::stored(json!({ "version": 1, "notes": notes }));
        self.session.chat.notes.writing.insert(chat.to_owned(), ids);
        self.session.chat.notes.changed.remove(chat);
        // The host refuses the write when the record changed since. An older host writes it anyway.
        let base = self.session.chat.notes.revisions.get(chat);
        let payload = json!({ "key": self.device_key(&format!("thread-notes/{chat}")), "value": value, "baseRevision": base });
        self.call(WsRequestType::StoreWrite, payload, Pending::WriteNotes(chat.to_owned()));
    }

    fn note_revision(&mut self, chat: &str, reply: Option<&Value>) {
        let revision = reply.and_then(|reply| reply.get("revision")).and_then(Value::as_u64).unwrap_or(0);
        self.session.chat.notes.revisions.insert(chat.to_owned(), revision);
    }

    pub(crate) fn notes_written(&mut self, chat: String, result: Result<Option<Value>, troupe_protocol::ws::WsError>) {
        let ids = self.session.chat.notes.writing.remove(&chat);
        match result {
            Ok(reply) => {
                self.note_revision(&chat, reply.as_ref());
                self.session.chat.notes.stored.extend(ids.map(|ids| (chat.clone(), ids)));
                self.session.chat.notes.behind.remove(&chat);
            }
            Err(e) => {
                let conflict = e.code == crate::sidebar_sync::CAS_FAILED;
                if conflict {
                    let tries = self.session.chat.notes.behind.entry(chat.clone()).or_default();
                    *tries += 1;
                    if *tries < MAX_TRIES {
                        log::info!("[notes] another window saved {chat} first; merging (try {tries})", chat = redact_session_id(&chat));
                        return self.write_notes(&chat);
                    }
                    *tries = 0;
                }
                log::warn!("[notes] writing {chat} failed: {}: {}", e.code, redact_in(&e.message, &chat), chat = redact_session_id(&chat));
                self.toast_error("Failed to save notes", &e.message);
            }
        }
        if self.session.chat.notes.changed.remove(&chat) {
            self.write_notes(&chat);
        }
    }

    /// Applies `mutate` and saves; false (with a toast) when the record could not be read and
    /// must not be overwritten, so callers keep the user's input.
    fn mutate_notes(&mut self, chat: &str, mutate: impl FnOnce(&mut Vec<ThreadNote>)) -> bool {
        if self.session.chat.notes.unreadable.contains(chat) {
            self.toast_error("Notes unavailable", "This note record could not be read, so Rune will not overwrite it.");
            // React's `update` calls `hydrateThreadNotes`, which reads again after a failure.
            self.retry_notes(chat);
            return false;
        }
        self.ensure_notes(chat);
        let mut notes = self.own_notes(chat).to_vec();
        mutate(&mut notes);
        let notes = notes::retain_newest(&notes, notes::MAX_NOTES_PER_CHAT);
        self.session.chat.notes.by_chat.insert(chat.to_owned(), notes);
        self.write_notes(chat);
        true
    }

    /// What was found out about a note's source in `chat`. Only for a note of its own record: one
    /// from before an agent switch keeps the message id its own session has.
    fn set_note_source(&mut self, chat: &str, note_id: &str, set: impl FnOnce(&mut ThreadNote)) {
        if notes::find_note(self.own_notes(chat), note_id).is_none() {
            return;
        }
        self.mutate_notes(chat, |list| {
            if let Some(note) = list.iter_mut().find(|n| n.id == note_id) {
                set(note);
            }
        });
    }

    /// Quick-add's Enter: one freeform note, neutral, newest on top.
    pub(crate) fn submit_note(&mut self, chat: &str) {
        let text = self.session.chat.notes.draft_mut(chat).text.clone().replace("\r\n", "\n").replace('\r', "\n");
        if !notes::valid_comment(&text) {
            return;
        }
        let now = crate::ids::now_ms();
        let note = ThreadNote {
            id: crate::ids::uuid(),
            chat_id: chat.to_owned(),
            kind: NoteKind::Freeform,
            color: NoteColor::Neutral,
            comment: notes::clamp_text(&text, notes::MAX_COMMENT_CHARS),
            created_at: now,
            updated_at: now,
            ..ThreadNote::default()
        };
        log::info!("[notes] freeform note added");
        if self.mutate_notes(chat, |list| list.insert(0, note)) {
            self.session.chat.notes.drafts.entry(chat.to_owned()).or_default().clear();
        }
    }

    /// Saves the held transcript selection as an excerpt note (`Save to Notes`).
    /// True when there was a selection to take (a refused write included: its toast already
    /// says so), so the shortcut is consumed.
    pub(crate) fn save_selection_note(&mut self, tx: &mut rune::Tx) -> bool {
        self.save_selection_note_at(0, tx) != Saved::Nothing
    }

    /// Select mode's Save to Notes: true only when the note was written, so a refused write
    /// keeps the mode open for another try.
    pub(crate) fn save_selection_note_written(&mut self, tx: &mut rune::Tx) -> bool {
        self.save_selection_note_at(0, tx) == Saved::Written
    }

    /// [`Self::save_selection_note`] at `index` among the chat's notes: where a drag onto the
    /// Notes panel dropped it (`addExcerptNote(…, index)`).
    pub(crate) fn save_selection_note_at(&mut self, index: usize, tx: &mut rune::Tx) -> Saved {
        self.reread_held(tx);
        let Some(held) = self.session.chat.selection.held.clone() else { return Saved::Nothing };
        if !self.keeps_notes(&held.session) {
            return Saved::Nothing;
        }
        if !self.selection_visible(&held) {
            self.session.chat.selection.drop_held();
            return Saved::Nothing;
        }
        let is_code = held.context.language.is_some();
        if !self.insert_excerpt_note(&held.session, &held.context.text, is_code, held.source.as_ref(), index) {
            return Saved::Refused;
        }
        self.session.chat.selection.drop_held();
        self.session.chat.selection.hover = false;
        tx.clear_text_selection();
        // The Notes panel follows the active pane's chat, so the saved chat's pane becomes the
        // active one and the panel shows the new note.
        self.focus_chat_pane(&held.session);
        if !self.layout.record.side_panel_visible {
            tx.motion_curve(ui::motion::panel_layout(self.tokens(), true));
        }
        self.confirm_note_saved(&held.session);
        Saved::Written
    }

    /// The actions sheet's Save to Notes: the whole message as an excerpt (`messageExcerpt`).
    pub(crate) fn save_message_note(&mut self, session: &str, text: &str, is_code: bool, source: Option<&ui::chat::SelectionSource>) {
        if text.trim().is_empty() {
            self.toasts.push(self.now, ToastKind::Error, "Could not save this message to Notes.", None);
            return;
        }
        log::info!("[notes] message saved from its actions sheet");
        if self.insert_excerpt_note(session, text, is_code, source, 0) {
            self.confirm_note_saved(session);
        }
    }

    /// One excerpt note at `index` (clamped) in `session`'s notes; false when the record
    /// refused the write.
    fn insert_excerpt_note(&mut self, session: &str, excerpt: &str, is_code: bool, source: Option<&ui::chat::SelectionSource>, index: usize) -> bool {
        let now = crate::ids::now_ms();
        let note = ThreadNote {
            id: crate::ids::uuid(),
            chat_id: session.to_owned(),
            kind: NoteKind::Excerpt,
            color: notes::next_excerpt_color(self.own_notes(session)),
            excerpt: Some(notes::clamp_text(&excerpt.replace("\r\n", "\n").replace('\r', "\n"), notes::MAX_EXCERPT_CHARS)),
            is_code,
            comment: String::new(),
            created_at: now,
            updated_at: now,
            source_message_id: source.map(|s| s.message_id.clone()),
            source_role: source.map(|s| s.sender.clone()),
            source_author: source.map(|s| s.label.clone()),
            ..ThreadNote::default()
        };
        log::info!("[notes] excerpt note added ({} chars)", note.excerpt.as_deref().unwrap_or("").chars().count());
        self.mutate_notes(session, |list| {
            let at = index.min(list.len());
            list.insert(at, note);
        })
    }

    /// `useSaveExcerptNote`: show the chat's Notes panel, or confirm with a toast on the
    /// phone shell, which has no panel. The quick chat view opens its own Notes panel; a chat
    /// of no project shown elsewhere (its own window) confirms with the toast too.
    fn confirm_note_saved(&mut self, session: &str) {
        let phone = self.session.chat.selection.phone.get();
        let panel = if self.quick_notes_chat(session) { Some(self.notes_panel_key()) } else { self.notes_project(session) };
        let Some(project) = panel.filter(|_| !phone) else {
            if let Some(old) = self.session.chat.notes.saved_toast.take() {
                self.toasts.dismiss(old);
            }
            let toast = self.toasts.push(self.now, ToastKind::Message, "Saved to Notes", None);
            self.toasts.lasts(toast, 4.0, self.now);
            self.session.chat.notes.saved_toast = Some(toast);
            return;
        };
        self.open_notes_panel(project);
    }

    /// Flips the checklist item on `line` of a note's body (`toggleChecklistLine`).
    pub(crate) fn note_toggle_item(&mut self, chat: &str, note_id: &str, line: usize) {
        let now = crate::ids::now_ms();
        self.mutate_notes(&self.note_owner(chat, note_id), |list| {
            if let Some(note) = list.iter_mut().find(|n| n.id == note_id) {
                let next = model::note_markdown::toggle_checklist_line(&note.comment, line);
                if next != note.comment {
                    note.comment = next;
                    note.updated_at = now;
                }
            }
        });
        log::debug!("[notes] checklist item toggled");
    }

    pub(crate) fn note_start_edit(&mut self, note_id: &str) {
        self.session.chat.notes.editing = Some(note_id.to_owned());
    }

    pub(crate) fn note_cancel_edit(&mut self, note_id: &str) {
        if self.session.chat.notes.editing.as_deref() == Some(note_id) {
            self.session.chat.notes.editing = None;
        }
        self.session.chat.notes.edits.remove(note_id);
    }

    pub(crate) fn note_save_edit(&mut self, chat: &str, note_id: &str) {
        let Some(edit) = self.session.chat.notes.edits.get(note_id) else { return };
        let text = edit.text.clone().replace("\r\n", "\n").replace('\r', "\n");
        let now = crate::ids::now_ms();
        let saved = self.mutate_notes(&self.note_owner(chat, note_id), |list| {
            if let Some(note) = list.iter_mut().find(|n| n.id == note_id) {
                note.comment = notes::clamp_text(&text, notes::MAX_COMMENT_CHARS);
                note.updated_at = now;
            }
        });
        if saved {
            self.note_cancel_edit(note_id);
        }
    }

    pub(crate) fn note_delete(&mut self, chat: &str, note_id: &str) {
        let chat = self.note_owner(chat, note_id);
        let Some((at, note)) = self.own_notes(&chat).iter().enumerate().find_map(|(i, n)| (n.id == note_id).then(|| (i, n.clone()))) else { return };
        log::info!("[notes] note deleted");
        if !self.mutate_notes(&chat, |list| list.retain(|n| n.id != note_id)) {
            return;
        }
        let toast = self.toasts.push(self.now, ToastKind::Message, "Note deleted", Some("Undo is available for a few seconds"));
        self.toasts.action(toast, "Undo");
        self.toasts.lasts(toast, UNDO_SECONDS, self.now);
        self.session.chat.notes.deleted.insert(toast, (chat, note, at));
    }

    pub(crate) fn run_note_undo(&mut self, toast: u64) {
        let Some((chat, note, at)) = self.session.chat.notes.deleted.remove(&toast) else { return };
        self.mutate_notes(&chat, |list| {
            if !list.iter().any(|n| n.id == note.id) {
                // At the cap, make room by the oldest other note, so retention keeps this one.
                if list.len() >= notes::MAX_NOTES_PER_CHAT
                    && let Some(oldest) = list.iter().enumerate().min_by(|a, b| a.1.created_at.total_cmp(&b.1.created_at)).map(|(i, _)| i)
                {
                    list.remove(oldest);
                }
                list.insert(at.min(list.len()), note);
            }
        });
        self.toasts.dismiss(toast);
    }

    /// Inserts a note mention pill into its chat's composer (`requestMention`).
    pub(crate) fn mention_note(&mut self, chat: &str, note_id: &str, tx: &mut rune::Tx) {
        let Some(note) = notes::find_note(&self.notes_of(chat), note_id).cloned() else { return };
        let pill = ui::composer::Pill::Note { title: notes::note_title(&note), note_id: note.id };
        let host = crate::composer::Host::Chat(chat.to_owned());
        if self.composer_locked(&host) {
            return log::info!("[notes] the composer is locked; the note was not added");
        }
        ui::composer::field::insert_pill_at_caret(&mut self.draft_mut(&host).edit, &pill);
        // A pill is an edit. Skip this and a history browse stays armed, so Undo
        // back to the recalled prompt brings the browse back (#2471).
        self.composer_changed(&host);
        tx.focus(format!("{}-field", host.key()), true);
    }

    /// Clicking a note well (`jumpToNote`): centre a loaded source now, else page older
    /// history in chunks of 100, up to 20 pages for one click.
    pub(crate) fn note_jump(&mut self, chat: &str, note_id: &str, _tx: &mut rune::Tx) {
        let Some(note) = notes::find_note(&self.notes_of(chat), note_id).cloned() else { return };
        let messages = self.session.chat.acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
        let complete = self.session.chat.acp.history_complete(chat);
        match notes::resolve_source(&note, messages, complete, chat) {
            notes::NoteSource::Live { message_id } => {
                if note.source_message_id.as_deref() != Some(&message_id) {
                    self.set_note_source(chat, note_id, |note| note.source_message_id = Some(message_id.clone()));
                }
                self.session.chat.notes.flash = None;
                self.session.chat.notes.jump = None;
                self.session.chat.notes.jump_ready = Some((chat.to_owned(), message_id, note.color));
            }
            notes::NoteSource::Gone => {
                self.set_note_source(chat, note_id, |note| note.source_gone = true);
                self.session.chat.notes.flash = None;
                self.session.chat.notes.jump = None;
            }
            notes::NoteSource::Unloaded => {
                if note.source_message_id.is_some() {
                    self.session.chat.notes.jump = Some((chat.to_owned(), 0, note_id.to_owned()));
                    if !self.session.chat.acp.loading_older(chat) {
                        self.acp_step(model::acp::Event::LoadOlderMessages(chat.to_owned(), 100));
                    }
                }
            }
            notes::NoteSource::None => {}
        }
    }

    /// `poll`'s note jump step: page until the target appears or durable history runs out,
    /// then centre the row and flash it. `Tx` exists only here, not in the socket pump.
    pub(crate) fn poll_note_jump(&mut self, tx: &mut rune::Tx) -> bool {
        let mut changed = false;
        if self.session.chat.notes.flash.is_some() {
            if self.now >= self.session.chat.notes.flash_until {
                self.session.chat.notes.flash = None;
                changed = true;
            } else {
                tx.wake_at(self.session.chat.notes.flash_until);
            }
        }
        if let Some((chat, target, color)) = self.session.chat.notes.jump_ready.clone() {
            tx.scroll_center_in(ui::chat::scroll_key(&chat), target.clone());
            self.session.chat.notes.flash = Some((target, color));
            self.session.chat.notes.flash_until = self.now + 1.5;
            self.session.chat.notes.jump_ready = None;
            self.session.chat.notes.jump = None;
            return true;
        }
        let Some((chat, attempt, note_id)) = self.session.chat.notes.jump.clone() else { return changed };
        if self.session.chat.acp.loading_older(&chat) {
            return changed;
        }
        let Some(note) = notes::find_note(&self.notes_of(&chat), &note_id).cloned() else {
            self.session.chat.notes.jump = None;
            return true;
        };
        // Looked up again with every page: a message from before an agent switch comes under another id.
        let messages = self.session.chat.acp.messages.get(&chat).map_or(&[][..], Vec::as_slice);
        if let notes::NoteSource::Live { message_id } = notes::resolve_source(&note, messages, false, &chat) {
            self.session.chat.notes.jump_ready = Some((chat, message_id, note.color));
            return true;
        }
        if attempt >= 20 && !self.session.chat.acp.history_complete(&chat) {
            // The paging budget ran out, which does not prove the source is gone.
            log::info!("[notes] jump stopped after {attempt} pages");
            self.session.chat.notes.jump = None;
            return true;
        }
        if self.session.chat.acp.history_complete(&chat) {
            self.set_note_source(&chat, &note_id, |note| note.source_gone = true);
            self.session.chat.notes.jump = None;
            return true;
        }
        self.session.chat.notes.jump = Some((chat.clone(), attempt + 1, note_id));
        self.acp_step(model::acp::Event::LoadOlderMessages(chat, 100));
        true
    }

    /// `openNotesTab`: Notes in the right panel of `project`, keeping focus where it is.
    /// The chat the Notes panel follows (`useActiveNotesChat`): the quick chat view's while it
    /// shows, else the active pane's.
    pub(crate) fn notes_chat(&self) -> Option<String> {
        match &self.new_chat.quick {
            Some(crate::new_chat::QuickView::Chat(session_id)) => Some(session_id.clone()),
            Some(_) => None,
            None => crate::view::active_chat_session(self),
        }
    }

    /// What the side panel's view is remembered under: the active project, or the unassigned
    /// sentinel while a quick chat shows and there is no project.
    pub(crate) fn notes_panel_key(&self) -> String {
        self.active_project().map_or(model::chats::UNASSIGNED_PROJECT, |p| p.id.as_str()).to_owned()
    }

    /// The view the side panel can show: the active project's. With no project a quick chat
    /// still has its Notes; None when there is neither.
    pub(crate) fn side_panel_tab(&self) -> Option<model::shell_layout::Tab> {
        match self.active_project() {
            Some(project) => Some(self.layout.tab(&project.id)),
            None => matches!(&self.new_chat.quick, Some(crate::new_chat::QuickView::Chat(_))).then_some(model::shell_layout::Tab::Notes),
        }
    }

    pub(crate) fn open_notes_panel(&mut self, project: String) {
        self.layout_step(model::shell_layout::Event::SetLastColumnTab(project, json!(model::shell_layout::Tab::Notes)));
        self.layout_step(model::shell_layout::Event::SetSidePanelVisible(json!(true)));
    }
}

/// What a Save to Notes of the held selection did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Saved {
    /// No shown selection to save.
    Nothing,
    /// The note record refused the write (its toast says so).
    Refused,
    Written,
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;
