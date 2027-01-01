//! What the crew asks the person: a yes to something, or an answer. It is told
//! in the talk with the words of the card in Troupe, and answered there as far
//! as that is safe.
//!
//! [`Asks::go_round`] compares what waits with what was told. It keeps no list
//! of its own of what waits: the ledger of the requests and the tickets of the
//! questions say that, so a request that ended in any way, a restart included,
//! is over there too.
//!
//! What may be answered from a phone is in one place, [`Asks::ask_for`]. It is
//! asked when the message is made and again at the press, and only when both
//! say the same does a yes count ([`press`]). In doubt there is no yes: then the
//! message says to open Troupe.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use troupe_crew_words::requests::ApprovalRequest as Card;

use super::clock::patience_ms;
use super::link::{plain, Messenger};
use super::routing::To;
use super::store::{self, Ask, Link, LinkState, MessengerStore, Told, CODE_LENGTH};
use super::{words, Courier, Kind, Out, Words};
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::approvals::lets_commands_through;
use crate::crew::place::Place;
use crate::crew::requests::{ApprovalRequest, RequestState};
use crate::crew::rooms::{
    asks_first, began_on_phone, chat_turn_of, installed_work_for, RoomsEngine, WorkFor,
};
use crate::crew::{CrewMember, CrewState, CrewStore};

mod file_change;
mod press;
mod question;
mod request;

use question::Asked;
pub(super) use question::Questions;

/// How soon something is looked at again that is about to change.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1000 });
/// How often what was told is compared with what waits, whatever wakes this.
const NOW_AND_THEN: Duration = Duration::from_secs(10);
/// A request is recorded a moment before anybody can answer it.
const APPEARS_WITHIN_MS: i64 = 10_000;
/// Who answered is noted a moment after the answer.
const NOTED_WITHIN_MS: i64 = if cfg!(test) { 200 } else { 2000 };

/// How much of each part goes in a message.
struct Cut {
    characters: usize,
    parts: usize,
}

const CUTS: [Cut; 4] = [
    Cut::to(usize::MAX, usize::MAX),
    Cut::to(1500, 20),
    Cut::to(400, 8),
    Cut::to(120, 5),
];

impl Cut {
    const fn to(characters: usize, parts: usize) -> Self {
        Self { characters, parts }
    }

    /// The beginning of `text`, and `cuts` when that is not all.
    fn cut(&self, text: &str, cuts: &mut bool) -> String {
        if text.chars().count() <= self.characters {
            return text.to_string();
        }
        *cuts = true;
        let short: String = text.chars().take(self.characters).collect();
        format!("{}…", short.trim_end())
    }
}

/// How long to wait before the person is told, for they may be at the computer:
/// then it is answered there first and never told. Whoever began the work in the
/// talk (`is_from_there`) looks there and hears of it at once. Whether it makes a
/// sound is found out when it goes ([`rings`](super::rings)).
fn waits_ms(is_from_there: bool) -> i64 {
    if is_from_there {
        0
    } else {
        patience_ms()
    }
}

/// Somebody who waits for the person.
struct Wait {
    /// Of the request or the question.
    id: String,
    chat: String,
    member: CrewMember,
    place: Place,
    turn_id: Option<String>,
    since: i64,
    asks: What,
}

enum What {
    Request(Box<Card>),
    Question(Asked),
    /// Only Troupe can show it. These words say what it is.
    InTroupe(&'static str),
}

/// What may be told of the work that somebody waits in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tells {
    All,
    /// It is for a group that keeps to itself.
    Nothing,
    /// The host cannot tell for whom it is.
    Unknown,
}

pub(super) struct Asks<'a> {
    pub messenger: &'a Arc<Messenger>,
    pub courier: &'a Arc<dyn Courier>,
    pub store: &'a MessengerStore,
    pub link: &'a Link,
    pub rooms: &'a Arc<RoomsEngine>,
    pub crew: &'a CrewState,
    pub now: i64,
}

impl Asks<'_> {
    /// Tells what is new, and has the messages of what is over say so. Answers
    /// when to look again at the latest, if anything waits.
    pub(super) fn go_round(&self) -> store::Result<Option<Duration>> {
        let waits = self.waits();
        let questions = &self.messenger.queue.questions;
        questions.keep(|id| waits.iter().any(|wait| wait.id == id));
        let is_settled = self.end(&waits)?;
        let next = self.tell(&waits)?;
        let soon = (!is_settled).then_some(SOON);
        let watches = (!waits.is_empty()).then_some(NOW_AND_THEN);
        Ok(soon.into_iter().chain(next).chain(watches).min())
    }

    /// Whether something waits in `chat` that was told in the talk.
    pub(super) fn was_told_in(&self, chat: &str) -> store::Result<bool> {
        for wait in self.waits().iter().filter(|wait| wait.chat == chat) {
            if self.store.told(&wait.id)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Everything that waits for the person in a chat of somebody on the crew,
    /// the requests first.
    fn waits(&self) -> Vec<Wait> {
        let mut all = self.requests();
        let own = self.crew.members.iter();
        let own = own.filter_map(|member| member.chat_id.as_ref());
        let others = self.crew.place_chats.iter().map(|chat| &chat.chat_id);
        let chats: BTreeSet<&String> = own.chain(others).collect();
        for chat in chats {
            all.extend(self.questions(chat));
        }
        all
    }

    fn requests(&self) -> Vec<Wait> {
        let ledger = &self.rooms.crew_store().requests;
        let is_pending = |one: &ApprovalRequest| one.state == RequestState::Pending;
        if !ledger.read(|all, _| all.iter().any(is_pending)) {
            return Vec::new();
        }
        let view = ledger.view();
        let all = view["requests"].as_array().into_iter().flatten();
        let cards = all.filter_map(|one| card_of(one.clone()));
        let waits = cards.filter(Card::is_pending).filter_map(|card| {
            let (id, chat) = (card.request_id.clone(), card.session_id.clone());
            let turn_id = card.turn_id.clone();
            let since = i64::try_from(card.created_at).unwrap_or(self.now);
            self.wait(id, &chat, turn_id, since, What::Request(Box::new(card)))
        });
        waits.collect()
    }

    fn questions(&self, chat: &str) -> Vec<Wait> {
        let screens = self.rooms.screens();
        let questions = screens.question_rendezvous();
        let questions = questions.map_or_else(Vec::new, |all| all.pending_requests(chat));
        let questions = questions
            .into_iter()
            .map(|one| ("questionId", What::Question(Asked::of(&one)), one));
        let forms = screens.elicitations().pending_requests(chat).into_iter();
        let forms = forms.map(|one| ("requestId", What::InTroupe(words::ASKS_WITH_FORM), one));
        let apps = screens.mcp_installs().pending_requests(chat).into_iter();
        let apps = apps.map(|one| ("requestId", What::InTroupe(words::WANTS_APP), one));
        let all = questions.chain(forms).chain(apps);
        let waits = all.filter_map(|(id, asks, payload)| {
            let id = payload[id].as_str()?.to_string();
            let since = self.messenger.queue.questions.since(&id, self.now);
            self.wait(id, chat, chat_turn_of(chat), since, asks)
        });
        waits.collect()
    }

    /// `None` when the one who asks is not on the crew any more.
    fn wait(
        &self,
        id: String,
        chat: &str,
        turn_id: Option<String>,
        since: i64,
        asks: What,
    ) -> Option<Wait> {
        let (member, place) = self.rooms.crew_store().member_and_place(chat)?;
        Some(Wait {
            id,
            chat: chat.to_string(),
            member: self.crew.member(member.as_str())?.clone(),
            place,
            turn_id,
            since,
            asks,
        })
    }

    /// Whom the work is for that `wait` came up in.
    fn work(wait: &Wait) -> Option<WorkFor> {
        wait.turn_id.as_deref().map(installed_work_for)
    }

    /// Whether the work that `wait` came up in asks before it acts. Then an
    /// answer from a phone decides nothing alone. Of a teammate who acts without
    /// asking, the host has to know what the work is. A rule that lets commands
    /// through counts in all work but that from a phone: there, too, an answer
    /// would say what is run.
    fn asks_before_it_acts(&self, wait: &Wait) -> bool {
        let is_from_there = wait.turn_id.as_deref().is_some_and(began_on_phone);
        if !is_from_there && lets_commands_through(&self.crew.rules, &wait.member.id) {
            return false;
        }
        wait.member.approvals != SubagentApprovals::AllowAll
            || wait.turn_id.as_deref().is_some_and(asks_first)
            || self.rooms.crew_store().asks_for_its_place(&wait.chat)
    }

    /// What may be told of `wait`, which came up in `work`.
    fn tells(&self, wait: &Wait, work: Option<&WorkFor>) -> Tells {
        let group = match (&wait.place, work) {
            (Place::Group { id }, _) => id,
            (_, Some(WorkFor::Group(id) | WorkFor::Phone(Some(id)))) => id,
            (_, Some(WorkFor::Unknown)) | (Place::Teammates, None) => return Tells::Unknown,
            _ => return Tells::All,
        };
        match self.crew.group(group) {
            Some(group) if !group.keeps_to_itself => Tells::All,
            _ => Tells::Nothing,
        }
    }

    /// Ends what was told and waits no more. Answers whether all that is over
    /// could be ended.
    fn end(&self, waits: &[Wait]) -> store::Result<bool> {
        let tells = |wait: &Wait| self.tells(wait, Self::work(wait).as_ref());
        let mut is_settled = true;
        for told in self.store.open_asks()? {
            if self.messenger.queue.questions.is_answered(&told.id) {
                continue;
            }
            let last = if told.asks == store::Asks::InPrivate {
                if waits.iter().any(|wait| tells(wait) == Tells::Nothing) {
                    continue;
                }
                self.ends(&told, words::NOT_WAITING)
            } else {
                match waits.iter().find(|wait| wait.id == told.id) {
                    // The group began to keep to itself: nothing of it stays.
                    Some(wait) if tells(wait) == Tells::Nothing => plain(words::NOW_PRIVATE),
                    Some(_) => continue,
                    None => match self.outcome(&told.id) {
                        Some(outcome) => self.ends(&told, &outcome),
                        None => {
                            is_settled = false;
                            continue;
                        }
                    },
                }
            };
            self.store.ask_is_over(&told.id, &last, self.now)?;
        }
        Ok(is_settled)
    }

    /// Tells what was not told yet. Answers when more of it can be.
    fn tell(&self, waits: &[Wait]) -> store::Result<Option<Duration>> {
        let is_on = self.link.person.is_some() && self.link.state == LinkState::On;
        if !is_on || self.messenger.host.policy.is_off() {
            return Ok(None);
        }
        let mut next: Option<Duration> = None;
        let mut again = |after: Duration| next = Some(next.map_or(after, |next| next.min(after)));
        let mut in_private = None;
        for wait in waits {
            let work = Self::work(wait);
            let is_from_there = matches!(work, Some(WorkFor::Phone(_)));
            if !self.link.tells && !is_from_there {
                continue;
            }
            let tells = self.tells(wait, work.as_ref());
            if tells != Tells::Nothing && self.store.told(&wait.id)?.is_some() {
                continue;
            }
            let left = wait.since + waits_ms(is_from_there) - self.now;
            if left > 0 {
                again(Duration::from_millis(left.unsigned_abs()));
                continue;
            }
            let ask = match tells {
                Tells::Nothing => {
                    in_private = in_private.or(Some(wait));
                    continue;
                }
                Tells::Unknown => Some(self.only_says(wait, None, words::SOMEBODY)),
                Tells::All => self.ask_for(wait),
            };
            let Some(ask) = ask else {
                if self.now - wait.since < APPEARS_WITHIN_MS {
                    again(SOON);
                }
                continue;
            };
            self.store.ask(&ask, self.now)?;
        }
        if let Some(wait) = in_private {
            self.tell_in_private(wait)?;
        }
        Ok(next)
    }

    /// One message for all that wait in groups that keep to themselves.
    fn tell_in_private(&self, first: &Wait) -> store::Result<()> {
        let is_private = |told: &Told| told.asks == store::Asks::InPrivate;
        if self.store.open_asks()?.iter().any(is_private) {
            return Ok(());
        }
        let mut ask = self.only_says(first, None, words::IN_PRIVATE);
        ask.asks = store::Asks::InPrivate;
        ask.id = format!("private:{}", first.id);
        self.store.ask(&ask, self.now).map(drop)
    }

    /// The message for `wait`, with the answers that can be given there. `None`
    /// when it is not its turn yet. Nothing in it is cut or left out when it has
    /// a yes.
    fn ask_for(&self, wait: &Wait) -> Option<Ask> {
        match &wait.asks {
            What::Request(card) => self.request(wait, card),
            What::Question(asked) => Some(self.question(wait, asked)),
            What::InTroupe(says) => {
                let says = format!("{says}\n\n{}", words::ANSWER_IN_TROUPE);
                Some(self.only_says(wait, Some(self.who(wait)), &says))
            }
        }
    }

    /// A message that only leads to Troupe. Without `who` it tells nobody's name
    /// and has no button either.
    fn only_says(&self, wait: &Wait, who: Option<String>, says: &str) -> Ask {
        Ask {
            id: wait.id.clone(),
            asks: store::Asks::InTroupe,
            to: who.is_some().then(|| self.to(wait).key()),
            opens: who.as_ref().and_then(|_| self.opens()),
            out: Out {
                who: who.map(Into::into),
                ..plain(says)
            },
            answers: Vec::new(),
            turn_id: None,
        }
    }

    /// The button that opens Troupe, when a phone can reach it.
    fn opens(&self) -> Option<(String, String)> {
        let link = (self.messenger.host.opens_at)()?;
        Some((words::TO_TROUPE.to_string(), link))
    }

    /// Who asks, on the line over the words.
    fn who(&self, wait: &Wait) -> String {
        let name = &wait.member.name;
        let group = wait.place.group().and_then(|id| self.crew.group(id));
        group.map_or_else(|| name.clone(), |group| words::in_group(name, &group.name))
    }

    /// Whom an answer to the message is for.
    fn to(&self, wait: &Wait) -> To {
        let member = wait.member.id.clone();
        match wait.place.group() {
            Some(group) => To::Group {
                id: group.to_string(),
                members: vec![member],
            },
            None => To::Member(member),
        }
    }

    fn fits(&self, ask: &Ask) -> bool {
        // As long as a real one.
        let codes = vec!["0".repeat(CODE_LENGTH); ask.answers.len()];
        self.courier.fits(&ask.message(codes)).is_ok()
    }

    /// What `make` makes with nothing cut, or as much of it as goes in one
    /// message.
    fn as_much_as_fits(&self, make: impl Fn(&Cut) -> Ask) -> Ask {
        let [most @ .., least] = CUTS;
        let fits = most.iter().map(&make).find(|ask| self.fits(ask));
        fits.unwrap_or_else(|| make(&least))
    }

    /// What became of the request `id`, as the ledger has it. `None` when it is
    /// about to be noted who answered.
    fn outcome(&self, id: &str) -> Option<String> {
        // Of a question nobody keeps what became of it. A request that still
        // waits is of somebody who was let go.
        let Some((request, card)) = resolved(self.rooms.crew_store(), id) else {
            return Some(words::NOT_WAITING.to_string());
        };
        let answer = request.answer.as_ref();
        let is_unnamed = request.state == RequestState::Answered
            && answer.is_some_and(|answer| answer.device_name.is_none());
        let at = i64::try_from(request.resolved_at()).unwrap_or(0);
        if is_unnamed && (0..NOTED_WITHIN_MS).contains(&(self.now - at)) {
            return None;
        }
        let member = request.member_id.as_deref();
        let member = member.and_then(|id| self.crew.member(id));
        let name = member.map_or("Your teammate", |member| member.name.as_str());
        let outcome = card.outcome(name, Some(&device_id(self.link.kind)));
        Some(if is_unnamed {
            format!("{}{}", outcome.trim_end_matches('.'), words::ON_COMPUTER)
        } else {
            outcome
        })
    }

    fn ends(&self, told: &Told, outcome: &str) -> Out {
        ended(&**self.courier, told, outcome)
    }
}

/// What `told` says in the end: the same, with `outcome` under it. What to do
/// about it is not said any more. When that is too long for one message only its
/// first line stays.
pub(super) fn ended(courier: &dyn Courier, told: &Told, outcome: &str) -> Out {
    let Some(out) = &told.out else {
        return plain(outcome);
    };
    let (Words::Exact(said) | Words::Markdown(said)) = &out.words;
    let mut said = said.trim_end();
    let hints = [
        words::OPEN_TROUPE,
        words::ANSWER_IN_TROUPE,
        words::own_words(true),
        words::own_words(false),
    ];
    while let Some(left) = hints.iter().find_map(|hint| said.strip_suffix(hint)) {
        said = left.trim_end();
    }
    let with = |said: &str| Out {
        words: Words::Exact(format!("{said}\n\n{outcome}").into()),
        buttons: Vec::new(),
        ..out.clone()
    };
    let whole = with(said);
    if courier.fits(&whole).is_ok() {
        return whole;
    }
    let first: String = said
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect();
    with(&first)
}

/// The request `id` when it waits no more, and as the screens get it.
fn resolved(crew: &CrewStore, id: &str) -> Option<(ApprovalRequest, Card)> {
    let find = |all: &[ApprovalRequest]| {
        let mut over = all.iter().filter(|one| one.state != RequestState::Pending);
        over.find(|one| one.request_id == id).cloned()
    };
    let request = crew.requests.read(|all, _| find(all))?;
    let card = card_of(serde_json::to_value(&request).ok()?)?;
    Some((request, card))
}

/// A request as the screens get it, which has the words of its card.
fn card_of(view: Value) -> Option<Card> {
    serde_json::from_value(view).ok()
}

/// What the ledger calls a phone with this messenger.
fn device_id(kind: Kind) -> String {
    format!("messenger:{}", kind.id())
}
