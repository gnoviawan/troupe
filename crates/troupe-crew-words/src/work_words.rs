//! What a job says of itself that a teammate goes on with, round after round, until it is done: how
//! far it is, why it stands still, and how it ended. The card of the job in the app and the news of it
//! on the phone both take their words from here.

use std::borrow::Cow;

use troupe_protocol::ws::{
    CrewWork, CrewWorkFound as Found, CrewWorkPart, CrewWorkPhase as Phase, CrewWorkState as Is, CrewWorkWhy as Why,
};

/// Why a job in a group stands still when its teammates used up their hand-offs.
const AS_OFTEN: &str = "They asked each other as often as you allow.";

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

/// What stands between the teammate's name and the title of a job that wants an answer.
#[must_use]
pub fn wants(work: &CrewWork) -> &'static str {
    match work.why {
        Some(Why::Asks) => "has a question about",
        Some(Why::Stuck) => "is stuck on",
        Some(Why::Cannot) => "can't finish",
        _ => "needs your answer on",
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
            let why = if work.in_circles {
                "The same step gave the same answer again and again."
            } else {
                "3 rounds brought nothing new."
            };
            let words = so_far(work, why);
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

/// Whether the host itself found the proof of a part.
#[must_use]
pub fn is_seen(part: &CrewWorkPart) -> bool {
    part.found == Some(Found::Seen)
}

/// "1 s", "41 s", "2 min", "1 h 5 min". What took no time at all took a second.
#[must_use]
pub fn duration(ms: i64) -> String {
    let secs = (ms.max(0) / 1000).max(1);
    match (secs / 3600, secs / 60 % 60) {
        (0, 0) => format!("{secs} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// `words` with a big first letter.
#[must_use]
pub fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
