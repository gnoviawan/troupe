//! The host tool `crew_until_done`: a member offers to go on with a job until
//! it is done, or says how far it is. What it says is not taken at its word:
//!
//! - the words of the user have to stand in what the user wrote for this turn,
//!   else the call is an offer with a button. A mail or a page cannot make that
//!   match, and a turn that the host began has no words at all,
//! - the host looks at each proof itself, see `works::proofs`,
//! - who began the turn decides what a call can do: work that a teammate handed
//!   on belongs to who asked, and a member's own ideas are not gone on with.
//!
//! No text of a call is logged.

use std::path::{Path, PathBuf};

use troupe_crew_words::sent_by_app::is_teach;
use troupe_protocol::ws::{work_progress, CrewWorkFound, CrewWorkPart, CrewWorkState};

use super::RoomsEngine;
use crate::automation::initiative::is_begun_alone;
use crate::crew::place::Place;
use crate::crew::rooms::model::{is_engine_turn, Cause, RoomError};
use crate::crew::rooms::works::{
    also_named, find, Heard, Judged, Look, TakesAway, Told, TurnBy, Wish, Work, WorkError,
};
use crate::crew::turns::escape_troupe_tags;
use crate::crew::{CrewMember, MemberId};

/// One call of the tool, as the member wrote it.
#[derive(Debug, Clone)]
pub struct UntilDone {
    pub goal: String,
    pub total: Option<u32>,
    pub parts: Vec<UntilDonePart>,
    pub next: Wish,
    pub why: Option<String>,
    /// In minutes.
    pub look_again_in: Option<u32>,
    /// What the member says the user wrote.
    pub user_said: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UntilDonePart {
    pub text: String,
    pub done: bool,
    pub proof: Option<String>,
}

/// What became of the words the member quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quote {
    None,
    Found,
    /// A short message with a smaller number, such as "only 3": it makes a job
    /// that goes on smaller and does nothing else.
    OnlyLess,
    /// An AI wrote them and the user sent them, such as a press on its button.
    /// They can take something away from a job that goes on.
    Pressed,
    /// The user did not write them for this turn, so they count for nothing.
    NotFound,
}

/// What the member reads after its call.
#[derive(Debug, Clone)]
pub struct Answered {
    pub work: Work,
    pub quote: Quote,
    /// Files that are not there or empty, so their parts are not done.
    pub not_there: Vec<String>,
    /// Parts with a link that no tool was seen with.
    pub not_opened: Vec<String>,
    /// Parts the member no longer named. They count as open.
    pub left_out: Vec<String>,
}

/// Why a call changed nothing.
#[derive(Debug)]
pub enum UntilDoneError {
    NotAMemberChat,
    /// The chat runs no turn, or one that Troupe already ended, or it goes on
    /// with one that is lost.
    NoTurn,
    /// A teammate handed the work on.
    NotYours,
    /// An idea the member had by itself.
    NotHere,
    /// No screen that draws the card was ever connected.
    NotShown,
    NoGoal,
    Work(WorkError),
}

impl UntilDoneError {
    /// The error code of the tool.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotAMemberChat => "not_a_member_chat",
            Self::NoTurn => "no_turn",
            Self::NotYours => "not_yours",
            Self::NotHere => "not_here",
            Self::NotShown => "not_shown",
            Self::NoGoal => "no_goal",
            Self::Work(error) => error.code(),
        }
    }
}

impl std::fmt::Display for UntilDoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAMemberChat => f.write_str(
                "Only a Troupe Crew member can go on with a job, in its own chat. Finish your \
                 reply without this call.",
            ),
            Self::NoTurn => {
                f.write_str("This turn is over, so nothing was kept. Finish your reply.")
            }
            Self::NotYours => f.write_str("Finish your part and answer."),
            Self::NotHere => f.write_str(
                "Your own ideas are done in one go. Finish what you can and say in your reply \
                 what is still missing.",
            ),
            Self::NotShown => f.write_str("The user cannot see the button. Ask in words."),
            Self::NoGoal => f.write_str("Say in goal what the job is, in one line."),
            Self::Work(WorkError::Refused(refused)) => f.write_str(&refused.advice()),
            Self::Work(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for UntilDoneError {}

impl From<WorkError> for UntilDoneError {
    fn from(error: WorkError) -> Self {
        Self::Work(error)
    }
}

impl From<RoomError> for UntilDoneError {
    fn from(error: RoomError) -> Self {
        Self::Work(error.into())
    }
}

impl From<rusqlite::Error> for UntilDoneError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Work(error.into())
    }
}

impl RoomsEngine {
    /// `crew_until_done` from `chat`. SQLite and the disk may take a while.
    pub fn until_done(&self, chat: &str, call: UntilDone) -> Result<Answered, UntilDoneError> {
        if !self.is_open() {
            return Err(RoomError::Unavailable.into());
        }
        let member = self.crew.member_working_in(chat);
        let member = member.ok_or(UntilDoneError::NotAMemberChat)?;
        match self.crew.place_of(chat) {
            Some(Place::Teammates) => return Err(UntilDoneError::NotYours),
            Some(Place::Initiative) => return Err(UntilDoneError::NotHere),
            Some(Place::Personal | Place::Group { .. }) => {}
            None => return Err(UntilDoneError::NotAMemberChat),
        }
        let running = self.sink.running(chat).filter(|running| !running.stopping);
        let running = running.ok_or(UntilDoneError::NoTurn)?;
        let root = running.root.clone().ok_or(UntilDoneError::NoTurn)?;
        if is_begun_alone(&root) {
            return Err(UntilDoneError::NotHere);
        }
        let mut works = self.store.open_works()?;
        works.retain(|work| work.chat_id == chat);
        let is_round = |work: &Work| work.open_round.as_ref() == Some(&root);
        let is_round = works.iter().any(is_round);
        // A round follows from a turn that may be gone by now.
        if !is_round && self.is_handed_on(chat, &root)? {
            return Err(UntilDoneError::NotYours);
        }
        if !self.store.were_works_shown()? {
            return Err(UntilDoneError::NotShown);
        }

        let call = call.in_lines();
        if call.goal.is_empty() {
            return Err(UntilDoneError::NoGoal);
        }
        // The job that this call may be about.
        let work = works
            .iter()
            .find(|work| work.is_running() || work.is_asking() || work.is_about(&call.goal));
        let halted = works
            .iter()
            .find(|work| work.state == CrewWorkState::Halted);
        let is_report = match halted {
            Some(work) => self.is_led_to_by(work, chat, &root)?,
            None => false,
        };
        let quote = self.quote(chat, &member, &call, work);
        let by = match quote {
            // Also in a round: the user wrote in the middle of it.
            Quote::Found => TurnBy::Person {
                words: call.user_said.clone(),
            },
            _ if is_round => TurnBy::Round,
            _ if is_report => TurnBy::Report,
            _ if running.by_person => TurnBy::Person { words: None },
            _ => TurnBy::Host,
        };
        let since = work.map_or(running.began_at, |work| work.began_at);
        let looked = self.look_at(chat, &member, call.parts, work, since);
        let told = Told {
            chat: chat.to_string(),
            turn: root,
            began_at: running.began_at,
            by,
            goal: call.goal,
            total: call.total.filter(|total| *total > 0),
            parts: looked.parts,
            takes_away: match quote {
                Quote::OnlyLess => TakesAway::Number,
                Quote::Pressed => TakesAway::Parts,
                Quote::None | Quote::Found | Quote::NotFound => TakesAway::Nothing,
            },
            next: call.next,
            wait_ms: call
                .look_again_in
                .map(|minutes| u64::from(minutes) * 60_000),
            why: call.why,
        };
        let Heard { work, left_out } = self.tell_work(told)?;
        Ok(Answered {
            work,
            quote,
            not_there: looked.not_there,
            not_opened: looked.not_opened,
            left_out,
        })
    }

    /// Whether another member waits for what the turn `root` does.
    fn is_handed_on(&self, chat: &str, root: &str) -> Result<bool, UntilDoneError> {
        if !is_engine_turn(root) {
            return Ok(false);
        }
        let mut turn = self.turn_of(chat, root)?.ok_or(UntilDoneError::NoTurn)?;
        while turn.cause == Cause::Replies {
            let asker = turn.from_turn_id.ok_or(UntilDoneError::NoTurn)?;
            turn = self.store.turn(&asker)?.ok_or(UntilDoneError::NoTurn)?;
        }
        Ok(turn.cause == Cause::Handoff)
    }

    /// Whether the turn `root` of `chat` goes on with one of `work`: that one
    /// itself for a sub-agent, or a new one for the answers of teammates.
    fn is_led_to_by(&self, work: &Work, chat: &str, root: &str) -> Result<bool, UntilDoneError> {
        let is_its = |turn: &String| *turn == work.turn_id || work.round_turns.contains(turn);
        if is_its(&root.to_string()) {
            return Ok(true);
        }
        let turn = self.turn_of(chat, root)?;
        let turn = turn.filter(|turn| turn.cause == Cause::Replies);
        let Some(asker) = turn.and_then(|turn| turn.from_turn_id) else {
            return Ok(false);
        };
        let asker = self
            .store
            .turn(&asker)?
            .and_then(|asker| asker.chat_turn_id);
        Ok(asker.is_some_and(|asker| is_its(&asker)))
    }

    fn quote(
        &self,
        chat: &str,
        member: &CrewMember,
        call: &UntilDone,
        work: Option<&Work>,
    ) -> Quote {
        let Some(words) = &call.user_said else {
            return Quote::None;
        };
        let Some(said) = self.crew.said_in(chat) else {
            return Quote::NotFound;
        };
        // The press that teaches says nothing of a job.
        let said = said.without(|message| is_teach(message, &member.name));
        // "Stop" and "only 3" are too short to prove anything else.
        let message = said.message(words);
        // Nor do those that an AI wrote. To stop needs no proof.
        let pressed = said.pressed_sentence(words);
        let is_stop = call.next == Wish::UserStopped;
        if said.proves(words) || (is_stop && (message.is_some() || pressed.is_some())) {
            return Quote::Found;
        }
        let running = work.filter(|work| work.is_running());
        let Some(work) = running.filter(|_| !is_stop) else {
            return Quote::NotFound;
        };
        let (_, of) = work_progress(&work.parts, work.total);
        // The same call again changes nothing.
        let total = call.total.filter(|total| *total <= of);
        let is_less = |message: &str| total.is_some_and(|total| holds_number(message, total));
        // "Go on with the other three" is no reason to do less.
        let asks_less = |sentence: &&str| {
            says_less(sentence) && (total.is_none() || !has_number(sentence) || is_less(sentence))
        };
        if pressed.as_deref().filter(asks_less).is_some() {
            Quote::Pressed
        } else if message.is_some_and(is_less) {
            Quote::OnlyLess
        } else {
            Quote::NotFound
        }
    }

    /// Looks at the proof of each part that is said to be done.
    fn look_at(
        &self,
        chat: &str,
        member: &CrewMember,
        parts: Vec<UntilDonePart>,
        work: Option<&Work>,
        since: u64,
    ) -> Looked {
        let homes = MemberId::parse(&member.id).ok().and_then(|id| {
            let homes = self.crew.homes();
            Some((homes.removable_home(&id).ok()?, homes.home_dir(&id)))
        });
        let look = homes.as_ref().map(|(home, named)| Homes {
            home,
            also: also_named(home, named),
        });
        let is_opened = |address: &str| self.sink.opened.has(chat, address, since);
        let mut looked = Looked::default();
        for part in parts {
            let judged = match (&look, &part.proof) {
                (Some(homes), Some(proof)) if part.done => Look {
                    home: homes.home,
                    home_is_also: &homes.also,
                    since,
                    is_opened,
                }
                .judge(proof),
                _ => Judged::Unchecked,
            };
            let mut found = judged.found();
            match judged {
                Judged::NotThere => looked.not_there.extend(part.proof.clone()),
                // What a tool opened is forgotten when the host starts again.
                Judged::NotOpened if was_seen(work, &part) => found = CrewWorkFound::Seen,
                Judged::NotOpened => looked.not_opened.push(part.text.clone()),
                Judged::Seen | Judged::Unchecked => {}
            }
            looked.parts.push(CrewWorkPart {
                text: part.text,
                done: part.done,
                proof: part.proof,
                found: part.done.then_some(found),
                done_at: None,
            });
        }
        looked
    }
}

struct Homes<'a> {
    home: &'a Path,
    also: Vec<PathBuf>,
}

#[derive(Default)]
struct Looked {
    parts: Vec<CrewWorkPart>,
    not_there: Vec<String>,
    not_opened: Vec<String>,
}

/// Whether the host saw the same proof of `part` in an earlier turn.
fn was_seen(work: Option<&Work>, part: &UntilDonePart) -> bool {
    let before = work.and_then(|work| find(&work.before, &part.text));
    before.is_some_and(|before| {
        before.found == Some(CrewWorkFound::Seen) && before.proof == part.proof
    })
}

impl UntilDone {
    /// Each text as one line without Troupe's tags. They come back to the member
    /// in a block of the host with one line for each part, and none may look
    /// like another part or like the end of that block.
    fn in_lines(self) -> Self {
        let some = |text: Option<String>| text.map(|text| line(&text)).filter(|t| !t.is_empty());
        let parts = self.parts.into_iter().map(|part| UntilDonePart {
            text: line(&part.text),
            done: part.done,
            proof: some(part.proof),
        });
        Self {
            goal: line(&self.goal),
            parts: parts.filter(|part| !part.text.is_empty()).collect(),
            why: some(self.why),
            user_said: some(self.user_said),
            ..self
        }
    }
}

/// From two on.
const FROM_TWO: [&str; 19] = [
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// Whether `text` names an amount, in digits or as an English word.
fn has_number(text: &str) -> bool {
    let is_number =
        |word: &String| word.contains(char::is_numeric) || FROM_TWO.contains(&word.as_str());
    words_in(text).iter().any(is_number)
}

/// Whether `sentence` itself says to stop, to do only something or to leave
/// something out, in English or Indonesian. Not in doubt: "don't stop", "go on
/// with only two".
fn says_less(sentence: &str) -> bool {
    const LESS: [&str; 15] = [
        "stop",
        "only",
        "enough",
        "skip",
        "cancel",
        "leave out",
        "berhenti",
        "hentikan",
        "hanya",
        "cuma",
        "cukup",
        "lewati",
        "batalkan",
        "tidak usah",
        "nggak usah",
    ];
    const GOES_ON: [&str; 6] = [
        "go on",
        "going",
        "continue",
        "lanjut",
        "lanjutkan",
        "teruskan",
    ];
    const NOT: [&str; 10] = [
        "don't", "dont", "not", "never", "without", "jangan", "tidak", "nggak", "bukan", "tanpa",
    ];
    let words = words_in(sentence);
    let at = |phrase: &str| {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        words
            .windows(phrase.len())
            .position(|words| words == phrase)
    };
    let is_meant = |at: usize| at == 0 || !NOT.contains(&words[at - 1].as_str());
    !GOES_ON.iter().any(|phrase| at(phrase).is_some())
        && LESS.iter().any(|phrase| at(phrase).is_some_and(is_meant))
}

/// Its words in small letters, without the signs around them.
fn words_in(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let is_sign = |c: char| !c.is_alphanumeric();
    let words = text
        .split_whitespace()
        .map(|word| word.trim_matches(is_sign));
    words
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `message` says no other number than `number`, in digits or as an
/// English word. Not "one", which mostly counts nothing: "good one". One that
/// may be a time, a price or a number to add does not count, nor any in doubt.
pub(super) fn holds_number(message: &str, number: u32) -> bool {
    /// What makes another thing of the number beside it, in English and in
    /// Indonesian.
    const BESIDE: [&str; 73] = [
        "more", "less", "fewer", "than", "least", "or", "not", "no", "number", "at", "in", "by",
        "until", "after", "before", "am", "pm", "a.m", "p.m", "o'clock", "min", "mins", "minutes",
        "h", "hour", "hours", "days", "percent", "dollars", "euros", "usd", "eur", "one",
        "hundred", "thousand", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
        "day", "week", "weeks", "month", "months", "year", "years", "room", "page", "step",
        "version", "lagi", "lebih", "kurang", "atau", "bukan", "nomor", "ke", "jam", "pukul",
        "tanggal", "menit", "hari", "minggu", "bulan", "tahun", "persen", "rb", "ribu", "jt",
        "juta",
    ];
    let word = number
        .checked_sub(2)
        .and_then(|at| FROM_TWO.get(at as usize));
    let message = message.to_lowercase();
    // Any other sign is of the number: "$3", "3%", "3:30".
    let words = message.split_whitespace().map(|word| {
        let word = word.trim_start_matches(['(', '\'']);
        word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\''])
    });
    let words: Vec<&str> = words.collect();
    let is_number = |word: &str| word.contains(char::is_numeric) || FROM_TWO.contains(&word);
    let mut numbers = words.iter().enumerate().filter(|(_, word)| is_number(word));
    let (Some((at, said)), None) = (numbers.next(), numbers.next()) else {
        return false;
    };
    // A sign that stands alone is one of the number too: "3 %".
    let is_sign = |word: &str| !word.is_empty() && !word.contains(char::is_alphanumeric);
    let mut beside = [at.checked_sub(1), Some(at + 1)]
        .into_iter()
        .flatten()
        .filter_map(|at| words.get(at));
    let is_other = beside.any(|word| BESIDE.contains(word) || is_sign(word));
    !is_other && (*said == number.to_string() || word == Some(said))
}

fn line(text: &str) -> String {
    // What turns or hides text on a card.
    let is_hidden = |c: char| {
        (c.is_control() && !c.is_whitespace())
            || matches!(
                c,
                '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            )
            || matches!(c, '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text = text.replace(is_hidden, "");
    let words: Vec<&str> = text.split_whitespace().collect();
    escape_troupe_tags(&words.join(" "))
}
