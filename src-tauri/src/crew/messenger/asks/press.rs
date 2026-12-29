//! The answer of the person: a press on a button, or a message to a teammate who
//! asked something.
//!
//! A press counts only when the message would be made the same way now, with the
//! same button, and a yes only to the same words. Only then is it taken, and
//! what became of it is read from the ledger and not guessed.

use std::sync::Arc;

use serde_json::{json, Value};
use troupe_crew_words::requests::RequestState;

use super::{device_id, resolved, Ask, Asked, Asks, Tells, Wait, What};
use crate::crew::messenger::letter::{message, Letter};
use crate::crew::messenger::link::{plain, Messenger};
use crate::crew::messenger::routing::{after_name, is_only_a_name};
use crate::crew::messenger::store::{self, Inbound, PressFor, Pressed};
use crate::crew::messenger::{words, Courier, Kind, Mark, Out, Press, PressId, Words};
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::RoomsEngine;
use crate::crew::CrewStore;
use crate::web::answer_outside::{ready, NotNow, Outside, Ready};
use crate::web::permissions::{QuestionRespondOutcome, RespondError};
use crate::web::sink::{ClientId, SteerHold};

/// The clock of the messenger may be this much behind the one here.
const CLOCKS_DIFFER_MS: i64 = 120_000;
/// So much of an answer in the person's own words stands under the question.
const MOST_SAID: usize = 200;

/// What the press does now.
enum Means {
    Counts(Ready),
    /// Nothing. This is said.
    Not(&'static str),
}

impl Asks<'_> {
    /// The button `press` answers the request `id` with `option`. What came of
    /// it is said on the phone when it is known.
    pub(in crate::crew::messenger) fn answer_request(
        &self,
        press: &Press,
        id: &str,
        option: &str,
    ) -> store::Result<()> {
        let pressed = PressFor::Request {
            request_id: id.to_string(),
            option_id: option.to_string(),
        };
        let ready = match self.request_means(id, option, &pressed)? {
            Means::Counts(ready) => ready,
            Means::Not(says) => return self.does_not_count(press, id, says),
        };
        if self.store.press(&press.code)? != Pressed::Now(pressed) {
            return self.does_not_count(press, id, words::NOT_WAITING);
        }
        let by = Outside {
            device_id: device_id(self.link.kind),
            device_name: self.link.kind.name().to_string(),
            answered_by: self.link.kind.name().to_string(),
        };
        let messenger = Arc::clone(self.messenger);
        let ledger = Arc::clone(self.rooms.crew_store());
        let (id, option) = (id.to_string(), option.to_string());
        let (notice, code) = (self.notice(&press.press), press.code.clone());
        self.messenger.host.runtime.spawn(async move {
            let given = ready.give(Some(option.clone()), by).await;
            let says = match given {
                Ok(()) => became(&ledger, &id, &option).unwrap_or(words::NOT_WAITING),
                Err(RespondError::InvalidOption) => {
                    press_again(&messenger, &code);
                    words::ANSWER_IN_TROUPE
                }
                // It came to need its card since the press was judged.
                Err(RespondError::Unseen(_)) => {
                    press_again(&messenger, &code);
                    words::OPEN_TROUPE
                }
                Err(
                    RespondError::NotFound
                    | RespondError::AlreadyResolved
                    | RespondError::Duplicate,
                ) => words::NOT_WAITING,
            };
            messenger.queue.look();
            notice.say(says).await;
        });
        Ok(())
    }

    fn request_means(&self, id: &str, option: &str, pressed: &PressFor) -> store::Result<Means> {
        let waits = self.waits();
        let wait = waits.iter().find(|wait| wait.id == id);
        let Some((wait, What::Request(card))) = wait.map(|wait| (wait, &wait.asks)) else {
            return Ok(Means::Not(words::NOT_WAITING));
        };
        let of_kind = |kind: &str| {
            let mut options = card.options.iter();
            options.any(|one| one.option_id == option && one.kind == kind)
        };
        let is_no = of_kind("reject_once") && !of_kind("allow_once");
        let refused = if is_no {
            words::ANSWER_IN_TROUPE
        } else {
            words::OPEN_TROUPE
        };
        let Some(ask) = self.ask_again(wait, pressed) else {
            return Ok(Means::Not(refused));
        };
        let told = self.store.told(id)?.and_then(|told| told.out);
        let is_read =
            told.is_some_and(|told| told.who == ask.out.who && told.words == ask.out.words);
        if !is_no && !is_read {
            return Ok(Means::Not(refused));
        }
        let ledger = Arc::clone(self.rooms.crew_store());
        let ready = ready(self.rooms.screens(), Some(ledger), id, !is_no);
        Ok(match ready {
            Ok(ready) => Means::Counts(ready),
            Err(NotNow::NeedsScreen) => Means::Not(words::OPEN_TROUPE),
            Err(NotNow::NotAttached | NotNow::Queued) => Means::Not(words::ANSWER_IN_TROUPE),
        })
    }

    /// The message for `wait` as it would be told now, when it has the button
    /// `pressed`.
    fn ask_again(&self, wait: &Wait, pressed: &PressFor) -> Option<Ask> {
        if self.tells(wait, Self::work(wait).as_ref()) != Tells::All {
            return None;
        }
        let ask = self.ask_for(wait)?;
        let has_it = ask.answers.iter().any(|(_, does)| does == pressed);
        has_it.then_some(ask)
    }

    /// The button `press` answers the question `id` with `value`.
    pub(in crate::crew::messenger) fn answer_question(
        &self,
        press: &Press,
        id: &str,
        value: &str,
    ) -> store::Result<()> {
        let waits = self.waits();
        let wait = waits.iter().find(|wait| wait.id == id);
        let Some((wait, What::Question(asked))) = wait.map(|wait| (wait, &wait.asks)) else {
            return self.does_not_count(press, id, words::NOT_WAITING);
        };
        let pressed = PressFor::Question {
            question_id: id.to_string(),
            answer: value.to_string(),
        };
        if self.ask_again(wait, &pressed).is_none() {
            return self.does_not_count(press, id, words::ANSWER_IN_TROUPE);
        }
        if self.messenger.queue.questions.is_answered(id)
            || self.store.press(&press.code)? != Pressed::Now(pressed)
        {
            return self.does_not_count(press, id, words::NOT_WAITING);
        }
        let label = label_of(asked, value).unwrap_or(value).to_string();
        let answer = Answer {
            value: value.to_string(),
            is_typed: false,
            says: words::answered(&label),
            message: None,
            notice: Some(self.notice(&press.press)),
        };
        self.give(wait, asked, answer).map(|_| ())
    }

    /// Takes the first of `messages` that can be one as the answer to what the
    /// teammate `key`, for whom they wait, asks in `chat`. `false` when none is:
    /// then all of them stay messages.
    pub(in crate::crew::messenger) fn answer_with(
        &self,
        chat: &str,
        key: &str,
        messages: &[Inbound],
    ) -> store::Result<bool> {
        let waits = self.waits();
        let mut here = waits.iter().filter(|wait| wait.chat == chat);
        let (Some(wait), None) = (here.next(), here.next()) else {
            return Ok(false);
        };
        let What::Question(asked) = &wait.asks else {
            return Ok(false);
        };
        let is_shown = self.tells(wait, Self::work(wait).as_ref()) == Tells::All;
        if !is_shown || self.to(wait).key() != key {
            return Ok(false);
        }
        let ask = self.question(wait, asked);
        // What stood there may have said that Troupe is the place to answer.
        let told = self.store.told(&wait.id)?.and_then(|told| told.out);
        if told.is_none_or(|told| told.words != ask.out.words) {
            return Ok(false);
        }
        for one in messages {
            let Some(said) = self.said_to_it(wait, one)? else {
                continue;
            };
            if let Some((value, is_typed)) = self.value_of(&said, wait, asked, &ask) {
                let short: String = said.chars().take(MOST_SAID).collect();
                let more = if short.len() < said.len() { "…" } else { "" };
                let answer = Answer {
                    value,
                    is_typed,
                    says: words::answered(&format!("{short}{more}")),
                    message: Some(one.mark),
                    notice: None,
                };
                return self.give(wait, asked, answer);
            }
        }
        Ok(false)
    }

    /// What the agent gets when the person answers `ask` with `said`, and
    /// whether that are words of theirs and none of the answers it offered.
    fn value_of(
        &self,
        said: &str,
        wait: &Wait,
        asked: &Asked,
        ask: &Ask,
    ) -> Option<(String, bool)> {
        // "Pro", or "Mia, Pro".
        let only = after_name(said, &wait.member.name).unwrap_or(said);
        let only = only.trim_start_matches(|c: char| !c.is_alphanumeric());
        let is_it = |label: &str| {
            [said, only]
                .iter()
                .any(|said| said.to_lowercase() == label.to_lowercase())
        };
        let picked = ask.answers.iter().find(|(label, _)| is_it(label));
        if let Some((_, PressFor::Question { answer, .. })) = picked {
            return Some((answer.clone(), false));
        }
        (self.takes_words(wait, asked) && ask.says_all()).then(|| (said.to_string(), true))
    }

    /// Whether the question of `wait` was there to read when `one` was written.
    fn was_read(&self, wait: &Wait, one: &Inbound) -> store::Result<bool> {
        let is_open = self.store.told(&wait.id)?.is_some_and(|told| !told.is_over);
        let arrived = self.store.arrived_at(&wait.id)?.filter(|_| is_open);
        Ok(arrived.is_some_and(|at| one.kept_at >= at && one.at + CLOCKS_DIFFER_MS >= at))
    }

    /// What the person typed in `one`, when they had read the question of `wait`,
    /// typed nothing else into it and do not answer another message.
    fn said_to_it(&self, wait: &Wait, one: &Inbound) -> store::Result<Option<String>> {
        let Some(written) = message(&one.what) else {
            return Ok(None);
        };
        if !self.was_read(wait, one)? {
            return Ok(None);
        }
        let has_more = !written.files.is_empty()
            || written.forwarded.is_some()
            || written.quoted.is_some()
            || written.unreadable.is_some();
        let said = Letter::of(std::iter::once(written)).said;
        let said = said.trim();
        if has_more || said.is_empty() || is_only_a_name(said, self.crew) {
            return Ok(None);
        }
        if let Some(other) = &written.answers {
            let about = self.store.about(other)?.and_then(|about| about.request_id);
            if about.as_ref() != Some(&wait.id) {
                return Ok(None);
            }
        }
        Ok(Some(said.to_string()))
    }

    /// Gives `answer` to the question of `wait`. The message that asked it says
    /// so once the agent has it. `false` when it does not count, because what
    /// the person typed could not be kept for a look at it in Troupe.
    fn give(&self, wait: &Wait, asked: &Asked, answer: Answer) -> store::Result<bool> {
        let Some(told) = self.store.told(&wait.id)? else {
            return Ok(true);
        };
        let Some(questions) = self.rooms.screens().question_rendezvous() else {
            return Ok(true);
        };
        let queue = &self.messenger.queue.questions;
        if queue.is_answered(&wait.id) {
            return Ok(true);
        }
        let typed = if answer.is_typed {
            let typed = Typed::keep(self.rooms, self.link.kind, wait, asked, &answer.value);
            match typed {
                Ok(typed) => Some(typed),
                Err(error) => {
                    log::error!("[crew-messenger] an answer was not taken: {error}");
                    return Ok(false);
                }
            }
        } else {
            None
        };
        if !queue.answer(&wait.id, &self.to(wait).key(), self.now) {
            return Ok(true);
        }
        let under_way = UnderWay {
            messenger: Arc::clone(self.messenger),
            id: wait.id.clone(),
        };
        let last = self.ends(&told, &answer.says);
        let (relay, now) = (Arc::clone(self.rooms.screens()), self.now);
        let crew = Arc::clone(self.rooms.crew_store());
        self.messenger.host.runtime.spawn(async move {
            let values = [answer.value];
            let id = under_way.id.as_str();
            crew.answers_on_phone(id);
            // What the agent says to it comes after it in the chat.
            let hold = typed
                .as_ref()
                .map(|typed| relay.hold_for_steer(&typed.chat));
            let given = questions.try_respond(ClientId::new(), id, Some(&values));
            let is_given = matches!(given.await, Ok(QuestionRespondOutcome::Resolved));
            if let Some((typed, hold)) = typed.zip(hold) {
                typed.is_given(is_given, hold).await;
            }
            if is_given {
                if let Err(error) = under_way.is_over(answer.message, &last, now) {
                    log::error!("[crew-messenger] an answer could not be noted: {error:?}");
                }
                relay.refresh_pending_chat_activity();
            } else {
                crew.not_on_phone(id);
            }
            drop(under_way);
            if let Some(notice) = answer.notice {
                let says: String = answer.says.chars().take(MOST_SAID).collect();
                notice
                    .say(if is_given { &says } else { words::NOT_WAITING })
                    .await;
            }
        });
        Ok(true)
    }

    /// The press does nothing, and `says` why. When what it was about is over,
    /// the message is to say so, also when that failed before.
    fn does_not_count(&self, press: &Press, id: &str, says: &'static str) -> store::Result<()> {
        if let Some(message) = &press.on {
            let otherwise = plain(words::NOT_WAITING);
            self.store
                .say_over_again(id, message, &otherwise, self.now)?;
        }
        let notice = self.notice(&press.press);
        let runtime = &self.messenger.host.runtime;
        runtime.spawn(async move { notice.say(says).await });
        self.messenger.queue.look();
        Ok(())
    }

    fn notice(&self, press: &PressId) -> Notice {
        Notice {
            courier: Arc::clone(self.courier),
            press: press.clone(),
        }
    }
}

impl Ask {
    /// Whether nothing of the question is left out, so that words can answer it.
    fn says_all(&self) -> bool {
        let Words::Exact(said) = &self.out.words else {
            return false;
        };
        !said.contains(words::NOT_ALL)
    }
}

/// An answer to a question.
struct Answer {
    /// What the agent gets.
    value: String,
    /// The person wrote it, and did not pick it.
    is_typed: bool,
    /// The end of the message that asked.
    says: String,
    /// The message of the person that it was. It is done with it, and stays one
    /// that waits when the answer came too late.
    message: Option<Mark>,
    notice: Option<Notice>,
}

/// An answer in the person's own words. It is new text from the phone, so it
/// counts as unseen until a person looked at it in the chat, where it stands as
/// a message of theirs. Dropped before [`Self::is_given`], it never was one.
struct Typed {
    rooms: Arc<RoomsEngine>,
    chat: String,
    rev: Option<i64>,
    says: Value,
}

impl Typed {
    fn keep(
        rooms: &Arc<RoomsEngine>,
        kind: Kind,
        wait: &Wait,
        asked: &Asked,
        text: &str,
    ) -> Result<Self, RoomError> {
        let id = format!("answer-{}", wait.id);
        let message = format!("steer:{id}");
        let rev = rooms.answered_in_words(&wait.member.id, &wait.chat, message)?;
        Ok(Self {
            rooms: Arc::clone(rooms),
            chat: wait.chat.clone(),
            rev: Some(rev),
            says: json!({
                "agentId": asked.agent,
                "sessionId": wait.chat,
                "turnId": wait.turn_id,
                "steerId": id,
                "content": [{ "type": "text", "text": text }],
                "via": kind.id(),
            }),
        })
    }

    /// The agent has it, or not. `hold` is for what it says after that.
    async fn is_given(mut self, is_given: bool, hold: SteerHold) {
        if !is_given {
            return;
        }
        self.rev = None;
        hold.release(Some(self.says.take()));
        let relay = self.rooms.screens();
        if let Err(error) = relay.flush_prompt_record(&self.chat).await {
            log::error!("[crew-messenger] an answer may be missing in its chat: {error}");
        }
        self.rooms.unseen_words_stand();
    }
}

impl Drop for Typed {
    fn drop(&mut self) {
        if let Some(rev) = self.rev {
            self.rooms.take_back_unseen(rev);
        }
    }
}

/// An answer to a question is on its way for as long as this is there.
struct UnderWay {
    messenger: Arc<Messenger>,
    id: String,
}

impl UnderWay {
    fn is_over(&self, message: Option<Mark>, last: &Out, now: i64) -> store::Result<()> {
        let Ok(store) = self.messenger.store() else {
            return Ok(());
        };
        if let Some(message) = message {
            store.was_answer(message)?;
        }
        store.ask_is_over(&self.id, last, now)
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.messenger.queue.questions.arrived(&self.id);
        self.messenger.queue.look();
    }
}

/// Ends the waiting that a press shows on the phone.
struct Notice {
    courier: Arc<dyn Courier>,
    press: PressId,
}

impl Notice {
    async fn say(&self, words: &str) {
        if let Err(failed) = self.courier.answer_press(&self.press, Some(words)).await {
            log::info!("[crew-messenger] a press got no notice: {failed}");
        }
    }
}

/// What the answer `option` to the request `id` did. `None` when the ledger has
/// another end of it: the agent may be gone, and then no answer reached it.
fn became(ledger: &CrewStore, id: &str, option: &str) -> Option<&'static str> {
    let (_, card) = resolved(ledger, id)?;
    let answer = card.answer.as_ref()?;
    let is_it = card.state == RequestState::Answered && answer.option_id.as_deref() == Some(option);
    let verb = card.verb();
    let says = if card.allowed() {
        verb.allowed()
    } else {
        verb.refused()
    };
    is_it.then_some(says)
}

fn label_of<'a>(asked: &'a Asked, value: &str) -> Option<&'a str> {
    let choice = asked.choices.iter().find(|choice| choice.value == value)?;
    Some(&choice.label)
}

fn press_again(messenger: &Messenger, code: &str) {
    let Ok(store) = messenger.store() else {
        return;
    };
    if let Err(error) = store.press_again(code) {
        log::error!("[crew-messenger] a press could not be given back: {error:?}");
    }
}
