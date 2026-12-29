//! About page state and host calls: the selected tab, the ROLE.md editor's blur save, MCP
//! registry for Abilities, and the member-memory commands of the host Crew contract.

use std::collections::BTreeMap;

use model::acp::Event;
use model::crew::{self, CrewPage, WorkspaceMode};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::{CLOSED, Pending};

pub(crate) use super::about_tab::AboutTab;
use super::members::Call;
use super::remembered::{GONE, NOTE_CHANGED};

pub(crate) const ROLE_KEY: &str = "crew-about-role";

/// The ROLE.md draft shown on the Job tab. `opened` is the host text the draft started from,
/// so blur only writes when the user changed it.
pub(crate) struct RoleDraft {
    edit: TextEdit,
    opened: String,
    locked: bool,
}

pub(crate) struct RoleEdit {
    pub member: Option<String>,
    pub edit: TextEdit,
    pub opened: String,
    pub locked: bool,
    pub focused: bool,
    pub drafts: BTreeMap<String, RoleDraft>,
    /// Saves waiting for the change on the wire: the newest text of each member.
    pub queued: BTreeMap<String, String>,
    pub sending: Option<(String, String)>,
    /// The last text sent per member while the host has not said yes or no. Once the host
    /// shows that text, it is this device's own save and not somebody else's change.
    pub unanswered: BTreeMap<String, String>,
    /// A reconnect requeued a save whose reply the old link took; send it once the fresh Crew watch has members.
    pub flush_queued_after_watch: bool,
}

impl Default for RoleEdit {
    fn default() -> Self {
        Self {
            member: None,
            edit: TextEdit::default(),
            opened: String::new(),
            locked: false,
            focused: false,
            drafts: BTreeMap::new(),
            queued: BTreeMap::new(),
            sending: None,
            unanswered: BTreeMap::new(),
            flush_queued_after_watch: false,
        }
    }
}

impl RoleEdit {
    /// Some text is typed or waits its turn. A save on its way is in `unanswered`.
    pub(super) fn unsaved(&self) -> bool {
        self.edit.text != self.opened
            || self.drafts.values().any(|draft| draft.edit.text != draft.opened)
            || !self.queued.is_empty()
    }
}

/// Which memory command is on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemoryPending {
    Read,
    Add,
    Remove,
    /// A note counts everywhere from now on.
    Everywhere,
}

/// The memory list's read state.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum MemoryStatus {
    #[default]
    Idle,
    Loading,
    Ready(crew::MemoryView),
    Unsupported,
    Error(String),
}

pub(crate) struct MemoryUi {
    /// The member this state belongs to. Switching members starts it over.
    pub member: Option<String>,
    pub status: MemoryStatus,
    pub pending: Option<(String, MemoryPending, u64)>,
    pub add: TextEdit,
    pub add_error: Option<String>,
    pub show_all: bool,
    /// Set when the tab is entered again or a write's outcome is uncertain: the list re-reads.
    pub stale: bool,
    /// The cleaned note text and command id of the latest add. A retry after `closed` reuses it.
    pub add_command: Option<(String, String)>,
    /// The note id and command id of the latest remove. A retry after `closed` reuses it.
    pub remove_command: Option<(String, String)>,
}

impl Default for MemoryUi {
    fn default() -> Self {
        Self {
            member: None,
            status: MemoryStatus::Idle,
            pending: None,
            add: TextEdit::default(),
            add_error: None,
            show_all: false,
            stale: false,
            add_command: None,
            remove_command: None,
        }
    }
}

/// `not_implemented` is the host dispatcher's answer to a request type it does not know; some
/// older builds spell it in the message instead.
pub(crate) fn memory_failure(error: &WsError) -> MemoryStatus {
    let unknown = error.code == "not_implemented"
        || error.code == "unknown_command"
        || error.message.to_lowercase().contains("unknown command");
    if unknown {
        MemoryStatus::Unsupported
    } else if error.code == NOTE_CHANGED {
        MemoryStatus::Error(GONE.to_owned())
    } else if error.message.is_empty() {
        MemoryStatus::Error(error.code.clone())
    } else {
        MemoryStatus::Error(error.message.clone())
    }
}

impl State {
    /// The member whose About page is on screen.
    pub(crate) fn about_member_id(&self) -> Option<String> {
        if self.crew.mode == WorkspaceMode::Code {
            return self.code_about().map(str::to_owned);
        }
        match &self.crew.crew_page {
            CrewPage::Member { id } if self.crew_ui.about => Some(id.clone()),
            _ => None,
        }
    }

    pub(crate) fn open_crew_about(&mut self, id: &str) {
        if self.crew_ui.role.member.as_deref() != Some(id) {
            self.save_about_role();
        }
        // Code's About is a tab of its own.
        self.crew_ui.about |= self.crew.mode == WorkspaceMode::Crew;
        self.crew_ui.about_tab = AboutTab::Job;
        // About is drawn in place of the chat.
        self.session.chat.opens.forget();
        // The host sends no memory-change frame, so entering About makes the next Memory
        // read fresh even when this member's tab was already read on this link.
        self.crew_ui.memory.stale = true;
        self.crew_ui.folder.stale();
        self.crew_ui.folders.looked_away();
        self.ensure_about_role(id);
    }

    /// Leaving About saves a dirty role before the tab strip unmounts it.
    pub(crate) fn close_crew_about(&mut self) {
        self.save_about_role();
        self.crew_ui.about = false;
        self.crew_ui.about_tab = AboutTab::Job;
        self.crew_ui.role.focused = false;
    }

    pub(crate) fn select_about_tab(&mut self, tab: AboutTab) {
        if self.crew_ui.about_tab == AboutTab::Job && tab != AboutTab::Job {
            self.save_about_role();
        }
        let was = self.crew_ui.about_tab;
        self.crew_ui.about_tab = tab;
        if tab != was {
            self.crew_ui.folder.stale();
            self.crew_ui.initiative.settings.limits = false;
        }
        if tab == AboutTab::Memory
            && was != AboutTab::Memory
            && let Some(id) = self.about_member_id()
        {
            self.crew_ui.memory.stale = true;
            self.open_about_memory(&id);
        }
        if tab == AboutTab::Routines
            && let Some(id) = self.about_member_id()
        {
            self.hold_ask_for(&id);
        }
    }

    /// Seed the Job tab's editor from the role the Crew watch already carries.
    /// Returns whether visible state changed.
    pub(crate) fn ensure_about_role(&mut self, id: &str) -> bool {
        let host = self.crew.roles.get(id).cloned().unwrap_or_default();
        let locked = self.crew.truncated_roles.iter().any(|x| x == id);
        if self.crew_ui.role.member.as_deref() != Some(id) {
            if let Some(old) = self.crew_ui.role.member.clone() {
                // A save the host may still refuse is not over, even when it brings back the old text.
                let settled = !self.crew_ui.role.unanswered.contains_key(&old);
                if settled && self.crew_ui.role.edit.text == self.crew_ui.role.opened {
                    self.crew_ui.role.drafts.remove(&old);
                } else {
                    self.crew_ui.role.drafts.insert(
                        old,
                        RoleDraft {
                            edit: self.crew_ui.role.edit.clone(),
                            opened: self.crew_ui.role.opened.clone(),
                            locked: self.crew_ui.role.locked,
                        },
                    );
                }
            }
            let role = &mut self.crew_ui.role;
            (role.edit, role.opened, role.locked) = match role.drafts.remove(id) {
                Some(draft) => (draft.edit, draft.opened, draft.locked),
                None => (TextEdit::new(&host), host, locked),
            };
            role.member = Some(id.to_owned());
            role.focused = false;
            return true;
        }
        let mut changed = false;
        if self.crew_ui.role.locked != locked {
            self.crew_ui.role.locked = locked;
            changed = true;
        }
        // A field with nothing typed or on its way follows a role another client wrote.
        if self.crew_ui.role.edit.text == self.crew_ui.role.opened
            && self.crew_ui.role.opened != host
            && !self.crew_ui.role.unanswered.contains_key(id)
        {
            self.crew_ui.role.edit.replace_text(&host);
            self.crew_ui.role.opened = host;
            changed = true;
        }
        changed
    }

    /// The poll loop's focus report drives save-on-blur and the tab's lazy host reads.
    pub(crate) fn crew_about_tick(&mut self, focused: Option<&str>) -> bool {
        let mut changed = self.initiative_tab_tick(focused) | self.about_saved_tick();
        let Some(id) = self.about_member_id() else {
            changed |= self.crew_ui.role.focused;
            self.crew_ui.role.focused = false;
            return changed;
        };
        changed |= self.ensure_about_role(&id);
        let focused_now = focused == Some(ROLE_KEY)
            && self.crew_ui.about_tab == AboutTab::Job
            && !self.crew_ui.role.locked;
        let was = self.crew_ui.role.focused;
        self.crew_ui.role.focused = focused_now;
        changed |= was != focused_now;
        if was && !focused_now {
            self.save_about_role();
        }
        match self.crew_ui.about_tab {
            AboutTab::Abilities => changed |= self.load_about_abilities(),
            AboutTab::Memory => self.open_about_memory(&id),
            AboutTab::Brain | AboutTab::Initiative => self.read_member_models(&id),
            AboutTab::Job | AboutTab::Routines => {}
        }
        self.about_folder_tick(&id);
        changed
    }

    fn role_write_conflicted(&self, id: &str, text: &str) -> bool {
        // An empty role map before the first watch is unknown host state, not a conflict.
        if !self.crew.loaded {
            return false;
        }
        let opened = if self.crew_ui.role.member.as_deref() == Some(id) {
            Some(self.crew_ui.role.opened.as_str())
        } else {
            self.crew_ui.role.drafts.get(id).map(|draft| draft.opened.as_str())
        };
        let Some(opened) = opened else { return false };
        let host = self.crew.roles.get(id).map(String::as_str).unwrap_or("");
        if text == opened {
            // Put back after a save that lost its answer. The host may hold that save, which is
            // this device's own; anything else there is somebody else's.
            let sent = self.crew_ui.role.unanswered.get(id).filter(|sent| *sent != text);
            return sent.is_some_and(|sent| host != opened && host != sent);
        }
        host != opened && host != text
    }

    pub(crate) fn about_role_conflict(&self) -> bool {
        let Some(id) = self.crew_ui.role.member.as_deref() else { return false };
        self.role_write_conflicted(id, &self.crew_ui.role.edit.text)
    }

    pub(crate) fn use_saved_about_role(&mut self) {
        let Some(id) = self.crew_ui.role.member.clone() else { return };
        let host = self.crew.roles.get(&id).cloned().unwrap_or_default();
        let role = &mut self.crew_ui.role;
        role.edit = TextEdit::new(&host);
        role.opened = host;
        role.drafts.remove(&id);
        role.queued.remove(&id);
        role.unanswered.remove(&id);
    }

    pub(crate) fn overwrite_about_role(&mut self) {
        if self.crew_ui.role.locked || self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(id) = self.crew_ui.role.member.clone() else { return };
        let role = self.crew_ui.role.edit.text.clone();
        self.send_about_role(id, role);
    }

    /// Save the Job tab role if it differs. The host call carries the full member plus the
    /// role, exactly like the job editor, while unchanged text never overwrites a newer file.
    pub(crate) fn save_about_role(&mut self) {
        let Some(id) = self.crew_ui.role.member.clone() else { return };
        if self.crew_ui.role.locked || self.crew.read_only {
            return;
        }
        let state = &mut self.crew_ui.role;
        let role = state.edit.text.clone();
        let on_wire = state.sending.as_ref().is_some_and(|(member, text)| *member == id && *text == role);
        let saved = role == state.opened && !state.unanswered.contains_key(&id);
        if on_wire || saved {
            // The user went back to this text: an older one still waiting must not follow it.
            state.queued.remove(&id);
            return;
        }
        // A reconnect clears the member rows before their fresh watch answers. A blur while
        // that watch is still loading cannot judge conflicts or build the full-member upsert,
        // so keep the save intent instead of dropping it with the hidden editor.
        if !self.crew.loaded {
            state.queued.insert(id, role);
            state.flush_queued_after_watch = true;
            return;
        }
        if self.about_role_conflict() {
            return;
        }
        if self.crew_ui.mutation_pending {
            self.crew_ui.role.queued.insert(id, role);
            return;
        }
        self.send_about_role(id, role);
    }

    /// Sends one save. A member who is gone has nothing left to save.
    fn send_about_role(&mut self, id: String, role: String) {
        let state = &mut self.crew_ui.role;
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else {
            if !self.crew.loaded {
                state.queued.insert(id, role);
                state.flush_queued_after_watch = true;
            }
            return;
        };
        let value = crew::member_json(member);
        state.queued.remove(&id);
        state.unanswered.insert(id.clone(), role.clone());
        state.sending = Some((id.clone(), role.clone()));
        self.crew_ui.mutation_pending = true;
        log::info!("[crew.about] saving ROLE.md from the Job tab");
        self.call(
            WsRequestType::CrewMemberUpsert,
            json!({"member": value, "role": role.clone()}),
            Pending::Crew(Call::Role { id, role }),
        );
    }

    /// Sends the next waiting save. The host takes one member change at a time, so the reply
    /// to each sends the one after it.
    pub(crate) fn flush_queued_about_role(&mut self) {
        if self.crew_ui.mutation_pending || self.crew.read_only {
            return;
        }
        if !self.crew.loaded {
            self.crew_ui.role.flush_queued_after_watch |= !self.crew_ui.role.queued.is_empty();
            return;
        }
        self.drop_gone_roles();
        while let Some((id, role)) = self.crew_ui.role.queued.pop_first() {
            if self.role_write_conflicted(&id, &role) {
                self.warn_role_not_saved(&id);
                continue;
            }
            self.send_about_role(id, role);
            if self.crew_ui.mutation_pending {
                return;
            }
        }
    }

    /// The texts of members who left the crew go with them.
    pub(crate) fn drop_gone_roles(&mut self) {
        let members = &self.crew.members;
        let here = |id: &String| members.iter().any(|m| m.id == *id);
        let role = &mut self.crew_ui.role;
        let waiting = role.queued.len();
        role.queued.retain(|id, _| here(id));
        role.drafts.retain(|id, _| here(id));
        role.unanswered.retain(|id, _| here(id));
        if role.queued.len() < waiting {
            log::info!("[crew.about] dropped {} waiting ROLE.md save(s) of removed members", waiting - role.queued.len());
        }
    }

    /// A waiting save met a role someone else wrote. The Job tab asks which text to keep; away
    /// from it nothing else would say that the text is still a draft.
    fn warn_role_not_saved(&mut self, id: &str) {
        log::warn!("[crew.about] a waiting ROLE.md save met a newer role; its text stays a draft");
        if self.crew_ui.about_tab == AboutTab::Job && self.about_member_id().as_deref() == Some(id) {
            return;
        }
        let who = self.job_of(id);
        self.toasts.push(
            self.now,
            ui::overlay::ToastKind::Warning,
            format!("{who} was changed somewhere else"),
            Some("Your text is not saved yet. Open the job to choose which one to keep."),
        );
    }

    /// "Leo's job", for a message about a member who may not be on screen.
    pub(crate) fn job_of(&self, id: &str) -> String {
        match self.crew.members.iter().find(|m| m.id == id) {
            Some(member) => format!("{}'s job", member.name),
            None => "The job".to_owned(),
        }
    }

    /// The host has `role` for this member: later edits, on screen or in a draft, build on it.
    pub(crate) fn about_role_saved(&mut self, id: &str, role: &str) {
        let state = &mut self.crew_ui.role;
        state.unanswered.remove(id);
        if state.member.as_deref() == Some(id) {
            state.opened = role.to_owned();
        }
        if state.drafts.get(id).is_some_and(|draft| draft.edit.text == role) {
            state.drafts.remove(id);
        } else if let Some(draft) = state.drafts.get_mut(id) {
            draft.opened = role.to_owned();
        }
    }

    /// The host refused `role`. The text can be the one the editor opened with, when an older save
    /// went unanswered and landed. Against what the host has now, it is a draft again.
    pub(crate) fn about_role_refused(&mut self, id: &str, role: &str) {
        let host = self.crew.roles.get(id).cloned().unwrap_or_default();
        let state = &mut self.crew_ui.role;
        state.unanswered.remove(id);
        let (edit, opened) = if state.member.as_deref() == Some(id) {
            (&state.edit, &mut state.opened)
        } else {
            let Some(draft) = state.drafts.get_mut(id) else { return };
            (&draft.edit, &mut draft.opened)
        };
        if edit.text == role && *opened == role {
            *opened = host;
        }
    }

    /// A fresh crew view can show a save before its reply does, or after the reply was lost
    /// with its link.
    pub(crate) fn note_landed_roles(&mut self) {
        let landed: Vec<(String, String)> = self
            .crew_ui
            .role
            .unanswered
            .iter()
            .filter(|(id, role)| self.crew.roles.get(*id) == Some(*role))
            .map(|(id, role)| (id.clone(), role.clone()))
            .collect();
        for (id, role) in landed {
            self.about_role_saved(&id, &role);
        }
    }

    /// Full-member scalar edit (`notify`, `approvals`, `oneAtATime`) through the existing upsert.
    pub(crate) fn set_member_field(&mut self, id: &str, key: &str, field: Value) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else { return };
        let value = crew::set_member_field(member, key, field);
        self.upsert_about_member(id, value);
    }

    /// Toggle one registry/member id in a string-list member field (`mcpServers`, `canAsk`).
    pub(crate) fn toggle_member_list(&mut self, id: &str, key: &str, entry: &str, on: bool) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else { return };
        let value = crew::upsert_member_list(member, key, entry, on);
        self.upsert_about_member(id, value);
    }

    /// Pick one string brain config option while preserving the rest of the brain.
    pub(crate) fn set_member_brain_config(&mut self, id: &str, key: &str, pick: &str) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else { return };
        let value = crew::set_brain_config(member, key, pick);
        self.upsert_about_member(id, value);
    }

    pub(super) fn upsert_about_member(&mut self, id: &str, value: Value) {
        self.crew_ui.mutation_pending = true;
        log::info!("[crew.about] updating a member preference");
        self.call(
            WsRequestType::CrewMemberUpsert,
            json!({"member": value}),
            Pending::Crew(Call::Save {
                id: id.into(),
                editor: false,
            }),
        );
    }

    /// Load the MCP registry while Abilities is open. Unlike MCP Settings, viewing a member
    /// does not start probes: the rows use only status the host already reported.
    fn load_about_abilities(&mut self) -> bool {
        if self.session.chat.acp.mcp_servers_loaded || self.crew_ui.abilities_requested {
            return false;
        }
        self.crew_ui.abilities_requested = true;
        log::info!("[crew.about] reading the MCP registry for Abilities");
        self.acp_step(Event::LoadMcpServers(Vec::new()));
        true
    }

    /// A failed registry read leaves `abilities_requested` set; the visible Retry clears it.
    pub(crate) fn retry_about_abilities(&mut self) {
        self.crew_ui.abilities_requested = false;
        self.load_about_abilities();
    }

    fn reset_memory_for(&mut self, id: &str) {
        if self.crew_ui.memory.member.as_deref() == Some(id) {
            return;
        }
        self.crew_ui.memory.member = Some(id.to_owned());
        self.crew_ui.memory.status = MemoryStatus::Idle;
        self.crew_ui.memory.pending = None;
        self.crew_ui.memory.add = TextEdit::default();
        self.crew_ui.memory.add_error = None;
        self.crew_ui.memory.show_all = false;
        self.crew_ui.memory.stale = false;
        self.crew_ui.memory.add_command = None;
        self.crew_ui.memory.remove_command = None;
    }

    /// Read memory for the member while its tab is open. `Ready` stays on screen during a
    /// fresh read, while an error waits for Retry rather than retrying every frame.
    pub(crate) fn open_about_memory(&mut self, id: &str) {
        self.reset_memory_for(id);
        if self.crew_ui.memory.pending.is_some()
            || matches!(self.crew_ui.memory.status, MemoryStatus::Unsupported)
        {
            return;
        }
        let stale = self.crew_ui.memory.stale;
        if !stale && !matches!(self.crew_ui.memory.status, MemoryStatus::Idle) {
            return;
        }
        // A one-off raw read fails `closed` when the link is down; it is not ledgered.
        if self.session.status != client::link::Status::Live {
            return;
        }
        self.crew_ui.memory.stale = false;
        if !matches!(self.crew_ui.memory.status, MemoryStatus::Ready(_)) {
            self.crew_ui.memory.status = MemoryStatus::Loading;
        }
        self.memory_call(
            "crew_member_memory",
            json!({"memberId": id}),
            id,
            MemoryPending::Read,
            None,
        );
    }

    pub(crate) fn retry_about_memory(&mut self) {
        let Some(id) = self.crew_ui.memory.member.clone() else { return };
        self.crew_ui.memory.status = MemoryStatus::Idle;
        self.crew_ui.memory.pending = None;
        self.open_about_memory(&id);
    }

    /// Whether the crew is only to read, or another command about the notes is on its way.
    pub(super) fn notes_busy(&self) -> bool {
        self.crew.read_only || self.crew_ui.memory.pending.is_some()
    }

    /// Whether no note can be added or removed now: the host has not all of them, or [`Self::notes_busy`].
    fn notes_wait(&self) -> bool {
        self.notes_busy()
            || matches!(&self.crew_ui.memory.status, MemoryStatus::Ready(view) if view.truncated)
    }

    pub(crate) fn add_about_memory(&mut self, id: &str) {
        if self.notes_wait() {
            return;
        }
        let text = self.crew_ui.memory.add.text.clone();
        let note = match crew::clean_memory_note(&text) {
            Ok(note) => note,
            Err("empty") => {
                self.crew_ui.memory.add_error = Some("Write something first.".into());
                return;
            }
            Err("multiline") => {
                self.crew_ui.memory.add_error = Some("Keep it to one line.".into());
                return;
            }
            _ => {
                self.crew_ui.memory.add_error = Some("Keep it to 500 characters or fewer.".into());
                return;
            }
        };
        self.crew_ui.memory.add_error = None;
        let command_id = match &self.crew_ui.memory.add_command {
            Some((command_text, command_id)) if command_text == &note => command_id.clone(),
            _ => crate::ids::uuid(),
        };
        self.crew_ui.memory.add_command = Some((note.clone(), command_id.clone()));
        self.memory_call(
            "crew_member_memory_add",
            json!({"memberId": id, "text": note}),
            id,
            MemoryPending::Add,
            Some(command_id),
        );
    }

    /// A note that a group had to itself counts everywhere from now on, if it still says what `seen` does.
    /// The file stays as it is, so it can be too long to change.
    pub(crate) fn use_note_everywhere(&mut self, id: &str, seen: &crew::MemoryNote) {
        if !self.notes_busy() {
            let note = json!({"memberId": id, "noteId": seen.id, "text": seen.text});
            self.memory_call("crew_member_memory_everywhere", note, id, MemoryPending::Everywhere, Some(crate::ids::uuid()));
        }
    }

    pub(crate) fn remove_about_memory(&mut self, id: &str, note_id: &str) {
        if self.notes_wait() {
            return;
        }
        let command_id = match &self.crew_ui.memory.remove_command {
            Some((command_note, command_id)) if command_note == note_id => command_id.clone(),
            _ => crate::ids::uuid(),
        };
        self.crew_ui.memory.remove_command = Some((note_id.to_owned(), command_id.clone()));
        self.memory_call(
            "crew_member_memory_remove",
            json!({"memberId": id, "noteId": note_id}),
            id,
            MemoryPending::Remove,
            Some(command_id),
        );
        if let Some((_, _, call)) = &self.crew_ui.memory.pending {
            let call = *call;
            self.memory_note_leaves(id, note_id, call);
        }
    }

    fn memory_call(
        &mut self,
        kind: &'static str,
        payload: Value,
        id: &str,
        pending: MemoryPending,
        command_id: Option<String>,
    ) {
        if pending != MemoryPending::Read {
            self.crew_ui.memory.add_error = None;
        }
        log::info!("[crew.about] memory command {kind}");
        let asked = |call| Pending::Crew(Call::Memory(pending, id.into(), call));
        let call = match command_id {
            Some(command_id) => self.raw_call_with_command_id(kind, payload, command_id, asked),
            None => self.raw_call_with(kind, payload, asked),
        };
        self.crew_ui.memory.pending = Some((id.to_owned(), pending, call));
    }

    /// The host answered the memory command `call`, whatever is on screen by now.
    pub(super) fn memory_answered(&mut self, asked: MemoryPending, id: &str, call: u64, result: Result<Option<Value>, WsError>) {
        match asked {
            MemoryPending::Read => self.settle_lost_notes(id, &result),
            MemoryPending::Add if self.memory_note_returned(call, &result) => return,
            MemoryPending::Remove => self.memory_note_left(call, &result),
            MemoryPending::Add | MemoryPending::Everywhere => {}
        }
        self.crew_memory_reply(id.to_owned(), asked, call, result);
    }

    /// Settle one memory command. Replies for a member or request the user has since left are
    /// ignored rather than overwriting the newer read.
    pub(crate) fn crew_memory_reply(
        &mut self,
        id: String,
        pending: MemoryPending,
        call: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        if self.crew_ui.memory.pending != Some((id.clone(), pending, call)) {
            return;
        }
        self.crew_ui.memory.pending = None;
        // Selecting Memory again while this command was on the wire asked for a newer read.
        // This answer predates that selection, so keep the stale mark for the next tick.
        let reread = self.crew_ui.memory.stale;
        let outcome = result.and_then(|v| v.ok_or_else(|| WsError {
            code: "empty".into(),
            message: "Your computer sent nothing back. Try again.".into(),
            details: None,
        }));

        // A `closed` write may still have reached the host's ledger, so its next try reuses
        // the command id for replay protection. A definite answer ends that command.
        match (&outcome, pending) {
            (Ok(_), MemoryPending::Add) => self.crew_ui.memory.add_command = None,
            (Ok(_), MemoryPending::Remove) => self.crew_ui.memory.remove_command = None,
            (Err(error), MemoryPending::Add) if error.code != CLOSED => {
                self.crew_ui.memory.add_command = None;
            }
            (Err(error), MemoryPending::Remove) if error.code != CLOSED => {
                self.crew_ui.memory.remove_command = None;
            }
            _ => {}
        }

        match outcome {
            Ok(value) => match crew::parse_memory(&value) {
                Ok(view) => {
                    log::info!("[crew.about] memory list updated");
                    self.crew_ui.memory.stale = reread;
                    if pending != MemoryPending::Read {
                        self.crew_ui.memory.add_error = None;
                    }
                    if pending == MemoryPending::Add {
                        self.crew_ui.memory.add.clear();
                    }
                    self.crew_ui.memory.status = MemoryStatus::Ready(view);
                }
                Err(message) => {
                    log::warn!("[crew.about] memory reply could not be read");
                    if pending == MemoryPending::Read {
                        self.crew_ui.memory.stale = false;
                    }
                    if pending != MemoryPending::Read
                        && matches!(self.crew_ui.memory.status, MemoryStatus::Ready(_))
                    {
                        self.crew_ui.memory.add_error = Some(message);
                    } else {
                        self.crew_ui.memory.status = MemoryStatus::Error(message);
                    }
                }
            },
            Err(error) => {
                log::warn!("[crew.about] memory command refused: {}", error.code);
                if pending == MemoryPending::Read {
                    self.crew_ui.memory.stale = false;
                }
                let failure = memory_failure(&error);
                if pending != MemoryPending::Read
                    && matches!(self.crew_ui.memory.status, MemoryStatus::Ready(_))
                    && !matches!(failure, MemoryStatus::Unsupported)
                {
                    self.crew_ui.memory.add_error = Some(match failure {
                        MemoryStatus::Error(message) => message,
                        _ => error.code.clone(),
                    });
                    // Agent file edits carry no push frame, so the visible list may be the
                    // stale cause of this refusal. Re-read while keeping it on screen.
                    self.crew_ui.memory.stale = true;
                    self.open_about_memory(&id);
                } else {
                    self.crew_ui.memory.status = failure;
                }
            }
        }
    }
}
