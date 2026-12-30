//! A group's conversation: the entries the host sends, how newer copies of them merge, and what
//! each turn draws as. Words for them are in `crew_room_words.rs`.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use troupe_protocol::ws::CrewPlace;

use crate::crew_group_files::GroupFile;
use crate::crew_live::Live;
use crate::crew_requests::ApprovalRequest;
use crate::crew_routines::ByRoutine;

/// The watch scope with every group's activity.
pub const GROUPS_SCOPE: &str = "groups";
const GROUP_SCOPE: &str = "group:";
/// Starts what the host posts in a member's own chat for a turn in a group.
const MARKER: &str = "Group · ";

/// The host's bounds on a message.
pub const MAX_MENTIONS: usize = 5;
pub const MAX_TEXT_BYTES: usize = 16 * 1024;

/// The watch scope of one group's conversation.
#[must_use]
pub fn scope(group: &str) -> String {
    format!("{GROUP_SCOPE}{group}")
}

/// The group a watch scope is about.
#[must_use]
pub fn scope_group(scope: &str) -> Option<&str> {
    scope.strip_prefix(GROUP_SCOPE)
}

/// A group turn's post in the member's own chat: the group's name, and the message under it.
#[must_use]
pub fn chat_marker(text: &str) -> Option<(&str, &str)> {
    crate::crew_routines::posted(MARKER, text)
}

/// What a person wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub rev: i64,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub mentions: Vec<String>,
    #[serde(default)]
    pub files: Vec<GroupFile>,
    /// The messenger on the person's phone it was written in (`crew_via`).
    #[serde(default, deserialize_with = "soft")]
    pub via: Option<String>,
    /// The routine that posted it. None for what a person wrote.
    #[serde(default, deserialize_with = "soft")]
    pub routine: Option<ByRoutine>,
    /// A new topic begins with it: teammates answer without what was said before.
    #[serde(default)]
    pub new_topic: bool,
    /// Nothing was written. The host has words of its own there, for clients that show no files.
    #[serde(default)]
    only_files: bool,
}

impl Message {
    fn read(value: &Value) -> Option<Self> {
        let mut message = Self::deserialize(value).ok()?;
        if message.only_files && !message.files.is_empty() {
            message.text.clear();
        }
        Some(message)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnState {
    Queued,
    Running,
    Done,
    Failed,
    Stopped,
    /// The host turned a hand-off down; it never ran.
    Refused,
    /// A state a newer host added.
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cause {
    /// A person's message.
    Message,
    Handoff,
    /// The answers to what this member handed off.
    Replies,
    /// The hand-off limit was reached.
    Cap,
    /// A person let them go on after the limit.
    Continue,
    #[default]
    #[serde(other)]
    Other,
}

/// Why a queued turn has not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Waiting {
    Busy,
    Paused,
    #[serde(other)]
    Other,
}

/// What a busy turn waits for. An older host says only when it is the computer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitsFor {
    /// As many teammates work as the computer takes at once.
    Host,
    /// Its member, who works there. None when the host does not say where, or names a kind of place
    /// this client does not know.
    Place(#[serde(deserialize_with = "soft")] Option<CrewPlace>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    /// What the host takes for this choice, when it is not the label.
    #[serde(default)]
    pub value: Option<String>,
}

impl Choice {
    #[must_use]
    pub fn answer(&self) -> &str {
        self.value.as_deref().unwrap_or(&self.label)
    }
}

/// A question a member asked during a turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question_id: String,
    pub agent_id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    pub allow_free_text: bool,
    /// The host left some of it out: a long text, a choice past the first ones.
    #[serde(default)]
    pub truncated: bool,
}

/// One piece of work by one member.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub rev: i64,
    /// The group it is in. None for work one member hands another in their own chats.
    #[serde(default)]
    pub group_id: Option<String>,
    /// The message or turn that began it all.
    #[serde(default)]
    pub request_id: String,
    /// The job that this is a round of. None on an older host.
    #[serde(default)]
    pub work_id: Option<String>,
    #[serde(default)]
    pub member_id: String,
    /// The name when the turn was made; it outlives the member.
    #[serde(default)]
    pub member_name: String,
    #[serde(default)]
    pub from_turn_id: Option<String>,
    /// The turn of the asker's chat it was asked in.
    #[serde(default)]
    pub from_chat_turn_id: Option<String>,
    #[serde(default)]
    pub from_member_id: Option<String>,
    #[serde(default)]
    pub from_member_name: Option<String>,
    #[serde(default)]
    pub cause: Cause,
    #[serde(default)]
    pub hop: u32,
    #[serde(default)]
    pub hop_cap: u32,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub ask: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub state: TurnState,
    #[serde(default)]
    pub waiting: Option<Waiting>,
    /// None also for what a newer host may say.
    #[serde(default, deserialize_with = "soft")]
    pub waits_for: Option<WaitsFor>,
    /// How many are at work, when it waits for a free place. None on an older host.
    #[serde(default, deserialize_with = "soft")]
    pub working: Option<u32>,
    /// It waits because the member's connectors changed and something, such as a command, still runs
    /// in that place with one they had before.
    #[serde(default)]
    pub apps_wait: bool,
    #[serde(default)]
    pub reason: Option<String>,
    /// How often the same step gave the same answer, when that is why.
    #[serde(default, deserialize_with = "soft")]
    pub times: Option<u32>,
    #[serde(default, deserialize_with = "soft")]
    pub question: Option<Question>,
    #[serde(default)]
    pub can_continue: bool,
    #[serde(default)]
    pub retry_of: Option<String>,
    /// Set when the member went on by themselves after a turn that had ended: a sub-agent reported,
    /// or the user edited a draft. It names that turn, or is empty when the host lost it.
    #[serde(default)]
    pub follows: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// This turn's id in the member's chat, once it started.
    #[serde(default)]
    pub chat_turn_id: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub finished_at: Option<i64>,
    /// The member's other places it looked in, without those this app does not know.
    #[serde(default, deserialize_with = "known_places")]
    pub looked_in: Vec<CrewPlace>,
    /// From where on there is something of it to read (`crew_group_unread`).
    #[serde(default)]
    pub said_rev: Option<i64>,
    /// What gave the answer. None before the member's chat took the turn, and on an older host.
    #[serde(default, deserialize_with = "soft")]
    pub ran_on: Option<RanOn>,
    /// It began the member's chat for a new topic, and a command left running in the old one was stopped.
    #[serde(default)]
    pub commands_stopped: bool,
}

/// The AI and the model a turn ran on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RanOn {
    /// As in a member's `brain.agentId`.
    pub agent_id: String,
    #[serde(default)]
    pub model: Option<String>,
}

fn known_places<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<CrewPlace>, D::Error> {
    let Value::Array(places) = Value::deserialize(from)? else { return Ok(Vec::new()) };
    Ok(places.into_iter().filter_map(|place| serde_json::from_value(place).ok()).collect())
}

/// What this app cannot read is not there: the turn still shows.
pub(crate) fn soft<'de, T: DeserializeOwned, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(from)?).ok())
}

impl Turn {
    /// It waits or works.
    #[must_use]
    pub fn open(&self) -> bool {
        matches!(self.state, TurnState::Queued | TurnState::Running)
    }

    /// What the member said, when there is anything to read.
    #[must_use]
    pub fn said(&self) -> Option<&str> {
        self.text.as_deref().filter(|text| !text.trim().is_empty())
    }

    /// The host takes `crew_turn_retry` for it. Nobody asked for what a member did by themselves.
    #[must_use]
    pub fn can_retry(&self) -> bool {
        matches!(self.state, TurnState::Failed | TurnState::Stopped) && self.follows.is_none()
    }

    /// Whether this is where a request shows: the entry the host names, else the turn that asked.
    #[must_use]
    pub fn asked_for(&self, r: &ApprovalRequest) -> bool {
        match &r.entry_id {
            Some(entry) => *entry == self.id,
            None => r.turn_id.is_some() && r.turn_id == self.chat_turn_id,
        }
    }

    /// How long it ran, once it ended.
    #[must_use]
    pub fn took_ms(&self) -> Option<i64> {
        Some((self.finished_at? - self.started_at?).max(0))
    }

    /// Where it sits: at its start, which its reply does not change. One that never started sits
    /// where it ended, and one that waits comes last.
    fn at(&self) -> i64 {
        match (self.started_at.or(self.finished_at), self.state) {
            (Some(at), _) => at,
            (None, TurnState::Queued | TurnState::Running) => i64::MAX,
            (None, _) => self.created_at,
        }
    }
}

/// One tool call of a turn (`crew_turn_steps`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub finished_at: Option<i64>,
}

impl Step {
    /// Neither done nor failed yet.
    #[must_use]
    pub fn open(&self) -> bool {
        matches!(self.status.as_str(), "pending" | "in_progress" | "inProgress" | "running")
    }

    #[must_use]
    pub fn took_ms(&self) -> Option<i64> {
        Some((self.finished_at? - self.started_at?).max(0))
    }
}

/// The steps in a `crew_turn_steps` reply. One in another shape is left out.
#[must_use]
pub fn parse_steps(value: &Value) -> Vec<Step> {
    let rows = value.get("steps").and_then(Value::as_array);
    rows.into_iter().flatten().filter_map(|row| Step::deserialize(row).ok()).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Message(Message),
    Turn(Box<Turn>),
}

impl Entry {
    /// None for a kind or a shape this app does not know.
    #[must_use]
    pub fn parse(value: &Value) -> Option<Self> {
        match value.get("kind")?.as_str()? {
            "message" => Message::read(value).map(Entry::Message),
            "turn" => Turn::deserialize(value).ok().map(|turn| Entry::Turn(Box::new(turn))),
            _ => None,
        }
    }

    fn id(&self) -> &str {
        match self {
            Entry::Message(m) => &m.id,
            Entry::Turn(t) => &t.id,
        }
    }

    #[must_use]
    pub fn seq(&self) -> i64 {
        match self {
            Entry::Message(m) => m.seq,
            Entry::Turn(t) => t.seq,
        }
    }

    fn rev(&self) -> i64 {
        match self {
            Entry::Message(m) => m.rev,
            Entry::Turn(t) => t.rev,
        }
    }

    fn place(&self) -> (i64, i64) {
        match self {
            Entry::Message(m) => (m.at, m.seq),
            Entry::Turn(t) => (t.at(), t.seq),
        }
    }
}

/// One thing the transcript draws, in reading order.
#[derive(Debug, PartialEq, Eq)]
pub enum Item<'a> {
    Message(&'a Message),
    Turn(&'a Turn),
    /// The hand-offs that led to a cap turn, oldest first, as one line. `open` also shows what
    /// they said.
    Chain { cap: &'a Turn, turns: Vec<&'a Turn>, open: bool },
}

/// The transcript, laid out.
#[derive(Debug, Default)]
pub struct Reading<'a> {
    pub items: Vec<Item<'a>>,
    /// Every turn's hand-offs, in the order it asked.
    handed: BTreeMap<&'a str, Vec<&'a Turn>>,
    /// Hand-offs one collapsed line stands for.
    folded: BTreeSet<&'a str>,
}

impl<'a> Reading<'a> {
    /// The plan card's rows under a turn: what it handed to others.
    pub fn plan(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.asked(id).filter(|t| t.state != TurnState::Refused && !self.folded.contains(t.id.as_str()))
    }

    /// Everything a turn asked of others, what the host turned down included.
    pub fn asked(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.handed.get(id).into_iter().flatten().copied()
    }
}

/// One group's conversation, as far as it is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Room {
    entries: BTreeMap<String, Entry>,
    /// Where the pages read so far begin. An older entry that changed is here without its page.
    first: Option<i64>,
    /// The host has older entries.
    pub has_more: bool,
    /// A page arrived.
    pub loaded: bool,
    /// The host can take a message back that nobody has read.
    pub can_take_back: bool,
    /// The host takes files for this group.
    pub takes_files: bool,
    /// A message here can begin a new topic. An older host does not say so.
    pub takes_new_topic: bool,
    /// Entries of messages that were taken back. A late reply does not bring them back.
    gone: BTreeSet<String>,
    /// What the turns that run have said so far.
    live: Live,
}

fn entries_of(value: &Value) -> Vec<Entry> {
    let rows = value.get("entries").and_then(Value::as_array);
    rows.into_iter().flatten().filter_map(Entry::parse).collect()
}

fn first_seq(page: &[Entry]) -> Option<i64> {
    page.iter().map(Entry::seq).min()
}

fn more(value: &Value) -> bool {
    value.get("hasMore").and_then(Value::as_bool).unwrap_or(false)
}

impl Room {
    /// The newest page, on every subscribe. Older pages stay when the new one joins them and
    /// nothing in them can have changed since. Answers the messages that were taken back while
    /// nobody told: the page would have them.
    pub fn newest(&mut self, value: &Value) -> Vec<Message> {
        let page = entries_of(value);
        let first = first_seq(&page);
        let is_whole = !more(value);
        let listed = |entry: &Entry| page.iter().any(|new| new.id() == entry.id());
        let due = |entry: &&Entry| is_whole || first.is_some_and(|first| entry.seq() >= first);
        let missing = self.entries.values().filter(due).filter(|entry| !listed(entry));
        let missing: Vec<String> = missing.map(|entry| entry.id().to_owned()).collect();
        let gone = self.take_out(&missing);
        self.can_take_back = value.get("canTakeBack").and_then(Value::as_bool) == Some(true);
        self.takes_files = value.get("takesFiles").and_then(Value::as_bool) == Some(true);
        self.takes_new_topic = value.get("takesNewTopic").and_then(Value::as_bool) == Some(true);
        if let Some(first) = first {
            let joins = self.entries.values().any(|entry| entry.seq() >= first);
            let settled = |entry: &Entry| match entry {
                Entry::Turn(turn) => !turn.open(),
                Entry::Message(_) => true,
            };
            let older = self.entries.values().filter(|entry| entry.seq() < first);
            let (kept, settled) = older.fold((0, true), |(n, all), entry| (n + 1, all && settled(entry)));
            if is_whole || kept == 0 || !joins || !settled {
                self.start_over(value);
            }
        } else {
            self.start_over(value);
        }
        self.loaded = true;
        self.live.newest(value);
        self.join(first);
        self.merge(page);
        gone
    }

    /// Take entries out. Answers the messages among them.
    fn take_out(&mut self, ids: &[String]) -> Vec<Message> {
        let out = ids.iter().filter_map(|id| self.entries.remove(id));
        out.filter_map(|entry| match entry {
            Entry::Message(message) => Some(message),
            Entry::Turn(_) => None,
        })
        .collect()
    }

    fn start_over(&mut self, value: &Value) {
        self.entries.clear();
        self.first = None;
        self.has_more = more(value);
    }

    /// A page that begins at `first` was read.
    fn join(&mut self, first: Option<i64>) {
        self.first = self.first.into_iter().chain(first).min();
    }

    /// Entries that are new or changed, and those that are gone for good. Answers the messages
    /// that were taken back.
    pub fn changed(&mut self, value: &Value) -> Vec<Message> {
        let removed = value.get("removed").and_then(Value::as_array).into_iter().flatten();
        let removed: Vec<String> = removed.filter_map(Value::as_str).map(str::to_owned).collect();
        let gone = self.forget(removed);
        self.live.changed(value);
        self.merge(entries_of(value));
        gone
    }

    fn forget(&mut self, ids: Vec<String>) -> Vec<Message> {
        let gone = self.take_out(&ids);
        self.gone.extend(ids);
        gone
    }

    /// The host took the message `id` back, and with it the turns that waited on it. None when
    /// that was known already.
    pub fn taken_back(&mut self, id: &str) -> Option<Message> {
        let turns = self.turns().filter(|turn| turn.request_id == id).map(|turn| turn.id.clone());
        let ids = turns.chain([id.to_owned()]).collect();
        self.forget(ids).pop()
    }

    /// The page before what is here.
    pub fn older(&mut self, value: &Value) {
        let page = entries_of(value);
        self.join(first_seq(&page));
        self.merge(page);
        self.has_more = more(value);
    }

    /// Turns that were read another way: a member's own chat has the crew's hand-offs.
    pub fn hold(&mut self, turns: &[Turn]) {
        self.merge(turns.iter().map(|turn| Entry::Turn(Box::new(turn.clone()))).collect());
    }

    /// Leave out the turns the host no longer has.
    pub fn drop_turns(&mut self, gone: impl Fn(&Turn) -> bool) {
        self.entries.retain(|_, entry| match entry {
            Entry::Turn(turn) => !gone(turn),
            Entry::Message(_) => true,
        });
    }

    /// The host may answer a command after a newer copy of its entries came over the watch.
    fn merge(&mut self, entries: Vec<Entry>) {
        for entry in entries.into_iter().filter(|entry| !self.gone.contains(entry.id())) {
            let newer = self.entries.get(entry.id()).is_none_or(|known| known.rev() < entry.rev());
            if newer {
                self.entries.insert(entry.id().to_owned(), entry);
            }
        }
        let (entries, gone) = (&self.entries, &self.gone);
        self.live.keep(|id| match entries.get(id) {
            Some(Entry::Turn(turn)) => turn.state == TurnState::Running,
            Some(Entry::Message(_)) => false,
            None => !gone.contains(id),
        });
    }

    /// The words of an answer that is not finished, as far as they came.
    #[must_use]
    pub fn writing(&self, turn: &Turn) -> Option<&str> {
        let runs = turn.state == TurnState::Running && turn.said().is_none();
        self.live.of(&turn.id).filter(|_| runs)
    }

    /// Whether words of an answer that is not finished came, also while [`Self::writing`] does not
    /// have them.
    #[must_use]
    pub fn words_came(&self, turn: &Turn) -> bool {
        turn.state == TurnState::Running && turn.said().is_none() && self.live.came(&turn.id)
    }

    /// Whether more words of it came than [`Self::writing`] says.
    #[must_use]
    pub fn holds_words(&self, turn: &Turn) -> bool {
        self.words_came(turn) && self.live.holds(&turn.id)
    }

    /// Keep what [`Self::writing`] says as it is, until this is called with false. True when it says
    /// something else than before.
    pub fn keep_words(&mut self, still: bool) -> bool {
        self.live.stand_still(still)
    }

    #[must_use]
    pub fn keeps_words(&self) -> bool {
        self.live.stands_still()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The `before` that reads the next older page.
    #[must_use]
    pub fn oldest_seq(&self) -> Option<i64> {
        self.first
    }

    #[must_use]
    pub fn turn(&self, id: &str) -> Option<&Turn> {
        match self.entries.get(id)? {
            Entry::Turn(turn) => Some(turn),
            Entry::Message(_) => None,
        }
    }

    /// The message the newest topic began with, among those read so far.
    #[must_use]
    pub fn topic(&self) -> Option<&Message> {
        let messages = self.entries.values().filter_map(|entry| match entry {
            Entry::Message(message) if message.new_topic => Some(message),
            _ => None,
        });
        messages.max_by_key(|message| message.seq)
    }

    #[must_use]
    pub fn message(&self, id: &str) -> Option<&Message> {
        match self.entries.get(id)? {
            Entry::Message(message) => Some(message),
            Entry::Turn(_) => None,
        }
    }

    /// What people wrote, oldest first.
    #[must_use]
    pub fn messages(&self) -> Vec<&Message> {
        let written = self.entries.values().filter_map(|entry| match entry {
            Entry::Message(message) => Some(message),
            Entry::Turn(_) => None,
        });
        let mut messages: Vec<&Message> = written.collect();
        messages.sort_by_key(|message| (message.at, message.seq));
        messages
    }

    pub fn turns(&self) -> impl Iterator<Item = &Turn> {
        self.entries.values().filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(turn.as_ref()),
            Entry::Message(_) => None,
        })
    }

    /// What `id` handed to others, in the order it asked.
    #[must_use]
    pub fn handed(&self, id: &str) -> Vec<&Turn> {
        let mut turns: Vec<&Turn> = self
            .turns()
            .filter(|t| t.cause == Cause::Handoff && t.from_turn_id.as_deref() == Some(id) && !self.retried(&t.id))
            .collect();
        turns.sort_by_key(|t| t.seq);
        turns
    }

    /// The turns that still wait or work below `id`: what it handed to others, what those handed
    /// on, and the turns that read the replies. One that works comes first.
    #[must_use]
    pub fn open_below(&self, id: &str) -> Vec<&Turn> {
        let mut seen = BTreeSet::from([id]);
        let mut next = vec![id];
        let mut open = Vec::new();
        while let Some(from) = next.pop() {
            let below = |t: &&Turn| {
                matches!(t.cause, Cause::Handoff | Cause::Replies) && t.from_turn_id.as_deref() == Some(from)
            };
            for turn in self.turns().filter(below) {
                if seen.insert(turn.id.as_str()) {
                    next.push(turn.id.as_str());
                    open.extend(turn.open().then_some(turn));
                }
            }
        }
        open.sort_by_key(|t| (t.state != TurnState::Running, t.seq));
        open
    }

    /// Someone tried this turn again, so the newer one speaks for it.
    #[must_use]
    pub fn retried(&self, id: &str) -> bool {
        self.turns().any(|t| t.retry_of.as_deref() == Some(id))
    }

    /// The hand-off that led to this one. A turn that read the replies follows the last of them.
    fn before(&self, turn: &Turn) -> Option<&Turn> {
        let from = self.turn(turn.from_turn_id.as_deref()?)?;
        match from.cause {
            Cause::Handoff => Some(from),
            Cause::Replies => {
                let asked = self.handed(from.from_turn_id.as_deref()?);
                asked.into_iter().rfind(|t| t.seq < from.seq)
            }
            _ => None,
        }
    }

    /// The hand-offs that led to a cap turn, oldest first. Fewer than two are no chain.
    #[must_use]
    pub fn chain(&self, cap: &Turn) -> Vec<&Turn> {
        if cap.cause != Cause::Cap {
            return Vec::new();
        }
        let ran = |t: &&Turn| {
            t.cause == Cause::Handoff
                && t.state != TurnState::Refused
                && t.request_id == cap.request_id
                && t.seq < cap.seq
        };
        // The host need not say which turn hit the limit: it is the deepest one before it.
        let named = cap.from_turn_id.as_deref().and_then(|id| self.turn(id)).filter(ran);
        let mut next = named.or_else(|| self.turns().filter(ran).max_by_key(|t| (t.hop, t.seq)));
        let mut chain: Vec<&Turn> = Vec::new();
        while let Some(turn) = next.filter(|turn| chain.iter().all(|seen| seen.id != turn.id)) {
            chain.push(turn);
            next = self.before(turn);
        }
        chain.reverse();
        if chain.len() < 2 { Vec::new() } else { chain }
    }

    /// The newest request that still has work in it.
    #[must_use]
    pub fn running_request(&self) -> Option<&str> {
        self.turns().filter(|t| t.open() && !t.request_id.is_empty()).max_by_key(|t| t.seq).map(|t| t.request_id.as_str())
    }

    /// The message behind the newest request while every turn of it still waits, so nobody has
    /// read it yet.
    #[must_use]
    pub fn unread_request(&self) -> Option<&Message> {
        let request = self.running_request()?;
        let waits = self.turns().filter(|t| t.request_id == request).all(|t| t.state == TurnState::Queued);
        self.message(request).filter(|_| waits)
    }

    /// Lay the conversation out: messages by when they were written, turns by when they started.
    /// `opened` has the cap turns whose chain is open. `shows` says that a turn has
    /// something of the user's in it, a request or a question, so it always shows.
    pub fn read<'a>(&'a self, detailed: bool, opened: &BTreeSet<String>, shows: impl Fn(&Turn) -> bool) -> Reading<'a> {
        let mut reading = Reading::default();
        let mut entries: Vec<&Entry> = self.entries.values().collect();
        entries.sort_by_key(|entry| entry.place());
        let retried: BTreeSet<&str> = self.turns().filter_map(|t| t.retry_of.as_deref()).collect();
        for turn in self.turns().filter(|t| t.cause == Cause::Handoff && !retried.contains(t.id.as_str())) {
            if let Some(from) = turn.from_turn_id.as_deref() {
                reading.handed.entry(from).or_default().push(turn);
            }
        }
        for turns in reading.handed.values_mut() {
            turns.sort_by_key(|t| t.seq);
        }
        // Detailed lists every hand-off where it was made, so nothing collapses there.
        let mut chains: BTreeMap<&str, (&Turn, Vec<&Turn>)> = BTreeMap::new();
        for cap in self.turns().filter(|t| !detailed && t.cause == Cause::Cap) {
            let chain = self.chain(cap);
            let Some(first) = chain.first() else { continue };
            if !opened.contains(&cap.id) {
                reading.folded.extend(chain.iter().map(|t| t.id.as_str()));
            }
            chains.insert(first.id.as_str(), (cap, chain));
        }
        for entry in entries {
            let turn = match entry {
                Entry::Message(message) => {
                    reading.items.push(Item::Message(message));
                    continue;
                }
                Entry::Turn(turn) => turn.as_ref(),
            };
            if let Some((cap, turns)) = chains.remove(turn.id.as_str()) {
                let open = opened.contains(&cap.id);
                reading.items.push(Item::Chain { cap, turns, open });
            }
            let folded = reading.folded.contains(turn.id.as_str());
            let retried = retried.contains(turn.id.as_str());
            if shows(turn) || (!folded && self.stands_alone(&reading, turn, retried, detailed)) {
                reading.items.push(Item::Turn(turn));
            }
        }
        reading
    }

    /// Whether a turn has something of its own to show, and not only a row under who asked.
    fn stands_alone(&self, reading: &Reading<'_>, turn: &Turn, retried: bool, detailed: bool) -> bool {
        if turn.state == TurnState::Refused {
            return false;
        }
        if turn.said().is_some() || self.live.spoke(&turn.id) || reading.plan(&turn.id).next().is_some() {
            return true;
        }
        if retried {
            return false;
        }
        let quiet = !turn.open() && turn.state != TurnState::Failed;
        match turn.cause {
            Cause::Replies if quiet => false,
            Cause::Handoff if turn.from_turn_id.as_deref().is_some_and(|id| self.turn(id).is_some()) => {
                detailed && turn.state != TurnState::Queued
            }
            _ => true,
        }
    }
}

#[cfg(test)]
#[path = "crew_rooms_tests.rs"]
mod tests;
