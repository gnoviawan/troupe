//! The jobs teammates go on with, round after round, until they are done: the `works` scope of the
//! Crew watch, which answer a job stands under, and the words of its card. Every place that shows a
//! job takes its words from here.

use std::borrow::Cow;

use serde_json::Value;
use troupe_protocol::ws::{
    CrewWork, CrewWorkAnswer as Answer, CrewWorkFound as Found, CrewWorkPart, CrewWorkPhase as Phase, CrewWorkState as Is,
    CrewWorkWhy as Why,
};

use crate::crew_apps::capital;
use crate::crew_room_words::duration;

pub const SCOPE: &str = "works";
/// How many rounds an offer can allow.
pub const ROUNDS: [u32; 3] = [5, 10, 25];
/// With more rows than this, those that are done are one row.
pub const MANY: usize = 8;
/// Why a job in a group stands still when its teammates used up their hand-offs.
const AS_OFTEN: &str = "They asked each other as often as you allow.";

/// The jobs the host told of, the oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Works {
    works: Vec<CrewWork>,
    known: bool,
}

/// The jobs of a frame, without those that cannot be read. None when it has no list at all: an older
/// host answers a scope it does not know with the Crew view.
fn read(frame: &Value) -> Option<Vec<CrewWork>> {
    let rows = frame.get("works")?.as_array()?;
    Some(rows.iter().filter_map(|row| serde_json::from_value(row.clone()).ok()).collect())
}

impl Works {
    /// Everything there is. False when the host does not know these.
    pub fn replace(&mut self, frame: &Value) -> bool {
        let Some(works) = read(frame) else { return false };
        *self = Self { works, known: true };
        true
    }

    /// What is new or changed, and what went with its group.
    pub fn change(&mut self, frame: &Value) {
        for work in read(frame).unwrap_or_default() {
            self.put(work);
        }
        let gone: Vec<&str> = frame.get("removed").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        self.works.retain(|work| !gone.contains(&work.id.as_str()));
    }

    /// One job as the host has it now. An answer and the frame about it come in either order, so an
    /// older word about a job changes nothing.
    pub fn put(&mut self, work: CrewWork) {
        match self.works.iter_mut().find(|known| known.id == work.id) {
            Some(known) if known.rev >= work.rev => {}
            Some(known) => *known = work,
            None => self.works.push(work),
        }
    }

    /// Whether the list was read. Until then, and on an older host, nobody knows whether there are any.
    #[must_use]
    pub fn known(&self) -> bool {
        self.known
    }

    #[must_use]
    pub fn all(&self) -> &[CrewWork] {
        &self.works
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&CrewWork> {
        self.works.iter().find(|work| work.id == id)
    }

    /// The jobs whose card stands under the answer of the turn `turn` of `chat`. See [`is_in`].
    pub fn under<'a>(&'a self, chat: &'a str, turn: &'a str) -> impl Iterator<Item = &'a CrewWork> {
        self.works.iter().filter(move |work| is_in(work, chat) && work.turn_id == turn)
    }

    /// The job that the turn `turn` of `chat` worked for: as one of its rounds, else as the answer it
    /// began with. Each turn has one at most, so what it handed on stands in one card.
    #[must_use]
    pub fn of_turn(&self, chat: &str, turn: &str) -> Option<&CrewWork> {
        let find = |is: &dyn Fn(&CrewWork) -> bool| self.works.iter().rev().find(|work| is_in(work, chat) && !is_line(work) && is(work));
        find(&|work| work.round_turns.iter().any(|round| round == turn)).or_else(|| find(&|work| work.turn_id == turn))
    }

    /// The turns whose hand-offs stand in the card of `work`, in the order they ran.
    pub fn turns_of<'a>(&'a self, work: &'a CrewWork) -> impl Iterator<Item = &'a str> {
        let rounds = work.round_turns.iter().filter(move |round| **round != work.turn_id);
        let turns = std::iter::once(&work.turn_id).chain(rounds).map(String::as_str);
        turns.filter(move |turn| self.of_turn(&work.chat_id, turn).is_some_and(|of| of.id == work.id))
    }

    /// The job that goes on in `chat`, or goes on by itself later. A chat has one at most.
    #[must_use]
    pub fn running_in(&self, chat: &str) -> Option<&CrewWork> {
        self.works.iter().find(|work| work.chat_id == chat && goes_on(work))
    }
}

/// Whether `work` began with `turn` and goes on by itself once its teammate has another AI. A limit
/// that nobody knew the end of halted it, and the computer begins the next round with the new one.
#[must_use]
pub fn goes_on_from(work: &CrewWork, turn: &str) -> bool {
    let at_limit = work.state == Is::Halted && work.why == Some(Why::AiLimit);
    work.turn_id == turn && (goes_on(work) || at_limit)
}

/// Whether turns of `chat` can be of `work`. In a group its chat is a new one once the teammate got
/// another AI, and the turns before that are in the old one. Each turn there has an id of its own.
#[must_use]
pub fn is_in(work: &CrewWork, chat: &str) -> bool {
    work.chat_id == chat || work.group_id.is_some()
}

/// Whether a job needs no press to go on.
#[must_use]
pub fn goes_on(work: &CrewWork) -> bool {
    matches!(work.state, Is::Working | Is::Waiting)
}

/// Whether the answer to a message of the person can say how a job goes on: it waits for something,
/// or it asked them.
#[must_use]
pub fn hears_answers(work: &CrewWork) -> bool {
    work.state == Is::Waiting || (work.state == Is::Halted && work.why == Some(Why::Asks))
}

/// Whether `turn` is one of the job's own: a round, or the answer it began with. An offer has none,
/// as what came before it is an answer like any other.
#[must_use]
pub fn is_its_turn(work: &CrewWork, turn: &str) -> bool {
    work.state != Is::Offered && (work.turn_id == turn || work.round_turns.iter().any(|round| round == turn))
}

/// Whether the job stands as it did: the answer in between did nothing to it.
#[must_use]
pub fn stays(was: &CrewWork, is: &CrewWork) -> bool {
    (was.state, was.why, was.next_at, &was.said) == (is.state, is.why, is.next_at, &is.said)
}

/// Whether the job stands as it does because of an answer to the person, which came while it waited
/// for one or between two rounds. Nothing says so of one that goes on or that they stopped, nor while
/// the answer still runs and took the question back.
#[must_use]
pub fn took_answer(was: &CrewWork, is: &CrewWork) -> bool {
    let is_between = was.state == Is::Working && matches!(was.phase, None | Some(Phase::YourMessage));
    let took_back = was.state == is.state && is.why == Some(Why::Asks) && is.said.is_none();
    (is_between || hears_answers(was)) && is.state != Is::Working && is.why != Some(Why::Stopped) && !took_back
}

/// What the person hears of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Done,
    /// It stands still until the person does something.
    Asks,
}

/// What is new for the person since the job stood as `was`. Nothing while it goes on, nothing when
/// they ended it themselves, and nothing of one that never began. One that lost its chat is not done,
/// and they have to begin it again.
#[must_use]
pub fn news(was: &CrewWork, is: &CrewWork) -> Option<News> {
    if is.rev <= was.rev || !is_begun(was) {
        return None;
    }
    match is.state {
        Is::Ended if is.why == Some(Why::Done) => Some(News::Done),
        Is::Ended if is.why == Some(Why::ChatGone) => Some(News::Asks),
        // Of one that stood still already only another question is new, and none that was taken back.
        Is::Halted if was.state != Is::Halted || was.why != is.why || (is.said.is_some() && was.said != is.said) => {
            Some(News::Asks)
        }
        _ => None,
    }
}

/// Whether a job began and is not over. An offer is only a question, which may never be answered.
#[must_use]
pub fn is_begun(work: &CrewWork) -> bool {
    !matches!(work.state, Is::Offered | Is::Ended)
}

/// Whether a job stands still until the person does something.
#[must_use]
pub fn needs_you(work: &CrewWork) -> bool {
    work.state == Is::Halted || (work.state == Is::Working && work.phase == Some(Phase::NeedsYou))
}

#[must_use]
pub fn is_over(work: &CrewWork) -> bool {
    work.state == Is::Ended
}

/// Whether a job is one quiet line: it was left before its first round, so there is nothing to show.
#[must_use]
pub fn is_line(work: &CrewWork) -> bool {
    is_over(work) && work.rounds == 0 && work.why != Some(Why::Done)
}

/// "2 of 5". None for a job of one part: that is done or is not.
#[must_use]
pub fn count(work: &CrewWork) -> Option<String> {
    let (done, of) = work.progress();
    (of > 1).then(|| format!("{done} of {of}"))
}

/// What the words of a job need from elsewhere.
#[derive(Clone, Copy, Debug)]
pub struct About<'a> {
    /// The teammate.
    pub name: &'a str,
    /// What the teammate thinks with, when that is known.
    pub ai: Option<&'a str>,
    /// Whether the teammate or the crew is paused.
    pub paused: bool,
    pub now: i64,
    /// When it goes on by itself: "at 15:00".
    pub next: Option<&'a str>,
}

/// What the card of a job says under its title and over its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// How far it is or what became of it, short enough to stand beside a button.
    pub line: String,
    /// Whether `line` is a heading that asks for the person.
    pub heading: bool,
    /// Why it stands still or waits, or what a yes to the offer means.
    pub more: Option<String>,
}

/// Who the card is for.
#[derive(Clone, Copy, Debug)]
pub struct Reader {
    /// False for someone who may only look: that person is not asked for anything.
    pub asks: bool,
    /// On a phone the line has the width that Stop leaves in an answer: how far it is and the round.
    pub phone: bool,
}

/// The words of the card.
#[must_use]
pub fn words(work: &CrewWork, about: &About<'_>, reader: Reader) -> Words {
    let mut out = whole(work, about, reader);
    if reader.phone {
        out.line = unbroken(&out.line);
    }
    out
}

fn whole(work: &CrewWork, about: &About<'_>, Reader { asks, phone }: Reader) -> Words {
    let name = about.name;
    let plain = |line: String, more: Option<String>| Words { line, heading: false, more };
    match (work.state, work.why) {
        (Is::Offered, _) => {
            plain(not_yet(work), asks.then(|| format!("{name} can keep going until it is done.")))
        }
        (Is::Working, _) => plain(at_work(work, about, phone), by_words(work, about)),
        (Is::Waiting, _) if about.paused => plain(at(work, "Paused"), said(work).map(Cow::into_owned)),
        (Is::Waiting, _) if phone => plain(beside_count(work, "waits"), Some(waiting(work, about))),
        (Is::Waiting, why) => {
            let next = about.next.unwrap_or("later");
            let limit = why == Some(Why::AiLimit);
            let next = if limit { format!("goes on by itself {next}") } else { format!("{name} looks again {next}") };
            plain(beside_count(work, &next), if limit { Some(limit_reached(about)) } else { said(work).map(Cow::into_owned) })
        }
        (Is::Halted, Some(Why::Asks)) => {
            plain(asks_so_far(work), Some(if asks { halted(work, about) } else { format!("{name} has a question.") }))
        }
        (Is::Halted, Some(Why::AiLimit)) => plain(stands_still(work), Some(limit_reached(about))),
        (Is::Halted, Some(Why::HandOffs)) => {
            // The question about it stands in the talk, where it always does.
            let more = if asks { format!("{AS_OFTEN} Say below whether they may go on.") } else { AS_OFTEN.to_owned() };
            plain(stands_still(work), Some(more))
        }
        (Is::Halted, why) => {
            let heading = match why {
                Some(Why::Limit) if asks => Some("Keep going?".to_owned()),
                Some(Why::Stuck) => Some(format!("{name} is stuck")),
                Some(Why::Cannot) => Some("It can't be done".to_owned()),
                Some(Why::Failed) => Some("Something went wrong".to_owned()),
                _ => None,
            };
            let more = matches!(why, Some(Why::Limit | Why::Stuck | Why::Cannot | Why::Failed | Why::Restarted));
            let more = more.then(|| halted(work, about));
            Words { heading: heading.is_some(), line: heading.unwrap_or_else(|| stands_still(work)), more }
        }
        _ => plain(line(work, about), None),
    }
}

/// A job in one line, for the places without its card.
#[must_use]
pub fn line(work: &CrewWork, about: &About<'_>) -> String {
    match work.state {
        Is::Offered => format!("{} {} can keep going until it is done.", not_yet(work), about.name),
        Is::Working => working(work, about),
        Is::Waiting => waiting(work, about),
        Is::Halted => halted(work, about),
        Is::Ended => ended(work, about),
        Is::Unknown => stands_still(work),
    }
}

/// `line` with each number tied to its unit, so that it breaks between no two of them.
fn unbroken(line: &str) -> String {
    let number = |word: &str| word.starts_with(|c: char| c.is_ascii_digit());
    let unit = |word: &str| matches!(word, "of" | "round" | "rounds" | "h" | "min");
    let mut out = String::with_capacity(line.len());
    let mut before = "";
    for word in line.split(' ') {
        if !out.is_empty() {
            out.push(if (number(before) && unit(word)) || (unit(before) && number(word)) { '\u{a0}' } else { ' ' });
        }
        out.push_str(word);
        before = word;
    }
    out
}

/// `Not done yet, 2 of 5.`
fn not_yet(work: &CrewWork) -> String {
    count(work).map_or_else(|| "Not done yet.".to_owned(), |count| format!("Not done yet, {count}."))
}

/// `2 of 5 · words`.
fn beside_count(work: &CrewWork, words: &str) -> String {
    count(work).map_or_else(|| capital(words), |count| format!("{count} · {words}"))
}

fn asks_so_far(work: &CrewWork) -> String {
    count(work).map_or_else(|| "Needs you".to_owned(), |count| format!("Needs you: {count} so far"))
}

/// `lead at 2 of 5`.
fn at(work: &CrewWork, lead: &str) -> String {
    count(work).map_or_else(|| lead.to_owned(), |count| format!("{lead} at {count}"))
}

/// `words 4 of 5 so far.`
fn so_far(work: &CrewWork, words: &str) -> String {
    count(work).map_or_else(|| words.to_owned(), |count| format!("{words} {count} so far."))
}

fn stands_still(work: &CrewWork) -> String {
    at(work, "Stands still")
}

fn working(work: &CrewWork, about: &About<'_>) -> String {
    by_words(work, about).unwrap_or_else(|| at_work(work, about, false))
}

/// How far a job at work is and what it does now. `short` leaves out the minutes.
fn at_work(work: &CrewWork, about: &About<'_>, short: bool) -> String {
    let name = about.name;
    // What a round does, it does also while the teammate is paused: a pause only holds back the next.
    let now = match work.phase {
        Some(Phase::NeedsYou) => return asks_so_far(work),
        Some(Phase::LastLook) if short => "last check".to_owned(),
        Some(Phase::LastLook) => format!("{name} checks it once more"),
        Some(Phase::FreePlace | Phase::YourMessage) | None if about.paused => return at(work, "Paused"),
        Some(Phase::FreePlace) if short => format!("waits for {name}"),
        Some(Phase::FreePlace) => format!("waits until {name} is free"),
        Some(Phase::YourMessage) if short => "your message first".to_owned(),
        Some(Phase::YourMessage) => "goes on after your message".to_owned(),
        Some(Phase::Round | Phase::Unknown) | None => rounds_now(work, about.now, short),
    };
    if now.is_empty() { count(work).unwrap_or_else(|| "Not done yet".to_owned()) } else { beside_count(work, &now) }
}

/// The person's words that began the job, while its first round runs.
fn by_words(work: &CrewWork, about: &About<'_>) -> Option<String> {
    let runs = match work.phase {
        Some(Phase::Round | Phase::Unknown) => true,
        None => !about.paused,
        _ => false,
    };
    let words = work.words.as_deref().filter(|words| runs && work.rounds <= 1 && !words.is_empty());
    words.map(|words| format!("You wrote: \u{201c}{words}\u{201d}"))
}

/// "round 3 of 10 · 6 min".
fn rounds_now(work: &CrewWork, now: i64, short: bool) -> String {
    // The last look may be one more than was allowed.
    let round = work.rounds.min(work.rounds_max);
    let round = (round > 0).then(|| format!("round {round} of {}", work.rounds_max));
    round.into_iter().chain(minutes(work, now).filter(|_| !short)).collect::<Vec<_>>().join(" · ")
}

/// "round 3 of 10", for the answer of the chat's turn `turn`. None when it is no round of `work`, and
/// while the card says the same: it names the round that runs.
#[must_use]
pub fn round_words(work: &CrewWork, turn: &str) -> Option<String> {
    let at = work.round_turns.iter().position(|round| round == turn)?;
    let round = u32::try_from(at + 1).ok()?;
    let runs = work.state == Is::Working && matches!(work.phase, Some(Phase::Round | Phase::Unknown) | None);
    // In the first round the card has the words of the person that began the job instead.
    let has_words = work.rounds <= 1 && work.words.as_deref().is_some_and(|words| !words.is_empty());
    if runs && round == work.rounds && !has_words {
        return None;
    }
    // The last look may be one more than was allowed.
    Some(if round > work.rounds_max { "last check".to_owned() } else { format!("round {round} of {}", work.rounds_max) })
}

/// The time at work, once it is a minute.
fn minutes(work: &CrewWork, now: i64) -> Option<String> {
    let ms = |ms: u64| i64::try_from(ms).unwrap_or(i64::MAX);
    let since = work.working_since.map_or(0, |since| now.saturating_sub(ms(since)).max(0));
    let worked = ms(work.worked_ms).saturating_add(since);
    (worked >= 60_000).then(|| duration(worked))
}

fn waiting(work: &CrewWork, about: &About<'_>) -> String {
    let next = about.next;
    if work.why == Some(Why::AiLimit) {
        let limit = limit_reached(about);
        return next.map_or_else(|| so_far(work, &limit), |next| format!("{limit} Goes on by itself {next}."));
    }
    let look = next.map_or_else(|| format!("{} looks again later.", about.name), |next| format!("{} looks again {next}.", about.name));
    said(work).map_or_else(|| look.clone(), |said| format!("{said} {look}"))
}

fn limit_reached(about: &About<'_>) -> String {
    about.ai.map_or_else(|| "The AI's limit is reached.".to_owned(), |ai| format!("{ai}'s limit is reached."))
}

/// What the teammate said about why it stands still, as a sentence.
fn said(work: &CrewWork) -> Option<Cow<'_, str>> {
    let said = work.said.as_deref()?.trim();
    let ends = said.ends_with(['.', '!', '?', '…']);
    (!said.is_empty()).then(|| if ends { Cow::Borrowed(said) } else { Cow::Owned(format!("{said}.")) })
}

fn halted(work: &CrewWork, about: &About<'_>) -> String {
    let name = about.name;
    match work.why {
        Some(Why::Limit) if work.rounds < work.rounds_max => so_far(work, "The time for this is used up."),
        Some(Why::Limit) => so_far(work, &format!("{} used.", rounds(work.rounds_max))),
        Some(Why::Stuck) => {
            let words = so_far(work, "3 rounds brought nothing new.");
            said(work).map_or_else(|| words.clone(), |said| format!("{words} {said}"))
        }
        Some(Why::Cannot) => so_far(work, &said(work).unwrap_or_else(|| format!("{name} can't do this.").into())),
        // In a group words without a name go to whoever leads it.
        Some(Why::Asks) if work.group_id.is_some() => format!("{name} has a question. Answer with @{name} and the work goes on."),
        Some(Why::Asks) => format!("{name} has a question. Answer below and the work goes on."),
        Some(Why::AiLimit) => so_far(work, &limit_reached(about)),
        Some(Why::Failed) => so_far(work, "Two rounds in a row ended with an error."),
        Some(Why::Restarted) => {
            format!("Troupe restarted while {name} was working. {name} may have sent something already. Look before you go on.")
        }
        Some(Why::HandOffs) => so_far(work, AS_OFTEN),
        _ => stands_still(work),
    }
}

fn ended(work: &CrewWork, about: &About<'_>) -> String {
    let name = about.name;
    match work.why {
        Some(Why::Done) => done(work, about),
        Some(Why::Stopped) => at(work, "Stopped by you"),
        Some(Why::Left) => at(work, &format!("{name} left")),
        Some(Why::Declined | Why::Replaced | Why::ChatGone) => at(work, "Left"),
        _ => at(work, "Ended"),
    }
}

fn done(work: &CrewWork, about: &About<'_>) -> String {
    let count = count(work);
    let head = count.as_ref().map_or_else(|| "Done".to_owned(), |count| format!("Done, {count}"));
    let word_only = work.parts.iter().filter(|part| part.done && !is_seen(part)).count();
    match word_only {
        0 => {
            let rest = Some(rounds(work.rounds)).filter(|_| work.rounds > 0).into_iter().chain(minutes(work, about.now));
            Some(head).into_iter().chain(rest).collect::<Vec<_>>().join(" · ")
        }
        _ if count.is_none() => format!("{head}. That is only {}'s word.", about.name),
        1 => format!("{head}. 1 is only {}'s word.", about.name),
        n => format!("{head}. {n} are only {}'s word.", about.name),
    }
}

/// "1 round", "7 rounds".
#[must_use]
pub fn rounds(n: u32) -> String {
    if n == 1 { "1 round".to_owned() } else { format!("{n} rounds") }
}

/// The rounds whose answers stand behind one row of the card, the oldest first: all but the last.
/// While the job is at work the one before it shows too: the last may only wait for its turn, and
/// then the answer before it is the newest there is.
#[must_use]
pub fn earlier(work: &CrewWork) -> &[String] {
    let shown = if work.state == Is::Working { 2 } else { 1 };
    &work.round_turns[..work.round_turns.len().saturating_sub(shown)]
}

/// A button of a job, and what a press on it asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub answer: Answer,
    pub rounds: Option<u32>,
    pub words: &'static str,
}

/// The buttons the host takes a press of now, the main one first. `picked` is how many rounds an
/// offer is to allow.
#[must_use]
pub fn presses(work: &CrewWork, picked: u32) -> Vec<Press> {
    let press = |answer: &Answer| {
        let (words, rounds) = match answer {
            Answer::GoOn => go_on(work, picked),
            Answer::No => ("No thanks", None),
            Answer::Stop if goes_on(work) => ("Stop", None),
            Answer::Stop => ("Stop here", None),
            Answer::LookNow => ("Look now", None),
            Answer::Unknown => return None,
        };
        Some(Press { answer: *answer, rounds, words })
    };
    work.answers.iter().filter_map(press).collect()
}

/// What goes on, and with how many rounds more. Without a number it keeps what is left of them.
fn go_on(work: &CrewWork, picked: u32) -> (&'static str, Option<u32>) {
    match (work.state, work.why) {
        (Is::Offered, _) => ("Keep going", Some(picked)),
        (Is::Halted, Some(Why::Limit)) if work.rounds >= work.rounds_max => ("10 more rounds", Some(10)),
        (Is::Halted, Some(Why::Stuck)) => ("Try 5 more rounds", Some(5)),
        (Is::Halted, Some(Why::Cannot)) => ("Try anyway", None),
        (Is::Halted, Some(Why::Failed)) => ("Try again", None),
        _ => ("Keep going", None),
    }
}

/// The parts of a job by their place in it. With many of them the open ones have a row each and
/// those that are done stand behind one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    pub shown: Vec<usize>,
    pub done: Vec<usize>,
}

#[must_use]
pub fn rows(work: &CrewWork) -> Rows {
    let all = 0..work.parts.len();
    if work.parts.len() <= MANY {
        return Rows { shown: all.collect(), done: Vec::new() };
    }
    let (done, shown) = all.partition(|n| work.parts[*n].done);
    Rows { shown, done }
}

/// Whether the host itself found the proof of a part.
#[must_use]
pub fn is_seen(part: &CrewWorkPart) -> bool {
    part.found == Some(Found::Seen)
}

/// The word at the end of a part's row. `short` is for a phone, where the mark before the part says
/// that it is done.
#[must_use]
pub fn part_word(part: &CrewWorkPart, short: bool) -> &'static str {
    match (part.done, is_seen(part)) {
        (true, true) => "Done",
        (true, false) if short => "Not checked",
        (true, false) => "Done · not checked",
        (false, _) => "Not yet",
    }
}

/// Where a person can check a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof<'a> {
    /// A web address, and the teammate's words when they say more than that.
    Link { url: &'a str, words: Option<&'a str> },
    /// A file in the teammate's folder. The host saw it.
    File(&'a str),
    /// The teammate named a file that is not there.
    Missing(&'a str),
    /// The teammate's words and nothing to open.
    Words(&'a str),
}

#[must_use]
pub fn proof(part: &CrewWorkPart) -> Option<Proof<'_>> {
    let words = part.proof.as_deref().map(str::trim).filter(|words| !words.is_empty())?;
    if part.found == Some(Found::Missing) {
        return Some(Proof::Missing(words));
    }
    if let Some(url) = address(words) {
        return Some(Proof::Link { url, words: (url != words).then_some(words) });
    }
    Some(if is_seen(part) { Proof::File(words) } else { Proof::Words(words) })
}

/// The first web address in `words`, without the marks of the sentence around it.
fn address(words: &str) -> Option<&str> {
    let found = words.split_whitespace().find_map(|word| Some(&word[word.find("https://").or_else(|| word.find("http://"))?..]))?;
    let url = found.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'', '\u{201d}']);
    (!url.ends_with("//")).then_some(url)
}

#[cfg(test)]
#[path = "crew_works_tests.rs"]
mod tests;
