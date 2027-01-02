//! What a group's transcript holds: the messages people write and the turns
//! its members take. A turn is one piece of work by one member, in the chat
//! that member has for the group.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{PromptOrigin, PromptOriginKind};

use super::files::RoomFile;
use crate::crew::place::Place;
use crate::crew::CrewError;
use crate::web::prompt_turn::TurnOrigin;

/// The most people one message may mention.
pub const MAX_MENTIONS: usize = 5;
/// A message, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;
/// As much of a reply as the transcript keeps, in bytes.
pub const MAX_REPLY_BYTES: usize = 64 * 1024;
/// A hand-off's title, in characters.
pub const MAX_TITLE_CHARS: usize = 80;
/// What a hand-off asks, in bytes.
pub const MAX_ASK_BYTES: usize = 8 * 1024;
/// Hand-offs one turn may make.
pub const TURN_HAND_OFFS: u32 = 5;
/// Hand-offs one request may take, and as many more each time a person lets
/// the members go on.
pub const REQUEST_HAND_OFFS: u32 = 12;
/// How many hand-offs in a row a request outside a group may take.
pub const OWN_HOP_CAP: u32 = 3;
/// Entries one page may hold.
pub const MAX_PAGE: usize = 100;
/// Entries a page holds when none is asked for, and a watch starts with.
pub const DEFAULT_PAGE: usize = 50;

/// Starts the id of a turn in the member's chat.
const CHAT_TURN: &str = "crew-";

/// The id a turn has in the member's chat.
#[must_use]
pub fn chat_turn_id(turn: &str) -> String {
    format!("{CHAT_TURN}{turn}")
}

/// Ends the id of a turn that is posted once more.
const ONCE_MORE: &str = "-again";

/// The id it has there when it is posted once more, because the first time the
/// agent had lost the chat.
#[must_use]
pub fn chat_turn_again(turn: &str) -> String {
    format!("{CHAT_TURN}{turn}{ONCE_MORE}")
}

/// The turn a chat knows as `id`, when it has the form of [`chat_turn_id`] or of
/// [`chat_turn_again`].
#[must_use]
pub fn turn_of_chat_turn(id: &str) -> Option<&str> {
    let turn = id.strip_prefix(CHAT_TURN)?;
    Some(turn.strip_suffix(ONCE_MORE).unwrap_or(turn))
}

/// Whether `id` is the id a chat has for a turn the engine started. Other
/// turns of a chat may begin with the same word.
#[must_use]
pub fn is_engine_turn(id: &str) -> bool {
    turn_of_chat_turn(id).is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

/// Why a turn exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cause {
    /// A person's message in the group.
    Message,
    /// Another member asked.
    Handoff,
    /// The answers to what this member asked are in.
    Replies,
    /// The members reached the hand-off limit.
    Cap,
    /// A person let them go on after the limit.
    Continue,
}

impl Cause {
    /// A person's turn runs while the crew is paused.
    #[must_use]
    pub const fn origin(self) -> TurnOrigin {
        match self {
            Self::Message | Self::Continue => TurnOrigin::User,
            Self::Handoff | Self::Replies | Self::Cap => TurnOrigin::Host,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnState {
    Queued,
    Running,
    Done,
    Failed,
    Stopped,
    /// The host turned a hand-off down; it never ran.
    Refused,
}

/// Why the host turned a hand-off down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refused {
    NotInGroup,
    /// The asker may not ask this member outside a group.
    NotTeammate,
    /// The member handed the asker this very work and waits for the answer.
    /// The host keeps no row of it.
    WaitsForYou,
    /// The turn handed off as often as one turn may.
    TurnCap,
    /// Too many hand-offs in a row.
    HopCap,
    /// Too many hand-offs in the request.
    RequestCap,
}

impl Refused {
    /// Whether it means that the whole request reached its limit.
    #[must_use]
    pub const fn is_limit(self) -> bool {
        matches!(self, Self::HopCap | Self::RequestCap)
    }

    /// What the asker should do instead.
    #[must_use]
    pub const fn advice(self) -> &'static str {
        match self {
            Self::NotInGroup => {
                "That member is not in this group. Ask someone who is, or do it yourself."
            }
            Self::NotTeammate => {
                "You may not ask that member. Do it yourself, or tell the user, who can switch \
                 teammates on under About, Abilities."
            }
            Self::WaitsForYou => {
                "That member handed you this work and waits for your answer, so nothing was \
                 handed off. Your reply goes to them by itself. Finish it now, and say in it \
                 what you still need from them."
            }
            Self::TurnCap => {
                "You handed off as often as one turn may. Finish your reply now: you get the \
                 answers in a new turn."
            }
            Self::HopCap | Self::RequestCap => {
                "The hand-off limit of this request is reached. Do not hand off again: finish \
                 your reply with what you have."
            }
        }
    }
}

/// Why a queued turn has not started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Waiting {
    /// The member is on something else.
    Busy,
    /// The member or the crew is paused.
    Paused,
}

/// What a [`Waiting::Busy`] turn waits for. It is a field of its own, so a
/// client that does not know it, or what it holds, still reads `busy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitsFor {
    /// As many members work on this host as it takes at once.
    Host,
    /// Its member, who works there. `None` when the reader is not to know
    /// where: the place keeps to itself, or is gone.
    Place(Option<Place>),
}

/// Why a turn waits, as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    pub waiting: Waiting,
    pub waits_for: Option<WaitsFor>,
    /// See [`Turn::working`].
    pub working: Option<u32>,
    /// See [`Turn::apps_wait`].
    pub apps_wait: bool,
}

impl Wait {
    /// The host takes no more turns now. `working` members are at work, 0 when
    /// that is not known.
    #[must_use]
    pub fn for_the_host(working: usize) -> Self {
        Self {
            waits_for: Some(WaitsFor::Host),
            working: u32::try_from(working).ok().filter(|working| *working > 0),
            ..Waiting::Busy.into()
        }
    }

    /// The member works in `place`.
    #[must_use]
    pub fn for_place(place: Option<Place>) -> Self {
        Self {
            waits_for: Some(WaitsFor::Place(place)),
            ..Waiting::Busy.into()
        }
    }

    /// Something still runs in `place` with an app the member does not have any
    /// more.
    #[must_use]
    pub fn for_apps(place: Place) -> Self {
        Self {
            apps_wait: true,
            ..Self::for_place(Some(place))
        }
    }
}

impl From<Waiting> for Wait {
    fn from(waiting: Waiting) -> Self {
        Self {
            waiting,
            waits_for: None,
            working: None,
            apps_wait: false,
        }
    }
}

/// One row of a transcript, as clients read it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Entry {
    Message(Box<Message>),
    Turn(Box<Turn>),
}

impl Entry {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Message(message) => &message.id,
            Self::Turn(turn) => &turn.id,
        }
    }

    #[must_use]
    pub fn seq(&self) -> i64 {
        match self {
            Self::Message(message) => message.seq,
            Self::Turn(turn) => turn.seq,
        }
    }
}

/// What a person wrote in a group. `seq` orders a transcript and never
/// changes; `rev` rises with every change of a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub seq: i64,
    pub rev: i64,
    pub group_id: String,
    pub at: i64,
    pub text: String,
    pub mentions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<RoomFile>,
    /// The person wrote nothing: `text` only stands for the files, for a client
    /// that does not know them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only_files: bool,
    /// The messenger the person wrote it in, by its id: "telegram".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// The routine that posted it. The words are a person's no more than the
    /// moment is: nobody was there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routine: Option<ByRoutine>,
    /// The person began a new topic with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub new_topic: bool,
}

/// A message that a person sends to a group.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wrote<'a> {
    pub group: &'a str,
    pub text: &'a str,
    pub mentions: &'a [String],
    /// By id.
    pub files: &'a [String],
    /// The same one again stores nothing.
    pub command: Option<&'a str>,
    /// Where it was written, if not in Troupe.
    pub via: Option<Via<'a>>,
    /// See [`Message::new_topic`].
    pub new_topic: bool,
}

/// The routine that posted a message, by the name it had then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByRoutine {
    pub id: String,
    pub name: String,
    pub run_id: String,
}

/// Where a message was written that did not come from Troupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Via<'a> {
    /// The id of the messenger.
    pub messenger: &'a str,
    /// When (epoch ms). The computer may have got it later.
    pub written_at: i64,
}

/// The AI that a turn ran on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RanOn {
    /// As in `brain.agentId` of a member.
    pub agent_id: String,
    /// Left out when the agent does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    pub seq: i64,
    pub rev: i64,
    /// `None` outside a group.
    pub group_id: Option<String>,
    /// The message or turn that began it all.
    pub request_id: String,
    pub member_id: String,
    /// The name when the turn was made; it outlives the member.
    pub member_name: String,
    pub from_turn_id: Option<String>,
    pub from_member_id: Option<String>,
    pub from_member_name: Option<String>,
    pub cause: Cause,
    pub hop: u32,
    pub hop_cap: u32,
    pub title: Option<String>,
    pub ask: Option<String>,
    pub text: Option<String>,
    pub truncated: bool,
    pub state: TurnState,
    pub waiting: Option<Waiting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<WaitsFor>,
    /// How many members are at work, when the turn waits for a free place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working: Option<u32>,
    /// The turn waits because the member's apps changed and something, such as a
    /// command, still runs in the place of `waits_for` with one it had before.
    /// A field of its own, so a client that does not know it still reads where
    /// the member is busy.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub apps_wait: bool,
    pub reason: Option<String>,
    /// With `reason` `went_in_circles`: how many times the same step came.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<u32>,
    /// A command that the member had left running in the group stopped when this
    /// turn began a new topic. The person is told once, here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub commands_stopped: bool,
    /// The member heard a message that names nobody, and decides by itself
    /// whether to answer. It stays when the member answered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub may_pass: bool,
    /// Nothing of the turn belongs in the talk: the member passed, or its turn
    /// ended before anybody could read something of it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// The one emoji that the member put on the message `request_id`. It can stand on
    /// a quiet turn too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<String>,
    /// The member did something that is neither words nor a reaction: it used a tool,
    /// or left something a person should see. So a turn that ended with only a reaction
    /// is not nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub worked: bool,
    pub question: Option<Value>,
    pub can_continue: bool,
    pub retry_of: Option<String>,
    /// Set for late work: the ended turn after which the member went on in the
    /// group's chat, because a sub-agent reported or the user edited a draft.
    /// Empty when the host no longer knows that turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    /// The member's other places it looked in during the turn (`crew_look_back`).
    /// Clients say so, and no agent reads it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub looked_in: Vec<Place>,
    /// Set once there is something of it to read: an answer, or that it failed.
    /// A person has read it when the group is read up to here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said_rev: Option<i64>,
    pub chat_id: Option<String>,
    /// Set once the member's chat took the turn.
    pub chat_turn_id: Option<String>,
    pub from_chat_turn_id: Option<String>,
    /// Set on a round of a job that goes on until it is done
    /// ([`super::works`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    /// What the member's chat ran on when it took the turn. `None` before that,
    /// and for a turn that an older host kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ran_on: Option<RanOn>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// The hire (`createdAt`) of the member the turn was made for.
    #[serde(skip)]
    pub hire: i64,
    /// The store's newest `rev` when the turn last started.
    #[serde(skip)]
    pub start_rev: i64,
    /// Set on the turn that answers a routine's message, also when it is tried
    /// again. Clients read it on the message.
    #[serde(skip)]
    pub routine: Option<ByRoutine>,
}

impl Turn {
    /// The chat that took it and the id it has there.
    #[must_use]
    pub fn in_chat(self) -> Option<(String, String)> {
        self.chat_id.zip(self.chat_turn_id)
    }

    /// Whose turn it is: a routine's message is the host's, though it goes the
    /// way of a person's.
    #[must_use]
    pub const fn origin(&self) -> TurnOrigin {
        match self.routine {
            Some(_) => TurnOrigin::Host,
            None => self.cause.origin(),
        }
    }

    /// The turn as clients read it. One that was only taken goes back to the
    /// queue when its chat or its agent has no place for it, and no agent got
    /// anything of it. So it is not at work yet.
    #[must_use]
    pub fn as_told(mut self) -> Self {
        if self.state == TurnState::Running && self.started_at.is_none() {
            self.state = TurnState::Queued;
        }
        self
    }

    /// Whether a person asked for it, so it goes before what the host starts by
    /// itself (`super::who_first`). Only a round of a job is tried again by the
    /// host.
    #[must_use]
    pub fn is_by_person(&self) -> bool {
        let is_retry = self.retry_of.is_some() && self.work_id.is_none();
        self.origin() == TurnOrigin::User || is_retry
    }

    /// A turn a person or a routine started in the member's own chat. It is
    /// kept while it runs, as the one that hands work off.
    #[must_use]
    pub fn is_own(&self) -> bool {
        self.group_id.is_none() && self.cause == Cause::Message
    }

    /// What the transcript of the member's chat says this turn is for: its
    /// group, or itself for what one member hands another and for the answers
    /// to it outside a group.
    #[must_use]
    pub fn sent_for(&self) -> PromptOrigin {
        let group = self
            .group_id
            .as_ref()
            .filter(|_| self.cause != Cause::Handoff);
        match group {
            Some(group) => PromptOrigin {
                kind: PromptOriginKind::Group,
                id: group.clone(),
            },
            None => PromptOrigin {
                kind: PromptOriginKind::Handoff,
                id: self.id.clone(),
            },
        }
    }
}

/// What became of one hand-off.
#[derive(Debug, Clone, PartialEq)]
pub struct HandedOff {
    /// `None` when a turn was refused so often that no more rows are kept, and
    /// for [`Refused::WaitsForYou`].
    pub turn: Option<Turn>,
    pub refused: Option<Refused>,
    /// How many more hand-offs the asking turn may make.
    pub left: u32,
    /// The queued turns that a reached limit ended.
    pub dropped: Vec<Turn>,
}

/// A member a message or a retry is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub member_id: String,
    pub name: String,
    pub hire: i64,
}

/// A turn to queue.
#[derive(Debug, Clone)]
pub struct NewTurn {
    pub group_id: Option<String>,
    pub request_id: String,
    pub target: Target,
    pub from_turn_id: Option<String>,
    pub from_member_id: Option<String>,
    pub from_member_name: Option<String>,
    pub from_chat_turn_id: Option<String>,
    pub cause: Cause,
    pub hop: u32,
    pub hop_cap: u32,
    pub title: Option<String>,
    pub ask: Option<String>,
    pub retry_of: Option<String>,
    /// See [`Turn::work_id`].
    pub work_id: Option<String>,
    /// The command of the client that asked for it.
    pub command_id: Option<String>,
    /// See [`Turn::routine`].
    pub routine: Option<ByRoutine>,
    /// See [`Turn::may_pass`].
    pub may_pass: bool,
}

impl NewTurn {
    /// A member's turn on a person's message.
    #[must_use]
    pub fn on_message(group: &str, message: &str, target: Target) -> Self {
        Self {
            group_id: Some(group.to_string()),
            request_id: message.to_string(),
            target,
            from_turn_id: None,
            from_member_id: None,
            from_member_name: None,
            from_chat_turn_id: None,
            cause: Cause::Message,
            hop: 0,
            hop_cap: 0,
            title: None,
            ask: None,
            retry_of: None,
            work_id: None,
            command_id: None,
            routine: None,
            may_pass: false,
        }
    }

    /// `target` goes on with `turn`, for the same request.
    #[must_use]
    pub fn after(turn: &Turn, target: Target, hop: u32, hop_cap: u32) -> Self {
        Self {
            group_id: turn.group_id.clone(),
            request_id: turn.request_id.clone(),
            target,
            from_turn_id: Some(turn.id.clone()),
            from_member_id: Some(turn.member_id.clone()),
            from_member_name: Some(turn.member_name.clone()),
            from_chat_turn_id: turn.chat_turn_id.clone(),
            cause: Cause::Replies,
            hop,
            hop_cap,
            title: None,
            ask: None,
            retry_of: None,
            work_id: None,
            command_id: None,
            routine: None,
            may_pass: false,
        }
    }

    /// The same work as `turn` again, asked for by `command`. Who asked for it
    /// waits for an answer now, so the member does not pass.
    #[must_use]
    pub fn again(turn: &Turn, target: Target, command: Option<&str>) -> Self {
        Self {
            group_id: turn.group_id.clone(),
            request_id: turn.request_id.clone(),
            target,
            from_turn_id: turn.from_turn_id.clone(),
            from_member_id: turn.from_member_id.clone(),
            from_member_name: turn.from_member_name.clone(),
            from_chat_turn_id: turn.from_chat_turn_id.clone(),
            cause: turn.cause,
            hop: turn.hop,
            hop_cap: turn.hop_cap,
            title: turn.title.clone(),
            ask: turn.ask.clone(),
            retry_of: Some(turn.id.clone()),
            work_id: turn.work_id.clone(),
            command_id: command.map(str::to_string),
            routine: turn.routine.clone(),
            may_pass: false,
        }
    }
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// With what the member said, if anything.
    Done(Option<String>),
    /// The member said that it has nothing to add ([`super::pass`]).
    Passed,
    Failed(&'static str),
    /// It failed: the host stopped it when the same step came so many times.
    InCircles(u32),
    /// By a person, or with what it was for.
    Stopped,
    /// By nobody: the member was busy or paused and had only heard the message,
    /// or its AI broke off by itself.
    LetGo,
}

/// Why the host refused a group request.
#[derive(Debug)]
pub enum RoomError {
    /// The conversations did not open, or not completely yet.
    Unavailable,
    Crew(CrewError),
    Invalid(String),
    TurnNotFound,
    MessageNotFound,
    /// A file of the message is not here, or belongs to another one.
    FileNotFound,
    NeedsMention,
    Archived,
    /// The turn's state does not allow it.
    TurnState(&'static str),
    Store(rusqlite::Error),
    /// The bytes of a file could not be saved.
    Disk(std::io::Error),
}

impl RoomError {
    /// The `/ws` error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "CREW_ROOMS_UNAVAILABLE",
            Self::Crew(error) => error.code(),
            Self::Invalid(_) => "VALIDATION_ERROR",
            Self::TurnNotFound | Self::MessageNotFound => "not_found",
            Self::FileNotFound => "CREW_FILE_NOT_FOUND",
            Self::NeedsMention => "CREW_GROUP_NEEDS_MENTION",
            Self::Archived => "CREW_GROUP_ARCHIVED",
            Self::TurnState(_) => "CREW_TURN_STATE",
            Self::Store(_) | Self::Disk(_) => "CREW_WRITE_FAILED",
        }
    }
}

impl std::fmt::Display for RoomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => {
                f.write_str("group conversations are not available on this host right now")
            }
            Self::Crew(error) => write!(f, "{error}"),
            Self::Invalid(message) => f.write_str(message),
            Self::TurnNotFound => f.write_str("turn not found"),
            Self::MessageNotFound => f.write_str("message not found"),
            Self::FileNotFound => f.write_str("a file of this message is not here; send it again"),
            Self::NeedsMention => f.write_str("nobody leads this group; mention who should answer"),
            Self::Archived => f.write_str("the group is archived"),
            Self::TurnState(message) => f.write_str(message),
            Self::Store(_) => f.write_str("the group's conversation could not be read or saved"),
            Self::Disk(_) => f.write_str("the file could not be saved on this host"),
        }
    }
}

impl std::error::Error for RoomError {}

impl From<CrewError> for RoomError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

impl From<rusqlite::Error> for RoomError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error)
    }
}
