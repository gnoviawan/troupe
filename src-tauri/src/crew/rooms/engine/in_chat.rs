//! What happens in a member's chat during a turn: whether its group has the
//! member ask first, the question it waits on, and the steps it took.

use std::collections::VecDeque;
use std::sync::Arc;

use serde_json::{json, Value};

use super::outside::Askers;
use super::unseen::{unseen_in, unseen_without_a_turn, Unseen};
use super::{HandOffError, RoomError, RoomsEngine, Turn};
use crate::acp::host_mcp::chat_reader::{turn_records, ReadChatError};
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::work_turn::WorkTurn;
use crate::automation::initiative::is_begun_alone;
use crate::crew::follow_up::{request_of, EDIT_TURN};
use crate::crew::from_phone::is_from_phone;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::{chat_turn_id, turn_of_chat_turn, TurnState};
use crate::crew::rooms::sink::goes_on;
use crate::crew::rooms::steps::{steps, Step};
use crate::crew::rooms::store::cut;
use crate::crew::CrewStore;
use crate::web::prompt_turn::TurnOrigin;

/// Whom the work is for that a chat turn began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkFor {
    Group(String),
    /// The user in the member's own chat.
    NoGroup,
    /// A teammate outside a group, and whoever that one works for.
    Teammates(Askers),
    /// Nobody: a member began it by itself, or it was handed off from that.
    Alone,
    /// The user, who wrote it in a messenger on their phone: in the member's
    /// own chat, or in this group.
    Phone(Option<String>),
    /// The host cannot tell. Then it counts as a group's.
    Unknown,
}

impl WorkFor {
    fn group(&self) -> Option<&str> {
        match self {
            Self::Group(group) | Self::Phone(Some(group)) => Some(group),
            _ => None,
        }
    }
}

pub(super) fn work_for(
    rooms: Option<&RoomsEngine>,
    crew: Option<&CrewStore>,
    turn_id: &str,
) -> WorkFor {
    // An edited draft goes on with the work whose request the user edited, and
    // so does a member that looks again.
    if let Some(request) = request_of(turn_id) {
        return match crew.and_then(|crew| crew.requests.turn_of(request)) {
            Some(Some(turn)) => work_for(rooms, crew, &turn),
            Some(None) => WorkFor::NoGroup,
            None => WorkFor::Unknown,
        };
    }
    if is_begun_alone(turn_id) {
        return WorkFor::Alone;
    }
    if is_from_phone(turn_id) {
        return WorkFor::Phone(None);
    }
    // The first turn of the work is lost.
    if goes_on(turn_id) {
        return WorkFor::Unknown;
    }
    match (turn_of_chat_turn(turn_id), rooms) {
        (None, _) => WorkFor::NoGroup,
        (Some(turn), Some(rooms)) => rooms.turn_for(turn),
        (Some(_), None) => WorkFor::Unknown,
    }
}

/// [`WorkFor`] of the work the chat turn `turn_id` began. It reads the store.
///
/// A group's turn in a member's own chat is from before groups had chats of
/// their own: what its sub-agents still do there asks as the group says. That
/// case is kept for one release from 2026-12-29. The others stay: the chat for
/// teammates does work of many, so who asks there goes by the turn.
pub(crate) fn installed_work_for(turn_id: &str) -> WorkFor {
    let rooms = installed();
    let crew = rooms.as_ref().map(|rooms| Arc::clone(&rooms.crew));
    let crew = crew.or_else(crate::crew::installed);
    work_for(rooms.as_deref(), crew.as_deref(), turn_id)
}

/// Whether a member asks in work the chat turn `turn_id` began even when it is
/// allowed everything: the turn is for a group that has its members ask first,
/// a teammate that asks first handed it over, the member began it by itself, the
/// user wrote it on their phone, or the host cannot tell what it is for.
///
/// Words from the phone that the user has not seen are not counted here: what
/// is told in the messenger goes by this. Whether something asks goes by
/// [`must_ask`].
#[must_use]
pub fn asks_first(turn_id: &str) -> bool {
    asks_by_itself(turn_id).is_some()
}

/// [`asks_first`], or its member has worked on words from the phone that the
/// user has not seen in Troupe ([`super::unseen`]).
#[must_use]
pub fn must_ask(turn_id: &str) -> bool {
    asks_for(turn_id).is_some()
}

/// Whether nobody asked for the work the chat turn `turn_id` began, as far as
/// the host can tell. Then only a rule allows something, and only what the
/// host recognises as harmless (`crew::harmless`).
#[must_use]
pub fn began_alone(turn_id: &str) -> bool {
    matches!(
        installed_work_for(turn_id),
        WorkFor::Alone | WorkFor::Unknown
    )
}

/// Whether the user wrote on their phone what the chat turn `turn_id` began.
/// Then a rule counts, but none for a command.
#[must_use]
pub fn began_on_phone(turn_id: &str) -> bool {
    matches!(installed_work_for(turn_id), WorkFor::Phone(_))
}

/// [`began_alone`] for work that a chat may do beside its turn, such as what a
/// command brings that runs since a turn whose beginning the host lost in a
/// restart. That asks, but a rule for it counts. Not in a chat `for_teammates`:
/// a teammate that had lost it too may have handed over what it began by
/// itself. Of the chat for a member's own ideas, the chat says that it is alone.
#[must_use]
pub fn may_be_alone(turn_id: &str, for_teammates: bool) -> bool {
    match installed_work_for(turn_id) {
        WorkFor::Alone => true,
        WorkFor::Unknown => for_teammates,
        WorkFor::Group(_) | WorkFor::NoGroup | WorkFor::Teammates(_) | WorkFor::Phone(_) => false,
    }
}

/// Whether work without a turn may be anyone's: the store of the groups did
/// not open, and only that knows what a chat worked on.
#[must_use]
pub fn cannot_tell_work() -> bool {
    installed().is_none()
}

/// Why a member's chat asks first whatever the member itself is set to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsksFor {
    /// The turn is for this group, by its name, and the group asks.
    Group(String),
    /// A sub-agent inside the member's agent, which shares the mode of the
    /// chat, still works for this group. `None` when the host cannot tell for
    /// which.
    Helper(Option<String>),
    /// The work came from this teammate outside a group, who asks first.
    Teammate(String),
    /// The member began the work by itself.
    Alone,
    /// The user wrote it on their phone.
    Phone,
    /// The member knows of words the user wrote on their phone and has not seen
    /// in Troupe, in this talk. `None` when the host cannot tell whether.
    Unseen(Unseen),
    /// The host cannot tell what the turn goes on with.
    Unknown,
}

/// Why a member asks in the work the chat turn `turn_id` began, if it does.
fn asks_for(turn_id: &str) -> Option<AsksFor> {
    asks_by_itself(turn_id).or_else(|| unseen_in(turn_id).map(AsksFor::Unseen))
}

/// [`asks_for`] as the work itself says.
fn asks_by_itself(turn_id: &str) -> Option<AsksFor> {
    let whom = installed_work_for(turn_id);
    let on_phone = matches!(whom, WorkFor::Phone(_)).then_some(AsksFor::Phone);
    let group = match whom {
        WorkFor::NoGroup | WorkFor::Phone(None) => return on_phone,
        WorkFor::Alone => return Some(AsksFor::Alone),
        WorkFor::Unknown => return Some(AsksFor::Unknown),
        WorkFor::Teammates(askers) => {
            let rooms = installed();
            return rooms.map_or(Some(AsksFor::Unknown), |rooms| rooms.who_asks(&askers));
        }
        WorkFor::Group(group) | WorkFor::Phone(Some(group)) => group,
    };
    let Some(rooms) = installed() else {
        return Some(AsksFor::Unknown);
    };
    if !rooms.group_asks_first(&group) {
        return on_phone;
    }
    let crew = rooms.crew.state();
    let name = crew.group(&group).map(|group| group.name.clone());
    Some(name.map_or(AsksFor::Unknown, AsksFor::Group))
}

/// Who has `chat` of a member ask first in the turn `turn`, which is about to
/// start there: what [`asks_first`] will say of it, or a helper that shares the
/// mode of the chat.
#[must_use]
pub fn turn_asks_for(chat: &str, turn: Option<&str>, origin: TurnOrigin) -> Option<AsksFor> {
    let Some(rooms) = installed() else {
        // The store of the groups did not open, so what a turn goes on with is
        // not known.
        let asks = turn.and_then(asks_for);
        return asks.or_else(|| unseen_without_a_turn(chat).map(AsksFor::Unseen));
    };
    let began = turn.map(|turn| rooms.sink.will_work_for(chat, turn, origin));
    let asks = match &began {
        Some(began) => asks_for(began),
        None => unseen_without_a_turn(chat).map(AsksFor::Unseen),
    };
    asks.or_else(|| helper_asks_for(&rooms.sink.helpers_of(chat)))
}

/// The earlier turn that the turn `turn`, about to start in the member's chat
/// `chat`, goes on with.
#[must_use]
pub fn goes_on_with(chat: &str, turn: &str, origin: TurnOrigin) -> Option<String> {
    let began = installed()?.sink.will_work_for(chat, turn, origin);
    (began != turn).then_some(began)
}

/// Who has `chat` of a member ask first in what it does now. Without the store
/// of the groups nobody knows what that is, so it counts as unknown for every
/// member's chat, also one that only did the member's own work.
#[must_use]
pub fn open_work_asks_for(chat: &str) -> Option<AsksFor> {
    let Some(rooms) = installed() else {
        return Some(AsksFor::Unknown);
    };
    let open = rooms.sink.open_work_of_member(chat);
    open.and_then(|began| asks_for(&began))
        .or_else(|| helper_asks_for(&rooms.sink.helpers_of(chat)))
        .or_else(|| helper_asks_for(&rooms.sink.reported_in(chat)))
}

fn helper_asks_for(helpers: &[String]) -> Option<AsksFor> {
    let asks = helpers.iter().find_map(|turn| asks_for(turn))?;
    Some(match asks {
        AsksFor::Group(group) => AsksFor::Helper(Some(group)),
        AsksFor::Helper(group) => AsksFor::Helper(group),
        AsksFor::Teammate(name) => AsksFor::Teammate(name),
        AsksFor::Phone => AsksFor::Phone,
        AsksFor::Alone | AsksFor::Unknown | AsksFor::Unseen(_) => AsksFor::Helper(None),
    })
}

/// Whether the work the chat turn `turn_id` began is a group's, or may be.
#[must_use]
pub fn is_for_a_group(turn_id: &str) -> bool {
    matches!(
        installed_work_for(turn_id),
        WorkFor::Group(_) | WorkFor::Phone(Some(_)) | WorkFor::Unknown
    )
}

/// The turn that began the work `chat` does, or did last when it is idle. One
/// that goes on with earlier work when the host does not know which.
#[must_use]
pub fn chat_turn_of(chat: &str) -> Option<String> {
    let rooms = installed()?;
    rooms.sink.works_for(chat).map(before_edit)
}

/// [`chat_turn_of`] for a member's chat only: nothing else has a group's rule.
#[must_use]
pub fn member_turn_of(chat: &str) -> Option<String> {
    let rooms = installed()?;
    rooms.sink.work_of_member(chat).map(before_edit)
}

/// The turn whose request the user edited, or wants looked at again, when
/// `turn` tells the member so.
pub(super) fn before_edit(turn: String) -> String {
    let edited = request_of(&turn).and_then(|request| {
        let rooms = installed().map(|rooms| Arc::clone(&rooms.crew));
        let crew = rooms.or_else(crate::crew::installed)?;
        crew.requests.turn_of(request)?
    });
    edited.unwrap_or(turn)
}

/// A sub-agent inside the own agent of the member of `chat` works for `work`
/// until that is dropped.
pub fn helper_works(chat: &str, work: &Arc<WorkTurn>) {
    if let Some(rooms) = installed() {
        rooms.sink.helper_works(chat, work);
    }
}

/// A sub-agent told the member's chat `chat` what it did for `turn`. The chat
/// may go on with that in a turn that is for something else, or by itself after
/// it. The end of the next turn drops it. Nothing for what the chat does
/// anyway, and for the member's own work, unless that asks.
pub fn reports_to(chat: &str, turn: &str) {
    let Some(rooms) = installed() else {
        return;
    };
    let of_chat = rooms.sink.open_work_of_member(chat).map(before_edit);
    let counts = installed_work_for(turn) != WorkFor::NoGroup || must_ask(turn);
    if of_chat.as_deref() != Some(turn) && counts {
        rooms.sink.reported(chat, turn);
    }
}

/// The turns of [`reports_to`] that the member's chat `chat` may go on with.
#[must_use]
pub fn reported_in(chat: &str) -> Vec<String> {
    installed().map_or_else(Vec::new, |rooms| rooms.sink.reported_in(chat))
}

/// The turns the own agent of the member of `chat` works for now: the one of
/// the chat, what was reported to it, and those of the sub-agents inside the
/// agent.
#[must_use]
pub fn at_work_in(chat: &str) -> Vec<String> {
    let Some(rooms) = installed() else {
        return Vec::new();
    };
    rooms.at_work_in(chat)
}

/// [`chat_turn_of`] for a chat whose agent says that it runs `active`.
#[must_use]
pub fn work_turn(chat: &str, active: Option<String>) -> Option<String> {
    match active {
        Some(turn) if !goes_on(&turn) => Some(before_edit(turn)),
        active => chat_turn_of(chat).or(active),
    }
}

/// Tells that the turn `wake`, about to start in `chat`, reports a sub-agent
/// that the turn `asks_as` started: `wake` itself when that turn is not known.
/// Nothing for a chat that is no member's, which takes no such turn.
pub fn wakes_for(chat: &str, wake: &str, asks_as: String) {
    if let Some(rooms) = installed().filter(|rooms| rooms.is_member_chat(chat)) {
        rooms.sink.wakes_for(chat, wake, asks_as);
    }
}

impl RoomsEngine {
    fn turn_for(&self, id: &str) -> WorkFor {
        match self.store.turn(id) {
            Ok(Some(turn)) => match &turn.group_id {
                Some(group) => self.group_work(group, &turn),
                None => self.outside_groups(&turn).unwrap_or_else(|error| {
                    log::warn!("[crew-rooms] what began turn {id} could not be read: {error}");
                    WorkFor::Unknown
                }),
            },
            Ok(None) => {
                log::warn!("[crew-rooms] turn {id} is not there; its member asks");
                WorkFor::Unknown
            }
            Err(error) => {
                log::warn!("[crew-rooms] turn {id} could not be read; its member asks: {error}");
                WorkFor::Unknown
            }
        }
    }

    /// For whom `turn` in `group` is, by the message that began it all.
    fn group_work(&self, group: &str, turn: &Turn) -> WorkFor {
        match self.store.written_in(&turn.request_id) {
            Ok(None) => WorkFor::Group(group.to_string()),
            Ok(Some(_)) => WorkFor::Phone(Some(group.to_string())),
            Err(error) => {
                log::warn!(
                    "[crew-rooms] where turn {} was written could not be read: {error}",
                    turn.id
                );
                WorkFor::Unknown
            }
        }
    }

    /// See [`at_work_in`].
    pub(super) fn at_work_in(&self, chat: &str) -> Vec<String> {
        let mut turns = self.sink.reported_in(chat);
        turns.extend(self.sink.open_work_of_member(chat).map(before_edit));
        turns.extend(self.sink.helpers_of(chat));
        turns
    }

    /// For whom `turn` is, which is in no group: for whom the work is that it
    /// was handed off from in the first place, and for the teammates it came
    /// through.
    pub(super) fn outside_groups(&self, turn: &Turn) -> rusqlite::Result<WorkFor> {
        let read;
        let first = if turn.is_own() {
            turn
        } else {
            read = self.store.turn(&turn.request_id)?;
            let Some(first) = &read else {
                log::warn!("[crew-rooms] what began turn {} is not known", turn.id);
                return Ok(WorkFor::Unknown);
            };
            first
        };
        let itself = |began: &&str| turn_of_chat_turn(began) == Some(first.id.as_str());
        let began = first.chat_turn_id.as_deref().filter(|began| !itself(began));
        let whom = began.map_or(WorkFor::NoGroup, |began| {
            work_for(Some(self), Some(self.crew.as_ref()), began)
        });
        let mut askers = match whom {
            WorkFor::NoGroup => Askers::default(),
            WorkFor::Teammates(askers) => askers,
            whom => return Ok(whom),
        };
        let Some(more) = self.store.askers(turn)? else {
            log::warn!("[crew-rooms] who handed turn {} over is not known", turn.id);
            return Ok(WorkFor::Unknown);
        };
        askers.extend(more);
        Ok(if askers.is_empty() {
            WorkFor::NoGroup
        } else {
            WorkFor::Teammates(askers)
        })
    }

    fn group_asks_first(&self, group: &str) -> bool {
        let crew = self.crew.state();
        crew.group(group)
            .is_none_or(|group| group.approvals != SubagentApprovals::AllowAll)
    }

    /// Refuses a hand-off from `chat` that would leave the group its work is
    /// for, or would hide that the member began the work by itself or that the
    /// user wrote it on their phone. It is stored below `root`, the first turn of the chat's newest work, which is
    /// not that work's when the host woke the chat for an earlier one or hands
    /// an edited draft over.
    pub(super) fn check_stays_in_group(&self, chat: &str, root: &str) -> Result<(), HandOffError> {
        let for_whom = |turn: &str| work_for(Some(self), Some(self.crew.as_ref()), turn);
        let began = self.sink.works_for(chat).ok_or(HandOffError::NoTurn)?;
        let here = for_whom(root);
        // An edited draft goes out in a turn that is stored without a group,
        // also when the draft was a group's.
        let stays_in = |group: &str| !root.starts_with(EDIT_TURN) && here.group() == Some(group);
        // Stored below `root` it would no longer ask as this work does.
        let hides = |whom: &WorkFor| match whom {
            WorkFor::NoGroup | WorkFor::Group(_) => false,
            WorkFor::Phone(_) => !matches!(here, WorkFor::Alone | WorkFor::Phone(_)),
            WorkFor::Teammates(askers) => {
                here != *whom
                    && !matches!(here, WorkFor::Alone | WorkFor::Phone(_))
                    && self.who_asks(askers).is_some()
            }
            WorkFor::Alone => here != *whom,
            WorkFor::Unknown => true,
        };
        let leaves = |whom: &WorkFor| whom.group().is_some_and(|group| !stays_in(group));
        if began != root || root.starts_with(EDIT_TURN) {
            let whom = for_whom(&began);
            if leaves(&whom) {
                return Err(HandOffError::GroupWork);
            }
            if hides(&whom) {
                return Err(HandOffError::LostTurn);
            }
        }
        // A sub-agent inside the member's agent calls the tool as the member,
        // so one that works for another group may be who asks.
        let helpers = self.sink.helpers_of(chat);
        let elsewhere = helpers.iter().any(|turn| {
            let whom = for_whom(turn);
            leaves(&whom) || hides(&whom)
        });
        if elsewhere {
            return Err(HandOffError::GroupHelper);
        }
        Ok(())
    }

    /// A question was raised, answered or withdrawn in `chat`: the turn it
    /// works on shows the oldest one of its own that waits. Late work shows the
    /// oldest of the chat, which has no other work then.
    pub(crate) fn question_changed(&self, chat: &str) {
        self.asking_changed(chat);
        let questions = self.relay.question_rendezvous();
        let late = self.sink.late(chat);
        let is_late = late.is_some();
        let asks_now = || {
            let questions = questions.as_ref();
            questions.is_some_and(|questions| !questions.pending_requests(chat).is_empty())
        };
        let entry = match late {
            Some(late) => late.entry.or_else(|| {
                // Only a question makes the entry, not the end of one.
                asks_now().then(|| self.late_entry(chat)).flatten()
            }),
            None => self
                .sink
                .open_root(chat)
                .and_then(|root| turn_of_chat_turn(&root).map(str::to_string)),
        };
        let Some(turn) = entry else {
            return;
        };
        if self.relay.waits_for_user(chat) {
            if let Err(error) = self.store.asked(&turn) {
                log::warn!("[crew-rooms] that turn {turn} asked was not saved: {error}");
            }
        }
        let changed = {
            // Whoever stores last has read last.
            let _one_at_a_time = self.questions.lock();
            let waiting = questions.as_ref().and_then(|questions| {
                if is_late {
                    return questions.pending_requests(chat).into_iter().next();
                }
                questions.oldest_of_turn(chat, &chat_turn_id(&turn))
            });
            self.show_question(&turn, waiting.as_ref().map(question))
        };
        match changed {
            Ok(Some(changed)) => self.send_changes(&[changed]),
            Ok(None) => {}
            Err(error) => {
                log::warn!("[crew-rooms] the question of turn {turn} was not saved: {error}");
            }
        }
    }

    /// Most calls change nothing, and a write that finds that out still takes
    /// the database.
    fn show_question(&self, turn: &str, question: Option<Value>) -> rusqlite::Result<Option<Turn>> {
        let shown = self.store.turn(turn)?;
        if shown.is_none_or(|t| t.state != TurnState::Running || t.question == question) {
            return Ok(None);
        }
        self.store.set_question(turn, question.as_ref())
    }

    /// The tools the member used in the turn `id`, oldest first, as far as
    /// its chat has saved them. None when the chat is gone.
    pub async fn turn_steps(&self, id: &str) -> Result<Vec<Step>, RoomError> {
        let turn = self.store.turn(id)?.ok_or(RoomError::TurnNotFound)?;
        let (Some(chat), Some(chat_turn), Some(persistence)) =
            (turn.chat_id, turn.chat_turn_id, self.acp.persistence())
        else {
            return Ok(Vec::new());
        };
        let known = self.prompts.lock().get(&chat_turn);
        match turn_records(&persistence, &chat, &chat_turn, known).await {
            Ok((records, prompt)) => {
                if let Some(prompt) = prompt {
                    self.prompts.lock().keep(chat_turn, prompt);
                }
                Ok(steps(&records))
            }
            Err(ReadChatError::NotFound) => Ok(Vec::new()),
            Err(ReadChatError::Failed(error)) => {
                log::warn!("[crew-rooms] the steps of turn {id} could not be read: {error}");
                Err(RoomError::Unavailable)
            }
        }
    }
}

/// Where the turns somebody read the steps of begin in their chats, newest
/// last, so that following a turn does not read the whole chat each time.
#[derive(Default)]
pub(super) struct Prompts(VecDeque<(String, u64)>);

impl Prompts {
    const MOST: usize = 64;

    fn get(&self, chat_turn: &str) -> Option<u64> {
        let known = self.0.iter().find(|(turn, _)| turn == chat_turn)?;
        Some(known.1)
    }

    fn keep(&mut self, chat_turn: String, seq: u64) {
        self.0.retain(|(turn, _)| *turn != chat_turn);
        if self.0.len() == Self::MOST {
            self.0.pop_front();
        }
        self.0.push_back((chat_turn, seq));
    }
}

/// The most a question takes in a turn, which every delta and page repeats.
const MAX_QUESTION_BYTES: usize = 4096;
const MAX_OPTIONS: usize = 20;
const MAX_OPTION_BYTES: usize = 256;

/// A `question_request` as a turn shows it. An option has a `value` when that
/// is not its label: it is what an answer sends. `truncated` is there when the
/// member's chat shows more.
pub(super) fn question(request: &Value) -> Value {
    let all = request["options"].as_array();
    let all = all.map_or(&[][..], Vec::as_slice);
    let too_long = |text: &Value| text.as_str().is_some_and(|t| t.len() > MAX_OPTION_BYTES);
    // An answer needs the whole value, so an option with a long one goes.
    let options: Vec<&Value> = all
        .iter()
        .filter(|option| !too_long(&option["label"]) && !too_long(&option["value"]))
        .take(MAX_OPTIONS)
        .collect();
    let whole = request["question"].as_str().unwrap_or_default();
    let text = cut(whole, MAX_QUESTION_BYTES);
    let mut truncated = options.len() < all.len() || text.len() < whole.len();
    let several = request["multiSelect"].as_bool().unwrap_or(false)
        || options
            .iter()
            .any(|option| option["cardinality"] == "multi");
    let shown: Vec<Value> = options
        .iter()
        .map(|option| {
            let mut shown = json!({ "label": option["label"] });
            if let Some(description) = option["description"].as_str() {
                truncated |= description.len() > MAX_OPTION_BYTES;
                shown["description"] = json!(cut(description, MAX_OPTION_BYTES));
            }
            if option["value"].is_string() && option["value"] != option["label"] {
                shown["value"] = option["value"].clone();
            }
            shown
        })
        .collect();
    let mut question = json!({
        "questionId": request["questionId"],
        "agentId": request["agentId"],
        "text": text,
        "options": shown,
        "multiSelect": several,
        "allowFreeText": request["allowFreeText"].as_bool().unwrap_or(false),
    });
    if truncated {
        question["truncated"] = json!(true);
    }
    question
}
