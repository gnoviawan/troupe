//! The files of a group: those that wait in its box, their way to the host ahead of their
//! message, and those that are opened in the conversation.
//!
//! The box keeps them as a chat's composer does (`composer_attach`), under [`Host::Group`]. Send
//! gives the host one file after the other, each under an id that is made here, and then the
//! message with those ids. A file keeps its id until its message is there, so a message that is
//! sent again stores nothing twice.

use std::collections::BTreeMap;

use model::crew_box_words::ONLY_WORDS;
use model::crew_group_files::{self as files, ADD_AGAIN, MAX_FILES, TOO_MANY};
use rune::Tx;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::composer::Attachment;

use super::members::Call;
use super::rooms::{GroupRoom, NOT_ANSWERED, RoomCall, send_payload, unknown, words_or};
use super::routine_commands::fingerprint;
use crate::State;
use crate::composer::Host;
use crate::composer_attach::PickKind;
use crate::ids::{now_ms, uuid};
use crate::sync::Pending;

const NOT_SENT: &str = "Your message was not sent. Try again.";

/// The files of one group's box on their way out.
#[derive(Default)]
pub(super) struct Outbox {
    /// What each staged file is on the host, by its id here.
    ids: BTreeMap<String, HostFile>,
    going: Option<Going>,
    /// The files of the last message from here, by its id, while it can still come back.
    last: Option<(String, Vec<Attachment>)>,
}

struct HostFile {
    id: String,
    is_there: bool,
}

/// A message as it was when Send was pressed.
struct Going {
    text: String,
    mentions: Vec<String>,
    /// Its staged files, by their id here.
    files: Vec<String>,
}

impl Outbox {
    fn is_there(&self, staged: &str) -> bool {
        self.ids.get(staged).is_some_and(|file| file.is_there)
    }

    /// Nothing goes out any more. Answers the files that did.
    pub(super) fn end(&mut self) -> Vec<String> {
        self.going.take().map(|going| going.files).unwrap_or_default()
    }

    /// The host does not have what was sent. Every file goes again, as a new one.
    pub(super) fn start_over(&mut self) {
        self.ids.clear();
    }

    /// These files left the host with their message.
    pub(super) fn forget(&mut self, gone: &[String]) {
        if self.ids.values().any(|file| gone.contains(&file.id)) {
            self.start_over();
        }
    }
}

/// A file of the conversation somebody pressed.
pub(super) enum Opened {
    Reading,
    Here(Vec<u8>),
    Failed,
}

impl GroupRoom {
    fn stop_sending(&mut self, why: String) {
        self.sending = None;
        self.outbox.going = None;
        self.error = Some(why);
    }

    /// The link was replaced. A file on the old one is never answered; a message is.
    pub(super) fn relink_files(&mut self) {
        let outbox = &self.outbox;
        let waits = |going: &Going| going.files.iter().any(|staged| !outbox.is_there(staged));
        if outbox.going.as_ref().is_some_and(waits) {
            self.stop_sending(NOT_ANSWERED.to_owned());
        }
        self.opened.retain(|_, opened| !matches!(opened, Opened::Reading));
    }

    /// The files of the last message are kept only while it can come back.
    pub(super) fn let_files_go(&mut self) {
        let request = self.room.running_request();
        let is_over = |last: &(String, Vec<Attachment>)| request != Some(last.0.as_str());
        if self.taking.is_none() && self.outbox.last.as_ref().is_some_and(is_over) {
            self.outbox.last = None;
        }
    }

    /// What the line under the box says while files go out.
    pub(super) fn sending_files(&self) -> Option<String> {
        let going = self.outbox.going.as_ref().filter(|going| !going.files.is_empty())?;
        let done = going.files.iter().filter(|staged| self.outbox.is_there(staged)).count();
        Some(files::sending(done, going.files.len()))
    }
}

/// A staged file as the host takes it: its name, its type and its bytes in base64.
fn content(staged: &Attachment) -> Option<(&str, &str, String)> {
    match staged {
        Attachment::Image { name, mime_type, base64, .. } => Some((name.as_str(), mime_type.as_str(), base64.clone())),
        Attachment::FileEmbed { name, mime_type, text, .. } => {
            Some((name.as_str(), mime_type.as_str(), ui::composer::base64(text.as_bytes())))
        }
        // A path of this device, which a group is never given (`attaches_by_path`).
        Attachment::FileRef { .. } => None,
    }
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

    /// Those of `staged` that still go with this message.
    pub(crate) fn group_files_that_fit(&mut self, id: &str, mut staged: Vec<Attachment>) -> Vec<Attachment> {
        let free = MAX_FILES.saturating_sub(self.group_attachments(id).len());
        let over = staged.split_off(free.min(staged.len()));
        let room = self.crew_ui.rooms.group_mut(id);
        room.error = None;
        room.note = (!over.is_empty()).then_some(TOO_MANY);
        staged
    }

    /// The attachment is part of the message that goes out now.
    pub(crate) fn group_file_goes_out(&self, host: &Host, n: usize) -> bool {
        let Host::Group(id) = host else { return false };
        let going = self.crew_ui.rooms.group(id).and_then(|room| room.outbox.going.as_ref());
        let staged = self.group_attachments(id).get(n);
        going.zip(staged).is_some_and(|(going, staged)| going.files.iter().any(|id| id == staged.id()))
    }

    /// Send a message with what waits in the box. The words go last, so nobody is asked about a
    /// file that is not there.
    pub(super) fn send_with_files(&mut self, id: &str, text: String, mentions: Vec<String>) {
        let files = self.group_attachments(id).iter().map(|staged| staged.id().to_owned()).collect();
        self.crew_ui.rooms.group_mut(id).outbox.going = Some(Going { text, mentions, files });
        self.send_next(id);
    }

    /// The next file, or the message once the host has them all.
    fn send_next(&mut self, id: &str) {
        let outbox = &mut self.crew_ui.rooms.group_mut(id).outbox;
        let Some(going) = &outbox.going else { return };
        let mut there = Vec::new();
        let mut next = None;
        for staged in &going.files {
            let new = || HostFile { id: uuid(), is_there: false };
            let file = outbox.ids.entry(staged.clone()).or_insert_with(new);
            if !file.is_there {
                next = Some((staged.clone(), file.id.clone()));
                break;
            }
            there.push(file.id.clone());
        }
        if let Some((staged, file)) = next {
            self.send_file(id, staged, &file);
            return;
        }
        let payload = send_payload(id, &going.text, &going.mentions, &there);
        let rooms = &mut self.crew_ui.rooms;
        let resent = rooms.sent_as(fingerprint("crew_group_send", &payload), now_ms()).is_some();
        rooms.group_mut(id).resent = resent;
        self.room_command("crew_group_send", payload, RoomCall::Send(id.to_owned()));
    }

    fn send_file(&mut self, id: &str, staged: String, file: &str) {
        let found = self.group_attachments(id).iter().find(|a| a.id() == staged).and_then(content);
        let Some((name, mime, data)) = found else {
            log::warn!("[crew.rooms] a file for group {id} is not in the box any more");
            self.crew_ui.rooms.group_mut(id).stop_sending(NOT_SENT.to_owned());
            return;
        };
        let payload = json!({"groupId": id, "fileId": file, "name": name, "mimeType": mime, "data": data});
        log::info!("[crew.rooms] file {file} goes to group {id}");
        let call = RoomCall::File(id.to_owned(), staged);
        self.raw_call_with("crew_group_file", payload, |_| Pending::Crew(Call::Room(call, 0)));
    }

    /// The host has the file, or does not.
    pub(super) fn group_file_sent(&mut self, id: &str, staged: &str, result: Result<Option<Value>, WsError>) {
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else { return };
        if room.outbox.going.is_none() {
            return;
        }
        match result {
            Ok(_) => {
                if let Some(file) = room.outbox.ids.get_mut(staged) {
                    file.is_there = true;
                }
                self.send_next(id);
            }
            Err(e) => {
                let is_older = unknown(&e);
                room.room.takes_files &= !is_older;
                room.stop_sending(if is_older { ONLY_WORDS.to_owned() } else { words_or(&e, NOT_SENT) });
                self.note_view_only(&e);
            }
        }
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

    /// A message is back in the box, and its files with it when they are still on this device.
    pub(super) fn put_group_files_back(&mut self, id: &str, message: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        match room.outbox.last.take_if(|last| last.0 == message) {
            Some((_, files)) => self.restage(&Host::Group(id.to_owned()), files),
            None => room.note = Some(ADD_AGAIN),
        }
    }

    /// The group is deleted, and what waited in its box with it.
    pub(super) fn forget_group_files(&mut self, id: &str) {
        let host = Host::Group(id.to_owned());
        self.invalidate_pending_attach_reads(&host);
        self.cleanup_draft_attachments(&host);
        self.session.composer.drafts.remove(&host);
    }

    /// Open a file of the conversation under its message, or close it.
    pub(super) fn press_group_file(&mut self, group: &str, file: &str) {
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
mod tests;
