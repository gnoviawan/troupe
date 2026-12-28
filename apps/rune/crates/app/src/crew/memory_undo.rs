//! The ✕ of a note in Memory removes it at once. The notice says which one went and takes it back.
//! The host puts the line back where it was, with its date. An older one has no command for that:
//! there the same words are added again, at the end of the list and with today's date.

use model::crew::{MemoryNote, clean_memory_note, parse_memory};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;

use super::about_state::{MemoryPending, MemoryStatus};
use super::members::Call;
use super::rooms::NOT_ANSWERED;
use crate::State;
use crate::sync::{CLOSED, Pending};

/// How much of a note its notice shows.
const SHOWN: usize = 80;
const REFUSED: &str = "Could not put it back";

/// A note on its way out of the host's file.
struct Leaving {
    call: u64,
    member: String,
    note: MemoryNote,
    /// The link dropped first. The next list tells whether it went.
    lost: bool,
}

/// A note that went, and the way back.
struct Gone {
    member: String,
    text: String,
    /// The removal, for a host that can turn it round.
    change: Option<String>,
    /// The command that brings it back. The same one after a lost link, so the host does it once.
    command: String,
}

#[derive(Default)]
pub(crate) struct MemoryUndo {
    leaving: Vec<Leaving>,
    /// By the notice that offers it.
    offered: Vec<(u64, Gone)>,
    /// By the call that adds it again.
    returning: Vec<(u64, Gone)>,
}

/// Whether the host takes these words as a note. A line somebody wrote into the file by hand can be
/// longer than a note may be.
fn fits(text: &str) -> bool {
    let odd = |ch: char| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}');
    clean_memory_note(text).is_ok() && !text.contains(odd)
}

fn short(text: &str) -> String {
    let mut out: String = text.chars().take(SHOWN).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

impl State {
    /// `note_id` is asked to be removed with `call`.
    pub(super) fn memory_note_leaves(&mut self, member: &str, note_id: &str, call: u64) {
        let MemoryStatus::Ready(view) = &self.crew_ui.memory.status else { return };
        let Some(note) = view.notes.iter().find(|note| note.id == note_id).cloned() else { return };
        let leaving = &mut self.crew_ui.memory_undo.leaving;
        leaving.retain(|old| old.member != member || old.note.id != note_id);
        leaving.push(Leaving { call, member: member.to_owned(), note, lost: false });
    }

    /// The host answered `call`: say what went, with the way back.
    pub(super) fn memory_note_left(&mut self, call: u64, result: &Result<Option<Value>, WsError>) {
        let leaving = &mut self.crew_ui.memory_undo.leaving;
        let Some(at) = leaving.iter().position(|note| note.call == call && !note.lost) else { return };
        match result {
            Err(e) if e.code == CLOSED => leaving[at].lost = true,
            Err(_) => drop(leaving.remove(at)),
            Ok(value) => {
                let went = leaving.remove(at);
                let change = value.as_ref().and_then(|value| parse_memory(value).ok()?.change_id);
                self.offer_memory_undo(went.member, went.note, change);
            }
        }
    }

    /// The list of `member` was read, so it is known which of the lost removals came through.
    pub(super) fn settle_lost_notes(&mut self, member: &str, result: &Result<Option<Value>, WsError>) {
        let Ok(Some(value)) = result else { return };
        let Ok(view) = parse_memory(value) else { return };
        let leaving = &mut self.crew_ui.memory_undo.leaving;
        let settled: Vec<Leaving> = leaving.extract_if(.., |note| note.lost && note.member == member).collect();
        for Leaving { member, note, .. } in settled {
            // An older note can be out of a list that shows only the newest.
            if !view.truncated && view.notes.iter().all(|now| now.id != note.id) {
                self.offer_memory_undo(member, note, None);
            }
        }
    }

    /// Without `change` the words go back as a note of the person, which counts everywhere. So there is no
    /// way back for one that a group keeps to itself.
    fn offer_memory_undo(&mut self, member: String, note: MemoryNote, change: Option<String>) {
        let MemoryNote { text, only_in, .. } = note;
        let title = format!("Removed from what {} remembers", self.crew_name(&member));
        let toast = self.toasts.push(self.now, ToastKind::Message, title, Some(&short(&text)));
        if change.is_some() || (only_in.is_empty() && fits(&text)) {
            self.put_memory_undo_on(toast, Gone { member, text, change, command: crate::ids::uuid() });
        }
    }

    fn put_memory_undo_on(&mut self, toast: u64, gone: Gone) {
        self.toasts.action(toast, "Undo");
        self.crew_ui.memory_undo.offered.push((toast, gone));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_memory_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.memory_undo.offered.iter().position(|(on, _)| *on == toast) else { return };
        if self.crew.read_only {
            self.toast_error(REFUSED, "The crew can't be changed right now.");
            return;
        }
        let (_, gone) = self.crew_ui.memory_undo.offered.remove(at);
        self.toasts.dismiss(toast);
        if !self.crew.members.iter().any(|m| m.id == gone.member) {
            self.toast_error(REFUSED, "This teammate isn't on your crew any more.");
            return;
        }
        log::info!("[crew.about] putting a memory note back");
        let (kind, payload) = match &gone.change {
            Some(id) => ("crew_remembered_set", json!({"changeId": id, "undone": true})),
            None => ("crew_member_memory_add", json!({"memberId": gone.member, "text": gone.text})),
        };
        let member = gone.member.clone();
        let call = self.raw_call_with_command_id(kind, payload, gone.command.clone(), |call| {
            Pending::Crew(Call::Memory(MemoryPending::Add, member, call))
        });
        self.crew_ui.memory_undo.returning.push((call, gone));
    }

    /// The host answered an add, or put a note back. Whether it was of a note that goes back, which
    /// has nothing to do with what is typed in the field.
    pub(super) fn memory_note_returned(&mut self, call: u64, result: &Result<Option<Value>, WsError>) -> bool {
        let returning = &mut self.crew_ui.memory_undo.returning;
        let Some(at) = returning.iter().position(|(sent, _)| *sent == call) else { return false };
        let (_, mut gone) = returning.remove(at);
        // The list on screen is read again, with the note in it.
        self.crew_ui.memory.stale = true;
        if let Err(e) = result {
            if e.code == super::remembered::NOTE_CHANGED {
                // Another device was first, so there is nothing to offer again.
                let why = format!("What {} remembers was changed since. Look at the list again.", self.crew_name(&gone.member));
                self.toast_error(REFUSED, &why);
                return true;
            }
            let why = if e.code == CLOSED { NOT_ANSWERED.to_owned() } else { e.message.clone() };
            if e.code != CLOSED {
                gone.command = crate::ids::uuid();
            }
            self.toast_error(REFUSED, &why);
            let title = format!("Removed from what {} remembers", self.crew_name(&gone.member));
            let toast = self.toasts.push(self.now, ToastKind::Message, title, Some(&short(&gone.text)));
            self.put_memory_undo_on(toast, gone);
        }
        true
    }

    /// Another computer opens, and its teammates can have the same ids.
    pub(super) fn forget_memory_undos(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.memory_undo).offered {
            self.toasts.dismiss(toast);
        }
    }
}

#[cfg(test)]
#[path = "memory_undo_tests.rs"]
mod tests;
