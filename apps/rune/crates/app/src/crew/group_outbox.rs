//! A message of a group on its way to the host. Its files go ahead of it, one after the other and
//! each in parts, under ids that are made here; the words go last, so nobody is asked about a file
//! that is not there. A file keeps its id until its message is in the group, so what is sent again
//! is stored once.
//!
//! A part goes once the one before it is answered, and begins where the host says it is. When the
//! link drops, the part that waited is asked again on the next one, and the send goes on from
//! there.

use std::borrow::Cow;
use std::collections::BTreeMap;

use model::crew_box_words::ONLY_WORDS;
use model::crew_group_files as files;
use model::crew_via::{Reply, split};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::composer::Attachment;
use ui::composer::attach::{base64_bytes, humanize_name};
use ui::overlay::ToastKind;

use super::members::Call;
use super::rooms::{GroupRoom, NOT_ANSWERED, RoomCall, unknown, words_or};
use super::routine_commands::fingerprint;
use crate::State;
use crate::composer::Host;
use crate::ids::{now_ms, uuid};
use crate::sync::{CLOSED, Pending};

#[path = "group_press.rs"]
mod press;
pub(crate) use press::Press;

const NOT_SENT: &str = "Your message was not sent. Try again.";
/// The most bytes of a file in one request. It divides by three, so a part of a file is a part of
/// its base64 too.
const PART: usize = 524_286;
/// How many answers may bring a file no further. The next one ends the send.
const TRIES: u8 = 5;
/// How many seconds a send takes before the box says how far it is and Send becomes Stop. Most
/// files are there by then, so nothing flashes, and it is longer than a double press on Send.
const QUIET: f64 = 0.6;
/// For how many seconds after Stop a press on Send counts as the second half of a double press.
const DOUBLE: f64 = 0.4;

/// The files of one group's box on their way out.
#[derive(Default)]
pub(super) struct Outbox {
    /// What each staged file is on the host, by its id here.
    ids: BTreeMap<String, HostFile>,
    pub(super) going: Option<Going>,
    /// The number of the last part that went out. An answer to an earlier one is too late.
    asked: u64,
    /// When Stop was last pressed.
    stopped_at: Option<f64>,
    /// The files of the last message from here, by its id, while it can still come back.
    pub(super) last: Option<(String, Vec<Attachment>)>,
    /// Presses on a card whose answer went with the link (`group_press`).
    lost: Vec<Press>,
}

struct HostFile {
    id: String,
    /// How many of its bytes the host has, from the start.
    received: usize,
    is_there: bool,
    /// Answers that brought it no further.
    stuck: u8,
}

/// A message as it was when Send was pressed.
pub(super) struct Going {
    text: String,
    mentions: Vec<String>,
    new_topic: bool,
    /// An AI wrote something of it.
    of_ai: bool,
    files: Vec<GoingFile>,
    at: At,
    since: f64,
    /// It takes long enough to say so ([`QUIET`]).
    shows: bool,
}

/// What stands in strips over the words of a message, and goes out with it.
#[derive(Default)]
pub(super) struct GoesWith {
    answers: Option<Reply>,
    new_topic: bool,
}

struct GoingFile {
    /// Its id here.
    staged: String,
    name: String,
    size: usize,
}

/// What a message waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// The answer to a part, by its number.
    Part(u64),
    /// The answer to the message itself.
    Message,
    /// The link dropped under one of those, and the next one goes on.
    Lost,
}

/// What `crew_group_send` takes. `files` are ids of files the host has. `of_ai` when the words, or some
/// of them, are not the person's own.
pub(super) fn send_payload(group: &str, text: &str, mentions: &[String], files: &[String], new_topic: bool, of_ai: bool) -> Value {
    let mut payload = json!({"groupId": group, "text": text, "mentions": mentions});
    // An older host turns down a field it does not know.
    if !files.is_empty() {
        payload["files"] = json!(files);
    }
    if new_topic {
        payload["newTopic"] = json!(true);
    }
    if of_ai {
        payload["writtenBy"] = json!("ai");
    }
    payload
}

impl HostFile {
    fn new() -> Self {
        Self { id: uuid(), received: 0, is_there: false, stuck: 0 }
    }
}

impl Outbox {
    fn is_there(&self, staged: &str) -> bool {
        self.ids.get(staged).is_some_and(|file| file.is_there)
    }

    /// Nothing goes out any more. Answers the files that did.
    pub(super) fn end(&mut self) -> Vec<String> {
        self.going.take().into_iter().flat_map(|going| going.files).map(|file| file.staged).collect()
    }

    /// What the message on its way answers, and whether it begins a new topic.
    pub(super) fn goes_with(&self) -> GoesWith {
        let going = self.going.as_ref();
        going.map(|going| GoesWith { answers: split(&going.text).0, new_topic: going.new_topic }).unwrap_or_default()
    }

    /// The host does not have what was sent. Every file goes again, as a new one.
    pub(super) fn start_over(&mut self) {
        self.ids.clear();
    }

    /// These files left the host with their message. True when that message still waits here for
    /// its answer.
    pub(super) fn forget(&mut self, gone: &[String]) -> bool {
        if !self.ids.values().any(|file| gone.contains(&file.id)) {
            return false;
        }
        self.start_over();
        self.going.is_some()
    }

    /// The first file the host does not have whole.
    fn next_file(&self) -> Option<(usize, &GoingFile)> {
        let going = self.going.as_ref()?;
        going.files.iter().enumerate().find(|(_, file)| !self.is_there(&file.staged))
    }

    /// How much of what goes out the host has, in percent.
    fn percent(&self, files: &[GoingFile]) -> usize {
        let all: usize = files.iter().map(|file| file.size).sum();
        let has = |file: &GoingFile| match self.ids.get(&file.staged) {
            Some(there) if there.is_there => file.size,
            Some(coming) => coming.received.min(file.size),
            None => 0,
        };
        (files.iter().map(has).sum::<usize>() * 100).checked_div(all).unwrap_or(0)
    }

    /// The link dropped under a message with files, which goes on by itself. One without files is
    /// for the person to send again.
    pub(super) fn lose(&mut self) -> bool {
        let Some(going) = self.going.as_mut().filter(|going| !going.files.is_empty()) else { return false };
        going.at = At::Lost;
        true
    }

    /// The host's answer to a part of `staged`. False when it makes no sense to go on.
    fn answered(&mut self, staged: &str, answer: &Value) -> bool {
        let Some(file) = self.ids.get_mut(staged) else { return false };
        if answer.get("file").is_some_and(Value::is_object) {
            file.is_there = true;
            return true;
        }
        let received = answer.get("received").and_then(Value::as_u64).and_then(|bytes| usize::try_from(bytes).ok());
        let Some(received) = received else { return false };
        if received <= file.received {
            file.stuck += 1;
        }
        file.received = received;
        file.stuck < TRIES
    }
}

/// A notice that a message did not go, while its group was not on screen.
pub(super) struct NotSent {
    toast: u64,
    group: String,
}

impl GroupRoom {
    /// A message went out with these. What was asked for since then stays.
    pub(super) fn let_go(&mut self, with: &GoesWith) {
        self.reply.take_if(|to| Some(&to.quote) == with.answers.as_ref());
        self.new_topic &= !with.new_topic;
    }

    pub(super) fn stop_sending(&mut self, why: String) {
        self.sending = None;
        self.outbox.going = None;
        self.error = Some(why);
    }

    /// The link was replaced. A part on the old one is never answered; the message is.
    pub(super) fn relink_outbox(&mut self) {
        if matches!(self.outbox.going, Some(Going { at: At::Part(_), .. })) {
            self.outbox.lose();
        }
    }

    /// The files of the last message are kept only while it can come back.
    pub(super) fn let_files_go(&mut self) {
        // Another request can be the newest while the message still waits for its turn.
        let is_over = |last: &(String, Vec<Attachment>)| !self.room.turns().any(|turn| turn.open() && turn.request_id == last.0);
        if self.taking.is_none() && self.outbox.last.as_ref().is_some_and(is_over) {
            self.outbox.last = None;
        }
    }

    /// What the line under the box says while files go out.
    pub(super) fn sending_files(&self) -> Option<String> {
        let going = self.outbox.going.as_ref().filter(|going| going.shows)?;
        if going.at == At::Lost {
            return Some(files::WAITS.to_owned());
        }
        let last = going.files.len().checked_sub(1)?;
        let (at, file) = self.outbox.next_file().unwrap_or((last, &going.files[last]));
        Some(files::sending(&humanize_name(&file.name), at + 1, last + 1, self.outbox.percent(&going.files)))
    }

    /// Send is Stop. Once the message itself is on its way it cannot be stopped any more, only
    /// taken back.
    pub(super) fn can_stop_sending(&self) -> bool {
        self.outbox.going.as_ref().is_some_and(|going| going.shows) && self.outbox.next_file().is_some()
    }
}

/// A part of a staged file as the host takes it.
struct Part<'a> {
    name: &'a str,
    mime_type: &'a str,
    /// Of the whole file.
    size: usize,
    /// In base64.
    data: Cow<'a, str>,
}

/// The part of `staged` that begins at `from`, which divides by three.
fn part(staged: &Attachment, from: usize) -> Option<Part<'_>> {
    match staged {
        Attachment::Image { name, mime_type, base64, .. } => {
            let at = from / 3 * 4;
            let end = (at + PART / 3 * 4).min(base64.len());
            let data = Cow::Borrowed(base64.get(at..end).unwrap_or_default());
            Some(Part { name, mime_type, size: base64_bytes(base64), data })
        }
        Attachment::FileEmbed { name, mime_type, text, .. } => {
            let bytes = text.as_bytes();
            let end = (from + PART).min(bytes.len());
            let data = Cow::Owned(ui::composer::base64(bytes.get(from..end).unwrap_or_default()));
            Some(Part { name, mime_type, size: bytes.len(), data })
        }
        // A path of this device, which a group is never given (`attaches_by_path`).
        Attachment::FileRef { .. } => None,
    }
}

impl State {
    /// The attachment is part of the message that goes out now.
    pub(crate) fn group_file_goes_out(&self, host: &Host, n: usize) -> bool {
        let Host::Group(id) = host else { return false };
        let going = self.crew_ui.rooms.group(id).and_then(|room| room.outbox.going.as_ref());
        let staged = self.group_attachments(id).get(n);
        going.zip(staged).is_some_and(|(going, staged)| going.files.iter().any(|file| file.staged == staged.id()))
    }

    /// Send a message with what waits in the box.
    pub(super) fn send_with_files(&mut self, id: &str, text: String, mentions: Vec<String>) {
        let file = |staged: &Attachment| GoingFile {
            staged: staged.id().to_owned(),
            name: staged.name().to_owned(),
            size: staged.size().unwrap_or(0),
        };
        let files = self.group_attachments(id).iter().map(file).collect();
        let new_topic = self.topic_next(&Host::Group(id.to_owned()));
        let of_ai = self.crew_ui.rooms.group(id).is_some_and(|room| room.is_of_ai(&text));
        let going = Going { text, mentions, new_topic, of_ai, files, at: At::Message, since: self.now, shows: false };
        self.crew_ui.rooms.group_mut(id).outbox.going = Some(going);
        self.send_next(id);
    }

    /// The next part, or the message once the host has every file.
    fn send_next(&mut self, id: &str) {
        let next = self.crew_ui.rooms.group_mut(id).outbox.next_file().map(|(_, file)| file.staged.clone());
        match next {
            Some(staged) => self.send_part(id, staged),
            None => self.send_words(id),
        }
    }

    fn send_part(&mut self, id: &str, staged: String) {
        let outbox = &mut self.crew_ui.rooms.group_mut(id).outbox;
        let file = outbox.ids.entry(staged.clone()).or_insert_with(HostFile::new);
        let (file, from) = (file.id.clone(), file.received / 3 * 3);
        let found = self.group_attachments(id).iter().find(|a| a.id() == staged);
        let Some(part) = found.and_then(|staged| part(staged, from)) else {
            log::warn!("[crew.rooms] a file for group {id} is not in the box any more");
            self.group_send_failed(id, NOT_SENT.to_owned());
            return;
        };
        log::info!("[crew.rooms] file {file} goes to group {id} from byte {from} of {}", part.size);
        let payload = json!({
            "groupId": id, "fileId": file, "name": part.name, "mimeType": part.mime_type,
            "size": part.size, "offset": from, "data": part.data,
        });
        let outbox = &mut self.crew_ui.rooms.group_mut(id).outbox;
        outbox.asked += 1;
        let part = outbox.asked;
        if let Some(going) = &mut outbox.going {
            going.at = At::Part(part);
        }
        let call = RoomCall::File { group: id.to_owned(), staged, part };
        self.raw_call_with("crew_group_file", payload, |_| Pending::Crew(Call::Room(call, 0)));
    }

    fn send_words(&mut self, id: &str) {
        let outbox = &mut self.crew_ui.rooms.group_mut(id).outbox;
        let Some(going) = &mut outbox.going else { return };
        let was_lost = std::mem::replace(&mut going.at, At::Message) == At::Lost;
        let there: Vec<String> =
            going.files.iter().filter_map(|file| outbox.ids.get(&file.staged)).map(|file| file.id.clone()).collect();
        let payload = send_payload(id, &going.text, &going.mentions, &there, going.new_topic, going.of_ai);
        let rooms = &mut self.crew_ui.rooms;
        let resent = rooms.sent_as(fingerprint("crew_group_send", &payload), now_ms()).is_some();
        // The host may have forgotten the command by now, and would post the message twice.
        if was_lost && !resent {
            self.group_send_failed(id, NOT_ANSWERED.to_owned());
            return;
        }
        rooms.group_mut(id).resent = resent;
        self.room_command("crew_group_send", payload, RoomCall::Send(id.to_owned()));
    }

    /// Stop was pressed while files go out. No more of them goes, and the box stays as it is. What
    /// the host has of them waits there for the next Send.
    pub(super) fn stop_group_files(&mut self, id: &str) {
        let now = self.now;
        let room = self.crew_ui.rooms.group_mut(id);
        if !room.can_stop_sending() {
            return;
        }
        log::info!("[crew.rooms] a message for group {id} was stopped on its way");
        room.sending = None;
        room.outbox.going = None;
        room.outbox.stopped_at = Some(now);
    }

    /// A press on Send that came with one on Stop, in the same place.
    pub(super) fn group_send_was_stop(&self, id: &str) -> bool {
        let stopped = self.crew_ui.rooms.group(id).and_then(|room| room.outbox.stopped_at);
        stopped.is_some_and(|at| self.now - at < DOUBLE)
    }

    /// The host has a part, or does not.
    pub(super) fn group_part_sent(&mut self, id: &str, staged: &str, part: u64, result: Result<Option<Value>, WsError>) {
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else { return };
        if room.outbox.going.as_ref().is_none_or(|going| going.at != At::Part(part)) {
            return;
        }
        match result {
            Ok(value) => {
                if room.outbox.answered(staged, &value.unwrap_or_default()) {
                    self.send_next(id);
                } else {
                    log::warn!("[crew.rooms] a file for group {id} comes no further");
                    self.group_send_failed(id, NOT_SENT.to_owned());
                }
            }
            Err(e) if e.code == CLOSED => {
                room.outbox.lose();
            }
            Err(e) => {
                let is_older = unknown(&e);
                room.room.takes_files &= !is_older;
                if e.code == "CREW_FILE_NOT_FOUND" {
                    room.outbox.start_over();
                }
                self.group_send_failed(id, if is_older { ONLY_WORDS.to_owned() } else { words_or(&e, NOT_SENT) });
                self.note_view_only(&e);
            }
        }
    }

    /// A message did not go, and stays in the box. The box says why, and a notice does when the
    /// group is not on screen.
    pub(super) fn group_send_failed(&mut self, id: &str, why: String) {
        self.crew_ui.rooms.group_mut(id).stop_sending(why.clone());
        self.say_not_sent(id, &why);
    }

    fn say_not_sent(&mut self, id: &str, why: &str) {
        if self.groups_on_screen().iter().any(|shown| shown == id) {
            return;
        }
        let Some(group) = self.shown_group(id) else { return };
        let title = format!("Your message to {} was not sent", group.name);
        let toast = self.toasts.push(self.now, ToastKind::Error, title, Some(why));
        self.toasts.stick(toast);
        self.toasts.action(toast, "Open");
        self.crew_ui.rooms.not_sent.push(NotSent { toast, group: id.to_owned() });
    }

    /// A notice's button was pressed. It opens the group when the notice is one of these.
    pub(crate) fn run_group_not_sent(&mut self, toast: u64) {
        let notices = &self.crew_ui.rooms.not_sent;
        let Some(id) = notices.iter().find(|notice| notice.toast == toast).map(|notice| notice.group.clone()) else { return };
        self.route = crate::Route::Workspace;
        self.open_group_here(&id);
        self.forget_group_not_sent(|group| group == id);
    }

    /// The notices about these groups go.
    pub(super) fn forget_group_not_sent(&mut self, of: impl Fn(&str) -> bool) {
        let notices = std::mem::take(&mut self.crew_ui.rooms.not_sent);
        let (gone, stay): (Vec<_>, Vec<_>) = notices.into_iter().partition(|notice| of(&notice.group));
        self.crew_ui.rooms.not_sent = stay;
        for notice in gone {
            self.toasts.dismiss(notice.toast);
        }
    }

    /// Files wait in the box of a group, or over it to be put back. They are on this device only, for as long as the app runs.
    pub(super) fn group_files_wait(&self) -> bool {
        let here = |host: &Host| matches!(host, Host::Group(id) if self.shown_group(id).is_some());
        let is_back = self.crew_ui.rooms.groups.iter().any(|(id, room)| !room.back_files.is_empty() && self.shown_group(id).is_some());
        is_back || self.session.composer.drafts.iter().any(|(host, draft)| !draft.attachments.is_empty() && here(host))
    }

    /// Go on with what the last link dropped, each send once, and say of a send that takes a while
    /// how far it is. The time is when the next one is due for that.
    pub(crate) fn crew_outbox_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        if !self.crew_ui.rooms.not_sent.is_empty() {
            let shown = self.groups_on_screen();
            self.forget_group_not_sent(|group| shown.iter().any(|id| id == group));
        }
        let mut changed = false;
        let mut due: Option<f64> = None;
        for going in self.crew_ui.rooms.groups.values_mut().filter_map(|room| room.outbox.going.as_mut()) {
            if going.shows || going.files.is_empty() {
                continue;
            }
            let at = going.since + QUIET;
            if now >= at {
                going.shows = true;
                changed = true;
            } else {
                due = Some(due.map_or(at, |due| due.min(at)));
            }
        }
        if self.session.status != client::link::Status::Live || !self.crew.loaded {
            return (changed, due);
        }
        let is_lost = |room: &GroupRoom| matches!(room.outbox.going, Some(Going { at: At::Lost, .. }));
        let lost: Vec<String> =
            self.crew_ui.rooms.groups.iter().filter(|(_, room)| is_lost(room)).map(|(id, _)| id.clone()).collect();
        for id in &lost {
            log::info!("[crew.rooms] a message for group {id} goes on");
            self.send_next(id);
        }
        (changed | !lost.is_empty() | self.press_again(), due)
    }
}

#[cfg(test)]
#[path = "group_outbox_tests.rs"]
mod tests;
