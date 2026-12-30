//! Group conversations in the app: the lazy watches, older pages, and every host command a
//! group's page sends. The host owns the conversation; a command's reply or the next watch frame
//! is what changes it.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::CrewMemberView;
use model::crew_box_words::{NAME_SOMEBODY, ONLY_WORDS, TAKEN_ELSEWHERE};
use model::crew_group_files::{self as files, MAX_FILES};
use model::crew_groups::CrewGroupView;
use model::crew_groups_told::{self, Told};
use model::crew_mentions;
use model::crew_requests::unknown_command;
use model::crew_rooms::{self, GROUPS_SCOPE, MAX_MENTIONS, MAX_TEXT_BYTES, Room, Step, Turn};
use model::crew_routines::Status;
use model::crew_talks::Talk;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};
use ui::composer::Attachment;

use super::group_files::Opened;
use super::group_outbox::{NotSent, Outbox};
use super::members::Call;
use super::routine_commands::{RETRY_MS, fingerprint};
use super::take_back::{Kept, Taking};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// How many entries one older page has.
const PAGE: u32 = 50;
/// How many reads of tool steps run at once.
const STEP_READS: usize = 4;
/// How often a turn's steps are asked for before the page shows none.
const STEP_TRIES: u8 = 3;
/// How long after a failed read of steps the next one is, times the tries so far.
const STEP_RETRY_MS: f64 = 5_000.0;
pub(super) const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";

/// What a request about a group is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RoomCall {
    Older { group: String, before: i64 },
    Steps { group: String, turn: String, rev: i64 },
    /// The saved draft of a group's box, with the number of the read.
    DraftRead(String, u64),
    DraftWritten(String),
    Send(String),
    /// The message of a press on an answer (`skill_press`).
    Taught(String),
    /// A part of a file goes ahead of its message: the staged file by its id here, and the number
    /// of the part.
    File { group: String, staged: String, part: u64 },
    Act(String, Act),
    /// The group was read up to `rev` (`group_read`).
    Read { group: String, rev: i64 },
    /// A person saw what was written in Telegram there (`unseen`).
    Seen { talk: Talk, rev: i64, tries: usize },
    /// Take a message back that nobody has read (`take_back`).
    TakeBack { group: String, message: String },
}

/// What a person does to a turn, or to a whole request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Stop,
    /// Stop work on a message that stays, and put its words back in the box.
    StopAndEdit,
    Retry,
    Continue,
}

/// What a turn did in the member's chat, as far as it was read.
#[derive(Default)]
pub(crate) struct Steps {
    pub rows: Vec<Step>,
    reading: bool,
    /// The turn's `rev` when they were last read.
    read: Option<i64>,
    /// Reads that failed since the last good one, and when the next may go.
    failed: u8,
    again_at: f64,
}

impl Steps {
    /// Nothing was read yet, or the turn has changed since.
    fn due(&self, rev: i64, now: f64) -> bool {
        self.read != Some(rev) && !self.reading && self.failed < STEP_TRIES && now >= self.again_at
    }

    /// What was read stays until a newer read is here.
    fn read_again(&mut self) {
        self.read = None;
        self.failed = 0;
        self.again_at = 0.0;
    }
}

/// One group's conversation and what is open or half typed in it.
pub(crate) struct GroupRoom {
    pub room: Room,
    pub status: Status,
    /// The newest page came over this link, so what is not here is not in the group.
    pub(super) fresh: bool,
    /// How the words of its turns come in (`live_words`).
    pub(super) pulses: super::live_words::Pulses,
    /// The `before` of the older page on the wire.
    older: Option<i64>,
    pub older_failed: bool,
    pub draft: TextEdit,
    /// Which message it answers.
    pub(super) reply: Option<super::reply::ToOne>,
    /// It begins a new topic (`new_topic`).
    pub(super) new_topic: bool,
    /// The draft as this device's store has it (`group_drafts`).
    pub(super) saved: crate::composer_drafts::Saved,
    /// The person's earlier messages, while Arrow Up walks them (`group_history`).
    pub(super) browse: crate::composer_keys::Browse,
    /// The draft as it went to the host, until the host answers.
    pub(super) sending: Option<String>,
    /// The same message went out before, and the host never answered.
    pub(super) resent: bool,
    /// It on its way, with its files (`group_outbox`).
    pub(super) outbox: Outbox,
    /// The message somebody wants back (`take_back`), and the one that could not be.
    pub(super) taking: Option<Taking>,
    pub(super) kept: Option<Kept>,
    /// Words of a message that is back, while the field has others in it.
    pub(super) back: Option<String>,
    /// A new topic was to begin with it.
    pub(super) back_topic: bool,
    /// Its files. They are on this device only, and not saved.
    pub(super) back_files: Vec<Attachment>,
    /// Why the last message was not taken.
    pub error: Option<String>,
    /// What became of a file that was offered. Said until the draft changes.
    pub note: Option<&'static str>,
    /// The files opened in the conversation, by id.
    pub(super) opened: BTreeMap<String, Opened>,
    /// Hand-offs open in a plan card, by turn id.
    pub open_rows: BTreeSet<String>,
    /// Limit turns whose chain of hand-offs is open.
    pub open_chains: BTreeSet<String>,
    steps: BTreeMap<String, Steps>,
    /// The highlighted row of the @ menu.
    pub highlight: usize,
    /// The @ whose menu Escape closed.
    pub dismissed: Option<usize>,
}

impl Default for GroupRoom {
    fn default() -> Self {
        Self {
            room: Room::default(),
            status: Status::Loading,
            fresh: false,
            pulses: Default::default(),
            older: None,
            older_failed: false,
            draft: TextEdit::new("").rich(),
            reply: None,
            new_topic: false,
            saved: Default::default(),
            browse: Default::default(),
            sending: None,
            resent: false,
            outbox: Outbox::default(),
            taking: None,
            kept: None,
            back: None,
            back_topic: false,
            back_files: Vec::new(),
            error: None,
            note: None,
            opened: BTreeMap::new(),
            open_rows: BTreeSet::new(),
            open_chains: BTreeSet::new(),
            steps: BTreeMap::new(),
            highlight: 0,
            dismissed: None,
        }
    }
}

impl GroupRoom {
    pub fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    pub fn reading_older(&self) -> bool {
        self.older.is_some()
    }

    /// Open or close a hand-off's row. Opening reads its steps again: a member goes on with a turn
    /// that is done when a sub-agent reports.
    pub fn toggle_row(&mut self, turn: &str) {
        if self.open_rows.remove(turn) {
            return;
        }
        self.open_rows.insert(turn.to_owned());
        if let Some(steps) = self.steps.get_mut(turn) {
            steps.read_again();
        }
    }

    pub fn steps(&self, turn: &str) -> &[Step] {
        self.steps.get(turn).map_or(&[], |steps| steps.rows.as_slice())
    }
}

#[derive(Default)]
pub(crate) struct RoomsUi {
    pub(super) groups: BTreeMap<String, GroupRoom>,
    /// The groups this link watches.
    watching: BTreeSet<String>,
    /// This link watches how busy the groups are.
    watching_all: bool,
    /// How busy each group is, when somebody last wrote there, and whether the talk is long.
    told: BTreeMap<String, Told>,
    /// This host has no group conversations.
    pub unsupported: bool,
    /// This host does not list a turn's steps.
    no_steps: bool,
    /// How far each group was read.
    pub(super) reads: super::group_read::GroupReads,
    pub(crate) looks: super::unseen::Looks,
    /// Commands on the wire, by fingerprint.
    busy: BTreeSet<u64>,
    /// The command id each action went out with, until the host answers it.
    pub(super) commands: BTreeMap<u64, (String, f64)>,
    /// The last question answered here, by turn: its id and the answer in words.
    pub(super) answered: BTreeMap<String, (String, String)>,
    /// What the notices about messages that did not go are for (`group_outbox`).
    pub(super) not_sent: Vec<NotSent>,
    /// The element that holds its place while an older page goes in above it.
    keep: Option<String>,
    /// The teammate's chat open over a group's conversation (`work_view`).
    pub(super) work: Option<super::work_view::Work>,
    /// Takes a key press that lands after its field closed.
    scratch: TextEdit,
}

impl RoomsUi {
    /// A group message is on its way, or typed and not in this device's store yet.
    pub fn unsaved(&self) -> bool {
        let waits = |group: &GroupRoom| group.saved.add.is_some() || group.has_words() && !group.draft_is_saved();
        self.groups.values().any(|group| group.is_sending() || waits(group))
    }

    /// The link is back. What was written meanwhile is on its way.
    pub fn link_back(&mut self) {
        self.looks.link_back();
        self.groups.values_mut().for_each(|group| group.fresh = false);
    }

    /// The link was replaced. A read on the old one never answers.
    pub fn relink(&mut self) {
        self.ask_afresh();
        self.reads.relink();
        self.looks.relink();
        for group in self.groups.values_mut() {
            group.older = None;
            group.fresh = false;
            group.relink_draft();
            group.relink_outbox();
            group.opened.retain(|_, opened| !matches!(opened, Opened::Reading));
            if group.status != Status::Ready {
                group.status = Status::Loading;
            }
            for steps in group.steps.values_mut() {
                steps.reading = false;
                steps.failed = 0;
                steps.again_at = 0.0;
            }
        }
    }

    /// Watch again, and forget what the host could not do.
    fn ask_afresh(&mut self) {
        self.watching.clear();
        self.watching_all = false;
        self.unsupported = false;
        self.no_steps = false;
    }

    pub fn group(&self, id: &str) -> Option<&GroupRoom> {
        self.groups.get(id)
    }

    pub fn group_mut(&mut self, id: &str) -> &mut GroupRoom {
        self.groups.entry(id.to_owned()).or_default()
    }

    /// Whether what is here of a group's conversation is kept up to date.
    pub fn follows(&self, id: &str) -> bool {
        self.watching.contains(id)
    }

    /// The group whose conversation has a turn, among those that were read.
    pub fn group_of(&self, turn: &str) -> Option<&str> {
        let mut groups = self.groups.iter().filter(|(id, _)| !super::handoffs::is_own_room(id));
        groups.find(|(_, held)| held.room.turn(turn).is_some()).map(|(id, _)| id.as_str())
    }

    /// When somebody last wrote in a group. None for an empty one.
    pub fn last_at(&self, group: &str) -> Option<i64> {
        self.told.get(group).map(|told| told.last_at).filter(|at| *at > 0)
    }

    /// How many turns of a group run now.
    pub fn running(&self, group: &str) -> u32 {
        self.told.get(group).map_or(0, |told| told.running)
    }

    pub(super) fn is_long(&self, group: &str) -> bool {
        self.told.get(group).is_some_and(|told| told.is_long)
    }

    /// The message that began the newest topic of a group.
    pub(super) fn topic(&self, group: &str) -> Option<&str> {
        self.told.get(group)?.topic.as_deref()
    }

    pub(super) fn busy(&self, kind: &str, payload: &Value) -> bool {
        self.busy.contains(&fingerprint(kind, payload))
    }

    /// The id a command went out with while the host may still know it.
    pub(super) fn sent_as(&self, print: u64, now: f64) -> Option<&String> {
        self.commands.get(&print).filter(|(_, at)| now - at < RETRY_MS).map(|(id, _)| id)
    }
}

/// The host does not have the command or the watch.
pub(super) fn unknown(error: &WsError) -> bool {
    error.code == "unsupported" || unknown_command(&error.code, &error.message)
}

/// Under a title that says what did not happen.
pub(super) fn words(error: &WsError) -> String {
    words_or(error, "Try again.")
}

/// `else_` for an error this client has no words for. What the host says of that one is for the log.
pub(super) fn words_or(error: &WsError, else_: &str) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "forbidden" => "This device can only look.".to_owned(),
        "CREW_GROUP_NEEDS_MENTION" => format!("Nobody got this. {NAME_SOMEBODY}"),
        "CREW_GROUP_ARCHIVED" => "This group is archived. Bring it back to write here.".to_owned(),
        "CREW_ROOMS_UNAVAILABLE" => "Group messages can't be read or written on your computer right now.".to_owned(),
        "CREW_FILE_NOT_FOUND" => "The files did not arrive. Send it again.".to_owned(),
        "CREW_WRITE_FAILED" => "Your computer couldn't save it. Its disk may be full.".to_owned(),
        "CREW_TURN_STATE" => "It has changed since. Look at it again.".to_owned(),
        _ => {
            log::warn!("[crew.rooms] {}: {}", error.code, error.message);
            else_.to_owned()
        }
    }
}

impl Act {
    pub(super) fn kind(self) -> &'static str {
        match self {
            Act::Stop | Act::StopAndEdit => "crew_turn_stop",
            Act::Retry => "crew_turn_retry",
            Act::Continue => "crew_turn_continue",
        }
    }

    fn refused(self) -> &'static str {
        match self {
            Act::Stop | Act::StopAndEdit => "Could not stop it",
            Act::Retry => "Could not try again",
            Act::Continue => "Could not let them go on",
        }
    }
}

impl State {
    /// Watch what is on screen and every group tab in Code, once per link, and read the steps of the
    /// turns shown in detail. Boot never watches a group.
    pub(crate) fn crew_rooms_tick(&mut self) -> bool {
        if self.session.status != client::link::Status::Live {
            // The host may come back newer. The client does not repeat a watch the host does not know.
            let rooms = &mut self.crew_ui.rooms;
            let lacks = rooms.unsupported || rooms.no_steps;
            if lacks {
                rooms.ask_afresh();
            }
            return lacks;
        }
        if !self.crew.loaded {
            return false;
        }
        // Code's rail has the groups on every page, and Crew's page there has the hand-offs too.
        let home = || self.code_home_on();
        let listed = self.in_crew() || !self.crew.groups.is_empty() || home();
        if !self.crew_ui.rooms.watching_all && listed && self.crew_hands_off() {
            self.crew_ui.rooms.watching_all = true;
            self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: GROUPS_SCOPE.to_owned() });
        }
        let followed = self.groups_followed();
        let mut changed = false;
        if self.crew_ui.rooms.watching != followed {
            let before = std::mem::replace(&mut self.crew_ui.rooms.watching, followed.clone());
            for closed in before.difference(&followed) {
                self.crew_ui.rooms.group_mut(closed).pulses.forget();
                self.send(client::ws::Command::Unwatch { watch: WsWatchName::Crew, scope: crew_rooms::scope(closed) });
            }
            for id in followed.difference(&before) {
                log::info!("[crew.rooms] watching group {id}");
                self.crew_ui.rooms.reads.watched(id);
                let group = self.crew_ui.rooms.group_mut(id);
                if !matches!(group.status, Status::Ready | Status::Loading) {
                    group.status = Status::Loading;
                }
                self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: crew_rooms::scope(id) });
            }
            changed = true;
        }
        changed |= self.hand_offs_tick();
        let shown = self.groups_on_screen();
        for id in &shown {
            self.read_shown_steps(id, self.crew.detailed);
        }
        if let Some(own) = self.own_chat_on_screen().map(super::handoffs::own_room) {
            self.read_shown_steps(&own, false);
        }
        changed
    }

    /// Members hand work to each other in a group, and without one when there are two.
    pub(super) fn crew_hands_off(&self) -> bool {
        !self.crew.groups.is_empty() || self.crew.members.len() > 1
    }

    /// Ask again for a conversation that could not be read.
    pub(crate) fn reload_room(&mut self, id: &str) {
        if self.crew_ui.rooms.watching.remove(id) {
            self.send(client::ws::Command::Unwatch { watch: WsWatchName::Crew, scope: crew_rooms::scope(id) });
        }
        self.crew_ui.rooms.group_mut(id).status = Status::Loading;
    }

    /// The `groups` scope: which groups work now.
    pub(crate) fn crew_rooms_activity(&mut self, value: &Value) {
        self.crew_ui.rooms.reads.told(value);
        self.crew_ui.rooms.looks.told(value);
        self.crew_ui.rooms.told = crew_groups_told::read(value).into_iter().map(|told| (told.group_id.clone(), told)).collect();
        self.hand_offs_changed(value);
        self.group_runs_ended(value);
    }

    /// A frame of one group's conversation: its newest page, or with `delta` what changed.
    pub(crate) fn crew_room_watched(&mut self, scope: &str, value: &Value, delta: bool) {
        let Some(id) = crew_rooms::scope_group(scope) else { return };
        let rooms = &mut self.crew_ui.rooms;
        if value.get("entries").is_none() {
            // An older host answers a scope it does not know with the Crew view.
            log::warn!("[crew.rooms] the group frame has no entries; no group conversations here");
            rooms.unsupported = true;
            return;
        }
        if value.get("deleted").and_then(Value::as_bool) == Some(true) {
            log::info!("[crew.rooms] group {id} is deleted");
            self.forget_group_draft(id);
            self.forget_group_files(id);
            self.crew_ui.rooms.groups.remove(id);
            self.crew_ui.rooms.reads.forget(id);
            return;
        }
        rooms.unsupported = false;
        if !delta {
            rooms.reads.arrived(id);
        }
        let group = rooms.group_mut(id);
        let still = group.room.keeps_words();
        if delta {
            group.pulses.heard(value, still);
        } else {
            group.pulses.heard_all(value, still);
        }
        let gone = if delta {
            group.room.changed(value)
        } else {
            group.status = Status::Ready;
            group.fresh = true;
            group.room.newest(value)
        };
        self.messages_gone(id, gone);
        if !delta {
            self.settle_take_back(id);
        }
        self.crew_ui.rooms.group_mut(id).let_files_go();
    }

    pub(crate) fn crew_room_refused(&mut self, scope: &str, error: &WsError) {
        log::warn!("[crew.rooms] watch of {scope} refused: {}", error.code);
        let Some(id) = crew_rooms::scope_group(scope) else {
            return self.crew_ui.hand_offs.refused(unknown(error));
        };
        if unknown(error) {
            self.crew_ui.rooms.unsupported = true;
            return;
        }
        let group = self.crew_ui.rooms.group_mut(id);
        // What is on screen stays; the client asks again by itself.
        if group.status != Status::Ready {
            group.status = Status::Error(words_or(error, "Something went wrong on your computer."));
        }
    }

    /// Read the page before what is shown. True when a read began.
    pub(crate) fn read_older_messages(&mut self, id: &str) -> bool {
        let live = self.session.status == client::link::Status::Live;
        let group = self.crew_ui.rooms.group_mut(id);
        if !live || group.older.is_some() || !group.room.has_more {
            return false;
        }
        let Some(before) = group.room.oldest_seq() else { return false };
        group.older = Some(before);
        group.older_failed = false;
        let payload = json!({"groupId": id, "before": before, "limit": PAGE});
        let call = RoomCall::Older { group: id.to_owned(), before };
        self.raw_call_with("crew_group_messages", payload, |_| Pending::Crew(Call::Room(call, 0)));
        true
    }

    /// The steps of `every` turn, as a group shows them in Detailed, or only those of an open
    /// hand-off. Each is read when it shows, and again when its turn changed.
    fn read_shown_steps(&mut self, id: &str, every: bool) {
        let rooms = &mut self.crew_ui.rooms;
        if rooms.no_steps || rooms.unsupported {
            return;
        }
        let Some(group) = rooms.groups.get_mut(id) else { return };
        let free = STEP_READS.saturating_sub(group.steps.values().filter(|steps| steps.reading).count());
        let now = now_ms();
        let due = |turn: &&Turn| {
            turn.started_at.is_some()
                && (every || group.open_rows.contains(&turn.id))
                && group.steps.get(&turn.id).is_none_or(|steps| steps.due(turn.rev, now))
        };
        let reads: Vec<(String, i64)> =
            group.room.turns().filter(due).take(free).map(|turn| (turn.id.clone(), turn.rev)).collect();
        for (turn, _) in &reads {
            group.steps.entry(turn.clone()).or_default().reading = true;
        }
        for (turn, rev) in reads {
            let payload = json!({"turnId": turn});
            let call = RoomCall::Steps { group: id.to_owned(), turn, rev };
            self.raw_call_with("crew_turn_steps", payload, |_| Pending::Crew(Call::Room(call, 0)));
        }
    }

    /// Who answers in a group when nobody is mentioned, if that member is still here.
    pub(super) fn group_lead(&self, group: &CrewGroupView) -> Option<&CrewMemberView> {
        let lead = group.lead.as_ref().filter(|id| group.members.contains(id))?;
        self.crew.members.iter().find(|m| m.id == *lead)
    }

    /// The members a group has now, in its own order.
    pub(super) fn group_people(&self, group: &CrewGroupView) -> Vec<&CrewMemberView> {
        group.members.iter().filter_map(|id| self.crew.members.iter().find(|m| m.id == *id)).collect()
    }

    /// What is written and who it names.
    pub(crate) fn group_message(&self, group: &CrewGroupView) -> (String, Vec<String>) {
        let Some(room) = self.crew_ui.rooms.group(&group.id) else { return Default::default() };
        let picked: Vec<_> = room.draft.pills().map(|(range, id)| (range, id.to_owned())).collect();
        crew_mentions::message(&room.draft.text, &picked, &self.group_people(group))
    }

    /// Why this message cannot go, when there is one. An empty one needs no words.
    pub(crate) fn group_send_blocked(&self, group: &CrewGroupView, text: &str, mentions: &[String]) -> Option<String> {
        if let Some(why) = self.groups_locked() {
            return Some(why);
        }
        let has_files = !self.group_attachments(&group.id).is_empty();
        if text.is_empty() && !has_files {
            return Some(String::new());
        }
        let is_older = |room: &GroupRoom| room.room.loaded && !room.room.takes_files;
        if has_files && self.crew_ui.rooms.group(&group.id).is_some_and(is_older) {
            return Some(ONLY_WORDS.to_owned());
        }
        let over = self.group_files_for_next(&group.id).saturating_sub(MAX_FILES);
        if over > 0 {
            return Some(files::too_many(over));
        }
        if mentions.len() > MAX_MENTIONS {
            return Some(format!("Mention up to {MAX_MENTIONS} people in one message."));
        }
        if text.len() > MAX_TEXT_BYTES {
            return Some(format!("Too long by about {} letters. Shorten it to send.", text.len() - MAX_TEXT_BYTES));
        }
        (mentions.is_empty() && self.group_lead(group).is_none()).then(|| NAME_SOMEBODY.to_owned())
    }

    /// Send the draft. It stays in the field until the host took it. True when it went out.
    pub(crate) fn send_group_message(&mut self, id: &str) -> bool {
        let Some(group) = self.shown_group(id).filter(|group| !group.archived) else { return false };
        let (text, mentions) = self.group_letter(&group);
        if self.crew_ui.rooms.unsupported || self.group_send_blocked(&group, &text, &mentions).is_some() {
            return false;
        }
        let room = self.crew_ui.rooms.group_mut(id);
        if room.sending.is_some() {
            return false;
        }
        room.sending = Some(room.draft.text.clone());
        room.error = None;
        room.note = None;
        self.crew_ui.rooms.looks.person_is_here();
        self.forget_group_not_sent(|group| group == id);
        self.send_with_files(id, text, mentions);
        true
    }

    /// Stop, try again or go on with one turn.
    pub(crate) fn turn_act(&mut self, group: &str, turn: &str, act: Act) {
        if self.groups_locked().is_none() {
            self.room_command(act.kind(), json!({"turnId": turn}), RoomCall::Act(group.to_owned(), act));
        }
    }

    pub(super) fn turn_acting(&self, turn: &str, act: Act) -> bool {
        self.crew_ui.rooms.busy(act.kind(), &json!({"turnId": turn}))
    }

    pub(super) fn running_group_request(&self, id: &str) -> Option<String> {
        self.crew_ui.rooms.group(id)?.room.running_request().map(str::to_owned)
    }

    /// Send one command. The same one again while it is unanswered does nothing, and a retry
    /// after a dropped link reuses its command id, so the host runs it once.
    pub(super) fn room_command(&mut self, kind: &'static str, payload: Value, call: RoomCall) {
        self.room_command_as(fingerprint(kind, &payload), kind, payload, call);
    }

    /// The same, for a command that is another one than its words say. `print` tells which.
    pub(super) fn room_command_as(&mut self, print: u64, kind: &'static str, payload: Value, call: RoomCall) {
        let now = now_ms();
        let rooms = &mut self.crew_ui.rooms;
        if !rooms.busy.insert(print) {
            return;
        }
        let id = rooms.sent_as(print, now).cloned().unwrap_or_else(crate::ids::uuid);
        rooms.commands.insert(print, (id.clone(), now));
        log::info!("[crew.rooms] {kind}");
        self.raw_call_with_command_id(kind, payload, id, |_| Pending::Crew(Call::Room(call, print)));
    }

    /// Settle a request. `print` is a command's fingerprint.
    pub(crate) fn crew_room_reply(&mut self, call: RoomCall, print: u64, result: Result<Option<Value>, WsError>) {
        let closed = matches!(&result, Err(e) if e.code == CLOSED);
        if matches!(call, RoomCall::Send(_) | RoomCall::Taught(_) | RoomCall::Act(..) | RoomCall::TakeBack { .. }) {
            self.crew_ui.rooms.busy.remove(&print);
            // An unanswered command may have reached the host: its next try is the same command.
            if !closed {
                self.crew_ui.rooms.commands.remove(&print);
            }
        }
        if let Err(e) = &result
            && !closed
        {
            log::warn!("[crew.rooms] refused: {}", e.code);
        }
        match call {
            RoomCall::Older { group, before } => self.older_read(&group, before, result, closed),
            RoomCall::Steps { group, turn, rev } => self.steps_read(&group, &turn, rev, result, closed),
            RoomCall::DraftRead(group, seq) => self.group_draft_read(&group, seq, result),
            RoomCall::DraftWritten(group) => self.group_draft_written(&group, &result),
            RoomCall::Read { group, rev } => self.group_read_answered(&group, rev, result),
            RoomCall::Seen { talk, rev, tries } => self.talk_seen_answered(&talk, rev, tries, &result),
            RoomCall::Send(group) => self.group_message_sent(&group, result),
            RoomCall::Taught(group) => self.group_taught(&group, result),
            RoomCall::File { group, staged, part } => self.group_part_sent(&group, &staged, part, result),
            RoomCall::TakeBack { group, message } => self.take_back_answered(&group, &message, result),
            RoomCall::Act(group, act) => match result {
                Ok(value) => {
                    // Stop answers with a count; the watch brings the stopped turns.
                    if let Some(turn) = value.as_ref().and_then(|v| v.get("turn")).filter(|turn| turn.is_object()) {
                        self.crew_ui.rooms.group_mut(&group).room.changed(&json!({"entries": [turn]}));
                    }
                    if act == Act::StopAndEdit {
                        self.give_words_back(&group);
                    }
                }
                Err(e) => {
                    if act == Act::StopAndEdit {
                        self.crew_ui.rooms.group_mut(&group).taking = None;
                    }
                    self.note_view_only(&e);
                    self.toast_error(act.refused(), &words(&e));
                }
            },
        }
    }

    pub(super) fn note_view_only(&mut self, error: &WsError) {
        self.crew_ui.groups.view_only |= error.code == "forbidden";
    }

    fn older_read(&mut self, id: &str, before: i64, result: Result<Option<Value>, WsError>, closed: bool) {
        let group = self.crew_ui.rooms.group_mut(id);
        if group.older != Some(before) {
            return;
        }
        group.older = None;
        match result {
            // A newer page may have replaced what this one goes in front of.
            Ok(Some(page)) if group.room.oldest_seq() == Some(before) => {
                // An older entry that changed can be here already: the page goes in below it.
                let was = super::group_transcript::shown_keys(self, id, before);
                self.crew_ui.rooms.group_mut(id).room.older(&page);
                // A hand-off can go under who asked for it, now that they are here.
                let now = super::group_transcript::shown_keys(self, id, before);
                self.crew_ui.rooms.keep = was.into_iter().find(|key| now.contains(key));
            }
            Ok(_) => {}
            Err(_) => group.older_failed = !closed,
        }
    }

    /// Keep what the reader sees where it is, in the frame that shows an older page. The list's
    /// own anchor does this only while it stands still and off its top.
    pub(crate) fn crew_rooms_keep(&mut self, tx: &mut rune::Tx) {
        if let Some(key) = self.crew_ui.rooms.keep.take() {
            tx.keep_on_screen(key);
        }
    }

    fn steps_read(&mut self, id: &str, turn: &str, rev: i64, result: Result<Option<Value>, WsError>, closed: bool) {
        let rooms = &mut self.crew_ui.rooms;
        // A host without the command shows no steps, and no error.
        rooms.no_steps |= matches!(&result, Err(e) if unknown(e) || e.code == "forbidden");
        let Some(group) = rooms.groups.get_mut(id) else { return };
        let steps = group.steps.entry(turn.to_owned()).or_default();
        steps.reading = false;
        match result {
            Ok(value) => {
                steps.read = Some(rev);
                steps.failed = 0;
                steps.rows = value.as_ref().map(crew_rooms::parse_steps).unwrap_or_default();
            }
            Err(_) if closed => {}
            Err(_) => {
                steps.failed += 1;
                steps.again_at = now_ms() + STEP_RETRY_MS * f64::from(steps.failed);
            }
        }
    }

    fn group_message_sent(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let rooms = &mut self.crew_ui.rooms;
        let group = rooms.group_mut(id);
        if matches!(&result, Err(e) if e.code == CLOSED) && group.outbox.lose() {
            return;
        }
        let Some(sent) = group.sending.take() else { return };
        let resent = std::mem::take(&mut group.resent);
        let with = group.outbox.goes_with();
        let files = group.outbox.end();
        match result {
            Ok(value) => {
                let value = value.unwrap_or_default();
                // The host has no message for a command whose message was taken back. An answer it kept
                // may still have it, but the watch tells of a message before the answer does.
                let taken_back = match value["entries"][0]["id"].as_str() {
                    Some(id) => group.fresh && group.room.message(id).is_none(),
                    None => true,
                };
                if resent && taken_back {
                    group.error = Some(TAKEN_ELSEWHERE.to_owned());
                    group.outbox.start_over();
                    return;
                }
                super::group_drafts::take_out(&mut group.draft, &sent);
                group.let_go(&with);
                group.dismissed = None;
                group.highlight = 0;
                group.note = None;
                group.room.changed(&value);
                self.group_files_went_out(id, &files, value["entries"][0]["id"].as_str());
            }
            Err(e) => {
                if e.code == "CREW_FILE_NOT_FOUND" {
                    group.outbox.start_over();
                }
                rooms.unsupported |= unknown(&e);
                self.group_send_failed(id, words_or(&e, "Your message was not sent. Try again."));
                self.note_view_only(&e);
            }
        }
    }

    /// The message field's text, or a spare one when the group closed under a key press.
    pub(crate) fn group_draft(&mut self, id: &str) -> &mut TextEdit {
        let rooms = &mut self.crew_ui.rooms;
        match rooms.groups.get_mut(id) {
            Some(group) => &mut group.draft,
            None => &mut rooms.scratch,
        }
    }
}
