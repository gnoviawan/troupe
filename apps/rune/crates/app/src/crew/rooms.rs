//! Group conversations in the app: the lazy watches, older pages, and every host command a
//! group's page sends. The host owns the conversation; a command's reply or the next watch frame
//! is what changes it.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::answer::Answer;
use model::acp::approvals::PendingQuestion;
use model::crew::CrewMemberView;
use model::crew_box_words::NAME_SOMEBODY;
use model::crew_groups::CrewGroupView;
use model::crew_mentions;
use model::crew_requests::{ApprovalRequest, unknown_command};
use model::crew_rooms::{self, GROUPS_SCOPE, MAX_MENTIONS, MAX_TEXT_BYTES, Question, Room, Step, Turn, TurnState};
use model::crew_routines::Status;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use super::members::Call;
use super::routine_commands::{RETRY_MS, fingerprint};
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
const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";

/// What a request about a group is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RoomCall {
    Older { group: String, before: i64 },
    Steps { group: String, turn: String, rev: i64 },
    /// The saved draft of a group's box, with the number of the read.
    DraftRead(String, u64),
    DraftWritten(String),
    Send(String),
    Act(String, Act),
}

/// What a person does to a turn, or to a whole request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Stop,
    /// Stop what nobody has read yet, and put the words back in the box.
    TakeBack,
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
    /// The `before` of the older page on the wire.
    older: Option<i64>,
    pub older_failed: bool,
    pub draft: TextEdit,
    /// The draft as this device's store has it (`group_drafts`).
    pub(super) saved: crate::composer_drafts::Saved,
    /// The person's earlier messages, while Arrow Up walks them (`group_history`).
    pub(super) browse: crate::composer_keys::Browse,
    /// The draft as it went to the host, until the host answers.
    sending: Option<String>,
    /// The message that is taken back, until the host answers.
    taking: Option<String>,
    /// Why the last message was not taken.
    pub error: Option<String>,
    /// A file was offered, which a group does not take. Said until the draft changes.
    pub only_words: bool,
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
            older: None,
            older_failed: false,
            draft: TextEdit::new("").rich(),
            saved: Default::default(),
            browse: Default::default(),
            sending: None,
            taking: None,
            error: None,
            only_words: false,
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
    running: BTreeMap<String, u32>,
    /// When somebody last wrote in a group, for those where somebody did.
    last_at: BTreeMap<String, i64>,
    /// This host has no group conversations.
    pub unsupported: bool,
    /// This host does not list a turn's steps.
    no_steps: bool,
    /// Commands on the wire, by fingerprint.
    busy: BTreeSet<u64>,
    /// The command id each action went out with, until the host answers it.
    pub(super) commands: BTreeMap<u64, (String, f64)>,
    /// The last question answered here, by turn: its id and the answer in words.
    answered: BTreeMap<String, (String, String)>,
    /// The element that holds its place while an older page goes in above it.
    keep: Option<String>,
    /// The teammate's chat open over a group's conversation (`work_view`).
    pub(super) work: Option<super::work_view::Work>,
    /// Takes a key press that lands after its field closed.
    scratch: TextEdit,
}

impl RoomsUi {
    /// A group message is typed that this device's store does not have yet.
    pub fn unsaved(&self) -> bool {
        self.groups.values().any(|group| !group.draft.text.trim().is_empty() && !group.draft_is_saved())
    }

    /// The link was replaced. A read on the old one never answers.
    pub fn relink(&mut self) {
        self.ask_afresh();
        for group in self.groups.values_mut() {
            group.older = None;
            group.relink_draft();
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
        self.last_at.get(group).copied()
    }

    /// How many turns of a group run now.
    pub fn running(&self, group: &str) -> u32 {
        self.running.get(group).copied().unwrap_or(0)
    }

    fn busy(&self, kind: &str, payload: &Value) -> bool {
        self.busy.contains(&fingerprint(kind, payload))
    }
}

/// The host does not have the command or the watch.
fn unknown(error: &WsError) -> bool {
    error.code == "unsupported" || unknown_command(&error.code, &error.message)
}

fn words(error: &WsError) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "forbidden" => "This device can only look.".to_owned(),
        "CREW_GROUP_NEEDS_MENTION" => format!("Nobody got this. {NAME_SOMEBODY}"),
        "CREW_GROUP_ARCHIVED" => "This group is archived. Bring it back to write here.".to_owned(),
        "CREW_ROOMS_UNAVAILABLE" => "Group messages can't be read or written on this computer right now.".to_owned(),
        "CREW_TURN_STATE" => "It has changed since. Look at it again.".to_owned(),
        _ if error.message.is_empty() => "It did not work. Try again.".to_owned(),
        _ => error.message.clone(),
    }
}

impl Act {
    fn kind(self) -> &'static str {
        match self {
            Act::Stop | Act::TakeBack => "crew_turn_stop",
            Act::Retry => "crew_turn_retry",
            Act::Continue => "crew_turn_continue",
        }
    }

    fn refused(self) -> &'static str {
        match self {
            Act::Stop => "Could not stop it",
            Act::TakeBack => "Could not take it back",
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
        let home = || self.code_page_on().is_some_and(|page| page.kind == super::code_home::Kind::Home);
        let listed = self.in_crew() || !self.crew.groups.is_empty() || home();
        // Members hand work to each other without a group too, and this scope tells of that.
        let any = !self.crew.groups.is_empty() || self.crew.members.len() > 1;
        if !self.crew_ui.rooms.watching_all && listed && any {
            self.crew_ui.rooms.watching_all = true;
            self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: GROUPS_SCOPE.to_owned() });
        }
        let followed = self.groups_followed();
        let mut changed = false;
        if self.crew_ui.rooms.watching != followed {
            let before = std::mem::replace(&mut self.crew_ui.rooms.watching, followed.clone());
            for closed in before.difference(&followed) {
                self.send(client::ws::Command::Unwatch { watch: WsWatchName::Crew, scope: crew_rooms::scope(closed) });
            }
            for id in followed.difference(&before) {
                log::info!("[crew.rooms] watching group {id}");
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

    /// Ask again for a conversation that could not be read.
    pub(crate) fn reload_room(&mut self, id: &str) {
        if self.crew_ui.rooms.watching.remove(id) {
            self.send(client::ws::Command::Unwatch { watch: WsWatchName::Crew, scope: crew_rooms::scope(id) });
        }
        self.crew_ui.rooms.group_mut(id).status = Status::Loading;
    }

    /// The `groups` scope: which groups work now.
    pub(crate) fn crew_rooms_activity(&mut self, value: &Value) {
        let rows = crew_rooms::parse_activity(value);
        let written = rows.iter().filter(|row| row.last_at > 0);
        self.crew_ui.rooms.last_at = written.map(|row| (row.group_id.clone(), row.last_at)).collect();
        self.crew_ui.rooms.running = rows.into_iter().map(|row| (row.group_id, row.running)).collect();
        self.hand_offs_changed(value);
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
            self.crew_ui.rooms.groups.remove(id);
            return;
        }
        rooms.unsupported = false;
        let group = rooms.group_mut(id);
        if delta {
            group.room.changed(value);
        } else {
            group.room.newest(value);
            group.status = Status::Ready;
        }
    }

    pub(crate) fn crew_room_refused(&mut self, scope: &str, error: &WsError) {
        log::warn!("[crew.rooms] watch of {scope} refused: {}", error.code);
        let Some(id) = crew_rooms::scope_group(scope) else { return };
        if unknown(error) {
            self.crew_ui.rooms.unsupported = true;
            return;
        }
        let group = self.crew_ui.rooms.group_mut(id);
        // What is on screen stays; the client asks again by itself.
        if group.status != Status::Ready {
            group.status = Status::Error(words(error));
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

    /// What Send would send: the text and who it names.
    pub(super) fn group_message(&self, group: &CrewGroupView) -> (String, Vec<String>) {
        let Some(room) = self.crew_ui.rooms.group(&group.id) else { return Default::default() };
        let picked: Vec<_> = room.draft.pills().map(|(range, id)| (range, id.to_owned())).collect();
        crew_mentions::message(&room.draft.text, &picked, &self.group_people(group))
    }

    /// Why this message cannot go, when there is one. An empty one needs no words.
    pub(crate) fn group_send_blocked(&self, group: &CrewGroupView, text: &str, mentions: &[String]) -> Option<String> {
        if let Some(why) = self.groups_locked() {
            return Some(why);
        }
        if text.is_empty() {
            return Some(String::new());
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
        let (text, mentions) = self.group_message(&group);
        if self.crew_ui.rooms.unsupported || self.group_send_blocked(&group, &text, &mentions).is_some() {
            return false;
        }
        let room = self.crew_ui.rooms.group_mut(id);
        if room.sending.is_some() {
            return false;
        }
        room.sending = Some(room.draft.text.clone());
        room.error = None;
        room.only_words = false;
        let payload = json!({"groupId": id, "text": text, "mentions": mentions});
        self.room_command("crew_group_send", payload, RoomCall::Send(id.to_owned()));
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

    /// Stop everything the last message set off. `act` is Stop, or TakeBack while nobody read it.
    pub(crate) fn stop_group_request(&mut self, id: &str, act: Act) {
        let Some(request) = self.running_group_request(id) else { return };
        if self.groups_locked().is_none() {
            if act == Act::TakeBack {
                let room = self.crew_ui.rooms.group_mut(id);
                room.taking = room.room.unread_request().map(|message| message.text.clone());
            }
            self.room_command(act.kind(), json!({"requestId": request}), RoomCall::Act(id.to_owned(), act));
        }
    }

    pub(super) fn running_group_request(&self, id: &str) -> Option<String> {
        self.crew_ui.rooms.group(id)?.room.running_request().map(str::to_owned)
    }

    pub(super) fn stopping_group_request(&self, request: &str) -> bool {
        self.crew_ui.rooms.busy(Act::Stop.kind(), &json!({"requestId": request}))
    }

    /// Send one command. The same one again while it is unanswered does nothing, and a retry
    /// after a dropped link reuses its command id, so the host runs it once.
    fn room_command(&mut self, kind: &'static str, payload: Value, call: RoomCall) {
        let print = fingerprint(kind, &payload);
        let now = now_ms();
        let rooms = &mut self.crew_ui.rooms;
        if !rooms.busy.insert(print) {
            return;
        }
        let id = match rooms.commands.get(&print) {
            Some((id, at)) if now - at < RETRY_MS => id.clone(),
            _ => crate::ids::uuid(),
        };
        rooms.commands.insert(print, (id.clone(), now));
        log::info!("[crew.rooms] {kind}");
        self.raw_call_with_command_id(kind, payload, id, |_| Pending::Crew(Call::Room(call, print)));
    }

    /// Settle a request. `print` is a command's fingerprint.
    pub(crate) fn crew_room_reply(&mut self, call: RoomCall, print: u64, result: Result<Option<Value>, WsError>) {
        let closed = matches!(&result, Err(e) if e.code == CLOSED);
        if matches!(call, RoomCall::Send(_) | RoomCall::Act(..)) {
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
            RoomCall::Send(group) => self.group_message_sent(&group, result),
            RoomCall::Act(group, act) => match result {
                Ok(value) => {
                    // Stop answers with a count; the watch brings the stopped turns.
                    if let Some(turn) = value.as_ref().and_then(|v| v.get("turn")).filter(|turn| turn.is_object()) {
                        self.crew_ui.rooms.group_mut(&group).room.changed(&json!({"entries": [turn]}));
                    }
                    if act == Act::TakeBack
                        && let Some(words) = self.crew_ui.rooms.group_mut(&group).taking.take()
                    {
                        self.put_group_words_back(&group, &words);
                    }
                }
                Err(e) => {
                    self.note_view_only(&e);
                    self.toast_error(act.refused(), &words(&e));
                }
            },
        }
    }

    fn note_view_only(&mut self, error: &WsError) {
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
        let sent = group.sending.take();
        match result {
            Ok(value) => {
                // What was typed since stays.
                if sent.as_ref() == Some(&group.draft.text) {
                    group.draft.clear();
                    group.dismissed = None;
                    group.highlight = 0;
                }
                if let Some(value) = value {
                    group.room.changed(&value);
                }
            }
            Err(e) => {
                group.error = Some(words(&e));
                rooms.unsupported |= unknown(&e);
                self.note_view_only(&e);
            }
        }
    }

    /// The approval requests one turn made: those that wait, and those answered while this
    /// window watched.
    pub(super) fn turn_requests<'a>(&'a self, turn: &'a Turn) -> impl Iterator<Item = &'a ApprovalRequest> {
        let of = move |r: &&ApprovalRequest| r.turn_id.is_some() && r.turn_id == turn.chat_turn_id;
        self.crew_ui.approvals.requests.iter().filter(of).filter(move |r| r.is_pending() || self.crew_result_shown(&r.request_id))
    }

    /// Requests of this group's turns that no loaded entry holds. One from a teammate's chat for a
    /// group is that group's. The host does not say it of any other, so one is only taken here when
    /// it can be nowhere else: this page lacks older entries, and the crew's hand-offs say that it
    /// is this group's, or more turns of the group run than it shows running, or its member is in
    /// no other group and every hand-off between two members is known.
    pub(super) fn stray_requests<'a>(&'a self, group: &'a CrewGroupView) -> impl Iterator<Item = &'a ApprovalRequest> {
        let rooms = &self.crew_ui.rooms;
        let shown = rooms.group(&group.id);
        let older = shown.is_some_and(|shown| shown.room.has_more);
        let missing = shown.is_some_and(|shown| {
            let here = shown.room.turns().filter(|turn| turn.state == TurnState::Running).count();
            rooms.running(&group.id) as usize > here
        });
        let hand_offs = &self.crew_ui.hand_offs;
        let only_here = move |member: &str| {
            hand_offs.complete() && !self.crew.groups.iter().any(|g| g.id != group.id && g.members.iter().any(|id| id == member))
        };
        self.crew_ui.approvals.pending().filter(move |r| {
            if let Some(ours) = self.in_chat_of_group(r, &group.id) {
                return ours && !shown.is_some_and(|shown| super::places::made_in(&shown.room, r));
            }
            let Some(turn) = r.turn_id.as_deref().and_then(|id| id.strip_prefix("crew-")) else { return false };
            if !older || rooms.group_of(turn).is_some() {
                return false;
            }
            match hand_offs.group_of(turn) {
                Some(listed) => listed == Some(group.id.as_str()),
                None => self
                    .crew_approval_member(r)
                    .is_some_and(|m| group.members.contains(&m.id) && (missing || only_here(&m.id))),
            }
        })
    }

    /// The question a turn waits on, until it is answered here.
    pub(super) fn turn_question<'a>(&self, turn: &'a Turn) -> Option<&'a Question> {
        let asks = turn.question.as_ref().filter(|_| turn.open())?;
        let answered = self.crew_ui.rooms.answered.get(&turn.id);
        answered.is_none_or(|(id, _)| *id != asks.question_id).then_some(asks)
    }

    /// What was answered here to the turn's question, while the turn goes on.
    pub(super) fn turn_answer(&self, turn: &Turn) -> Option<&str> {
        let (id, words) = self.crew_ui.rooms.answered.get(&turn.id).filter(|_| turn.open())?;
        turn.question.as_ref().is_none_or(|asks| asks.question_id == *id).then_some(words.as_str())
    }

    /// The turn's chat waits for something only that chat can show. A member can also ask once
    /// their turn is done, when a sub-agent reported and they went on. The host says that only of
    /// the chat, so it stands by the last turn of that chat. It can also be about something the person
    /// asked there since, so the words for a turn that is done name the chat.
    pub(super) fn turn_blocked(&self, turn: &Turn) -> bool {
        let Some(chat) = turn.chat_id.as_deref().filter(|chat| self.chat_needs_you(chat, false)) else { return false };
        match turn.state {
            TurnState::Running => {
                turn.question.is_none() && !self.asks_for_group(chat) && !self.turn_requests(turn).any(ApprovalRequest::is_pending)
            }
            TurnState::Done => {
                let rooms = &self.crew_ui.rooms;
                // What their own chat asks since they have one for this group is not about it.
                if self.has_moved_to_group(turn) {
                    return false;
                }
                let same = |other: &&Turn| other.chat_id.as_deref() == Some(chat) && other.id != turn.id;
                let newer = |other: &Turn| other.started_at > turn.started_at;
                let asked = self.crew_ui.approvals.pending().any(|request| request.session_id == chat);
                !asked && !rooms.groups.values().flat_map(|room| room.room.turns()).filter(same).any(newer)
            }
            _ => false,
        }
    }

    /// Whether a turn waits for the user, in whatever way.
    pub(super) fn turn_needs(&self, turn: &Turn) -> bool {
        self.turn_requests(turn).any(ApprovalRequest::is_pending)
            || self.turn_question(turn).is_some()
            || self.turn_blocked(turn)
    }

    /// Whether a turn has something of the user's to show: what it waits for, or what was answered
    /// here, which stays where it was.
    pub(super) fn turn_shows(&self, turn: &Turn) -> bool {
        self.turn_needs(turn) || self.turn_requests(turn).next().is_some() || self.turn_answer(turn).is_some()
    }

    /// Answer a member's question through the way every chat's question is answered.
    pub(crate) fn answer_turn_question(&mut self, turn: &str, chat: Option<&str>, question: &Question, values: Vec<String>) {
        let answered = &self.crew_ui.rooms.answered;
        let id = question.question_id.clone();
        if values.is_empty() || answered.get(turn).is_some_and(|(done, _)| *done == id) || self.groups_locked().is_some() {
            return;
        }
        let said = |value: &String| {
            let picked = question.options.iter().find(|choice| choice.answer() == value);
            picked.map_or_else(|| value.clone(), |choice| choice.label.clone())
        };
        let words = values.iter().map(said).collect::<Vec<_>>().join(", ");
        self.crew_ui.rooms.answered.insert(turn.to_owned(), (id.clone(), words));
        self.session.chat.reader.picks.forget(&id);
        log::info!("[crew.rooms] answer question {id}");
        // The member's chat may be loaded here too: answering through it drops its own card.
        if self.session.chat.acp.pending_questions.contains_key(&id) {
            self.acp_step(Event::AnswerQuestion(id, values));
            return;
        }
        let options: Vec<Value> = question
            .options
            .iter()
            .map(|o| json!({"value": o.answer(), "label": o.label, "description": o.description}))
            .collect();
        let pending = PendingQuestion {
            question_id: id,
            agent_id: question.agent_id.clone(),
            session_id: chat.unwrap_or_default().to_owned(),
            question: json!(question.text),
            options: Value::Array(options),
            allow_free_text: Some(question.allow_free_text),
            multi_select: Some(question.multi_select),
        };
        self.send_answer(Answer::Question { pending, values });
    }

    /// An answer did not get through: the question is back.
    pub(crate) fn turn_answer_refused(&mut self, question: &str) {
        self.crew_ui.rooms.answered.retain(|_, (id, _)| id != question);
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
