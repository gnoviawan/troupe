//! The files of a group: those that wait in its box, and those that are opened in the
//! conversation.
//!
//! The box keeps them as a chat's composer does (`composer_attach`), under [`Host::Group`].
//! `group_outbox` sends them.

use model::crew_box_words::ONLY_WORDS;
use model::crew_group_files::{self as files, MAX_FILES, TOO_MANY};
use rune::Tx;
use ui::composer::Attachment;

use crate::State;
use crate::composer::Host;
use crate::composer_attach::PickKind;

/// A file of the conversation somebody pressed.
pub(super) enum Opened {
    Reading,
    Here(Vec<u8>),
    Failed,
}

impl State {
    /// What waits in the box of a group to go with the next message.
    pub(super) fn group_attachments(&self, id: &str) -> &[Attachment] {
        self.draft(&Host::Group(id.to_owned())).map_or(&[], |draft| draft.attachments.as_slice())
    }

    /// Nothing can be added to the box of this group.
    pub(crate) fn group_box_locked(&self, id: &str) -> bool {
        self.groups_locked().is_some() || self.shown_group(id).is_none_or(|group| group.archived)
    }

    /// "+": the system's picker, or on a phone the sheet with Camera, Photos and Files.
    pub(super) fn add_group_files(&mut self, id: &str, phone: bool, tx: &mut Tx) {
        if self.group_refuses_files(id) {
            return;
        }
        let host = Host::Group(id.to_owned());
        if phone {
            self.open_add_sheet(&host);
        } else {
            self.composer_pick_files(&host, PickKind::Files, tx, true);
        }
    }

    /// An older computer takes only the words of a message, and the line under the box says so.
    /// Before the conversation is here nobody knows, and Send looks again.
    pub(crate) fn group_refuses_files(&mut self, id: &str) -> bool {
        let room = self.crew_ui.rooms.group_mut(id);
        if room.room.takes_files || !room.room.loaded {
            return false;
        }
        room.note = Some(ONLY_WORDS);
        room.error = None;
        true
    }

    /// How many files wait for the next message. Those on their way now are not among them.
    pub(super) fn group_files_for_next(&self, id: &str) -> usize {
        let host = Host::Group(id.to_owned());
        (0..self.group_attachments(id).len()).filter(|n| !self.group_file_goes_out(&host, *n)).count()
    }

    /// Those of `staged` that still go with the next message.
    pub(crate) fn group_files_that_fit(&mut self, id: &str, mut staged: Vec<Attachment>) -> Vec<Attachment> {
        let free = MAX_FILES.saturating_sub(self.group_files_for_next(id));
        let over = staged.split_off(free.min(staged.len()));
        let room = self.crew_ui.rooms.group_mut(id);
        room.error = None;
        room.note = (!over.is_empty()).then_some(TOO_MANY);
        staged
    }

    /// The message is in the group, and its files leave the box. What was added since stays.
    pub(super) fn group_files_went_out(&mut self, id: &str, sent: &[String], message: Option<&str>) {
        if sent.is_empty() {
            return;
        }
        let draft = self.draft_mut(&Host::Group(id.to_owned()));
        let staged = std::mem::take(&mut draft.attachments);
        let (out, stay) = staged.into_iter().partition(|a| sent.iter().any(|id| id == a.id()));
        draft.attachments = stay;
        draft.attachment_hover = None;
        let outbox = &mut self.crew_ui.rooms.group_mut(id).outbox;
        outbox.start_over();
        outbox.last = message.map(|message| (message.to_owned(), out));
    }

    /// Files of a message that is back go into the box, also more than one message takes: none is
    /// lost, and Send waits until enough of them are out.
    pub(super) fn put_group_files_back(&mut self, id: &str, files: Vec<Attachment>) {
        if files.is_empty() {
            return;
        }
        self.keep_thumbs(&files);
        let host = Host::Group(id.to_owned());
        self.draft_mut(&host).attachments.extend(files);
        self.session.composer.attach.added = Some(host);
    }

    /// The group is deleted, and what waited in its box with it.
    pub(super) fn forget_group_files(&mut self, id: &str) {
        let host = Host::Group(id.to_owned());
        self.invalidate_pending_attach_reads(&host);
        self.cleanup_draft_attachments(&host);
        self.session.composer.drafts.remove(&host);
    }

    /// Open a file of the conversation: in Crew over it, and in Code under its message, where another
    /// press closes it.
    pub(super) fn press_group_file(&mut self, group: &str, file: &str) {
        if self.in_crew() {
            return self.view_group_file(group, file);
        }
        let opened = &mut self.crew_ui.rooms.group_mut(group).opened;
        if matches!(opened.remove(file), Some(Opened::Reading | Opened::Here(_))) {
            return;
        }
        let state = match &mut self.session.host {
            Some(host) => {
                host.fetch_bytes(files::key(group, file));
                Opened::Reading
            }
            None => Opened::Failed,
        };
        opened.insert(file.to_owned(), state);
    }

    /// The bytes the host read. True when an opened file waited for them.
    pub(crate) fn group_file_read<E>(&mut self, key: &str, result: &Result<Vec<u8>, E>) -> bool {
        let Some((group, file)) = files::of_key(key) else { return false };
        let room = self.crew_ui.rooms.groups.get_mut(group);
        let Some(opened) = room.and_then(|room| room.opened.get_mut(file)) else { return false };
        if !matches!(opened, Opened::Reading) {
            return false;
        }
        *opened = match result {
            Ok(bytes) => Opened::Here(bytes.clone()),
            Err(_) => Opened::Failed,
        };
        true
    }

    /// Save a copy of an opened file on this device.
    pub(super) fn save_group_file(&mut self, group: &str, file: &files::GroupFile, tx: &mut Tx) {
        let room = self.crew_ui.rooms.group(group);
        let Some(Opened::Here(bytes)) = room.and_then(|room| room.opened.get(&file.id)) else { return };
        let bytes = bytes.clone();
        let failed = "The file was not saved".to_owned();
        crate::chat_lightbox::save_bytes(self, files::SAVE.to_owned(), file.name.clone(), bytes, failed, file.mime_type.clone(), tx);
    }
}

#[cfg(test)]
#[path = "group_files_tests.rs"]
pub(super) mod tests;
