//! The jobs teammates go on with, round after round, until they are done: the `works` scope of the
//! Crew watch, which answer a job stands under, and the words of its card. Every place that shows a
//! job takes its words from here.

use serde_json::Value;
use troupe_protocol::ws::{
    CrewWork, CrewWorkAnswer as Answer, CrewWorkFound as Found, CrewWorkPart, CrewWorkPhase as Phase, CrewWorkState as Is,
    CrewWorkWhy as Why,
};

pub use troupe_crew_words::work_words::{About, Reader, Words, count, is_seen, line, rounds, words};

pub const SCOPE: &str = "works";
/// How many rounds an offer can allow.
pub const ROUNDS: [u32; 3] = [5, 10, 25];
/// With more rows than this, those that are done are one row.
pub const MANY: usize = 8;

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

/// The file that the `words` of a [`Proof::File`] name, below `home` when they write the user's folder
/// as `~`. It takes off the same marks as the host, which found the file by them
/// (`crew/rooms/works/proofs.rs`, `file_in`).
#[must_use]
pub fn file_in<'a>(words: &'a str, home: &str) -> &'a str {
    let words = words.trim();
    let linked = words.strip_suffix(')').and_then(|words| words.split_once("](")).map(|(_, target)| target);
    let name = linked.unwrap_or(words).trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | '<' | '>' | '*'));
    let name = name.strip_prefix("file://").unwrap_or(name);
    let is_line = |line: &str| !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit());
    let name = match name.rsplit_once(':') {
        Some((file, line)) if !file.is_empty() && is_line(line) => file,
        _ => name,
    };
    // Where the user's folder is nobody here knows, but `home` is in it.
    let Some(below) = name.strip_prefix('~').filter(|below| below.starts_with('/')) else { return name };
    let home = home.trim_end_matches('/');
    let ends = below.rmatch_indices('/').map(|(at, _)| at).find(|at| *at > 0 && home.ends_with(&below[..*at]));
    ends.map_or(name, |at| &below[at + 1..])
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
