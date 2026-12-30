//! The member offers a job, or says how far one is.

use troupe_protocol::ws::{work_progress, CrewWorkFound, CrewWorkPart, CrewWorkState, CrewWorkWhy};

use super::{Counts, LastLook, Wish, Work, ROUNDS, WORK_MS};
use crate::crew::secrets::{contains_secret, TOKEN_PREFIXES};

const MAX_PARTS: usize = 20;
/// In characters, as the tool names them to the member.
const MAX_GOAL: usize = 120;
const MAX_TEXT: usize = 200;
const MAX_PROOF: usize = 500;

/// What a member told of a job in one call.
#[derive(Debug, Clone)]
pub struct Told {
    /// The chat of the call and the turn that runs there.
    pub chat: String,
    pub turn: String,
    /// When that turn began (epoch ms).
    pub began_at: u64,
    pub by: TurnBy,
    pub goal: String,
    pub total: Option<u32>,
    /// All parts, with what the host found of each proof in `found`. Of a part
    /// that is not proven to be missing, `None` stands for unchecked.
    pub parts: Vec<CrewWorkPart>,
    /// What it may do to a job that goes on without words in `by`.
    pub takes_away: TakesAway,
    pub next: Wish,
    /// Only with [`Wish::Wait`].
    pub wait_ms: Option<u64>,
    /// One sentence for the person.
    pub why: Option<String>,
}

/// What may become less by words that prove nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakesAway {
    Nothing,
    /// The person wrote no more than a smaller number. It counts for `total`.
    Number,
    /// The person sent what an AI wrote. It counts for `total` and for parts.
    Parts,
}

/// Who began the turn of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnBy {
    /// `words` are what the member quotes of this message to start, change or
    /// stop a job. They have to be in it: who makes this has looked.
    Person {
        words: Option<String>,
    },
    /// A routine or another start of the host, which is no round.
    Host,
    /// It brings the job that stands still what a round of it asked for: the
    /// answers of teammates, or the report of a sub-agent.
    Report,
    Round,
}

/// Whose chat a call came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub member_id: String,
    pub hire: i64,
    pub group_id: Option<String>,
}

/// The job as it stands after the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub work: Work,
    /// Parts the member no longer named. They count as open.
    pub left_out: Vec<String>,
}

/// Why a call changed nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkRefused {
    /// Another job goes on in the chat.
    OneAtATime,
    /// Only the person's words stop a job or change how much it is.
    NeedsWords,
    /// No part is open, so there is nothing to go on with.
    NothingOpen,
    /// The job of this round is over.
    Over,
    /// Too many parts, or a text that is too long.
    TooMuch,
    /// A text looks like a password or a key: one of the part with this
    /// number, counted from 1, or another one of the call.
    Secret { part: Option<usize> },
}

impl WorkRefused {
    /// The code for the member's tool.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::OneAtATime => "one_at_a_time",
            Self::NeedsWords => "needs_user_words",
            Self::NothingOpen => "nothing_open",
            Self::Over => "job_over",
            Self::TooMuch => "too_much",
            Self::Secret { .. } => "looks_like_a_secret",
        }
    }

    /// What the member reads.
    #[must_use]
    pub fn advice(self) -> String {
        let advice = match self {
            Self::OneAtATime => {
                "Another job goes on in this chat, and a chat has one at a time. If the user \
                 changed that job, name its goal or its parts as before, with their exact words \
                 in user_said. If they want this one instead, stop that job first: its goal, next \
                 user_stopped and their exact words. If neither, finish your reply without this \
                 call."
            }
            Self::NeedsWords => {
                "Only the user can stop the job or change how many there must be, in a message. \
                 Put the exact words of that message in user_said. If the user did not say it, \
                 call again with the same total and without user_stopped."
            }
            Self::NothingOpen => {
                "The list names no part, or all of them are done, so there is nothing to go on \
                 with. If parts of a running job are missing, list all of its parts. If not, \
                 finish your reply without this call."
            }
            Self::Over => {
                "This job is over: the user stopped it, or it reached its end. Do nothing more \
                 for it and finish your reply."
            }
            Self::TooMuch => {
                "Too long. At most 20 parts and a total of 1 to 20; 120 characters for the goal, \
                 200 for a part and for why, 500 for a proof and for user_said."
            }
            Self::Secret { part: Some(part) } => {
                return format!(
                    "Part {part} of the list has something that looks like a password or a key, \
                     in its text or its proof. Call again without that, with all the parts."
                )
            }
            Self::Secret { part: None } => {
                "The goal, why or user_said has something that looks like a password or a key. \
                 Call again without that."
            }
        };
        advice.to_string()
    }
}

impl Told {
    fn words(&self) -> Option<&String> {
        match &self.by {
            TurnBy::Person { words } => words.as_ref(),
            TurnBy::Host | TurnBy::Report | TurnBy::Round => None,
        }
    }

    fn check(&self) -> Result<(), WorkRefused> {
        let check = |text: Option<&String>, max, part| match text {
            Some(text) if text.chars().count() > max => Err(WorkRefused::TooMuch),
            Some(text) if holds_secret(text) => Err(WorkRefused::Secret { part }),
            _ => Ok(()),
        };
        check(Some(&self.goal), MAX_GOAL, None)?;
        check(self.why.as_ref(), MAX_TEXT, None)?;
        check(self.words(), MAX_PROOF, None)?;
        for (at, part) in self.parts.iter().enumerate() {
            check(Some(&part.text), MAX_TEXT, Some(at + 1))?;
            check(part.proof.as_ref(), MAX_PROOF, Some(at + 1))?;
        }
        let is_countable = |total: u32| (1..=MAX_PARTS).contains(&(total as usize));
        if self.parts.len() > MAX_PARTS || !self.total.is_none_or(is_countable) {
            return Err(WorkRefused::TooMuch);
        }
        Ok(())
    }
}

/// Changes `works`, all jobs of the chat that are not over and those that ended
/// since the turn began, by one call. Answers which of them it was about, and
/// the parts the member left out.
pub(super) fn hear(
    works: &mut Vec<Work>,
    told: Told,
    seat: &Seat,
    now: u64,
) -> Result<(usize, Vec<String>), WorkRefused> {
    told.check()?;
    let is_for = |work: &Work| {
        work.is_running()
            || (told.by == TurnBy::Report && work.state == CrewWorkState::Halted)
            || (work.is_asking() && (work.is_about(&told.goal) || work.is_changed_by(&told)))
    };
    if let Some(at) = works.iter().position(is_for) {
        let left_out = works[at].hear(told, now)?;
        return Ok((at, left_out));
    }
    // A button of the card answers for the whole turn.
    let was_pressed = |work: &Work| work.was_ended_by_press(told.began_at);
    if told.by == TurnBy::Round || works.iter().any(was_pressed) {
        return Err(WorkRefused::Over);
    }
    let words = told.words().cloned();
    // A second call of the same answer changes its card.
    let same = |work: &Work| work.state == CrewWorkState::Offered && work.turn_id == told.turn;
    let at = works.iter().position(same);
    let mut work = Work {
        id: at.map_or_else(
            || uuid::Uuid::new_v4().to_string(),
            |at| works[at].id.clone(),
        ),
        rev: 0,
        chat_id: told.chat,
        group_id: seat.group_id.clone(),
        member_id: seat.member_id.clone(),
        hire: seat.hire,
        turn_id: told.turn,
        began_at: told.began_at,
        goal: told.goal,
        total: told.total,
        parts: Vec::new(),
        before: Vec::new(),
        state: if words.is_some() {
            CrewWorkState::Working
        } else {
            CrewWorkState::Offered
        },
        phase: None,
        why: None,
        said: None,
        words,
        wish: None,
        wait_ms: None,
        rounds: 0,
        rounds_max: ROUNDS,
        round_turns: Vec::new(),
        open_round: None,
        ended_turn: None,
        worked_ms: 0,
        worked_max_ms: WORK_MS,
        working_since: None,
        counts: Counts::default(),
        last_look: LastLook::No,
        was_cut_off: false,
        in_circles: false,
        was_silent: false,
        is_held: false,
        next_at: None,
        command_id: None,
        stopped_by: None,
        changed_on_phone: None,
        created_at: at.map_or(now, |at| works[at].created_at),
        changed_at: now,
        ended_at: None,
    };
    work.set_parts(told.parts, true, false, now);
    work.set_wish(told.next, told.wait_ms, told.why);
    work.before = work.parts.clone();
    let (done, of) = work_progress(&work.parts, work.total);
    if done == of || told.next == Wish::UserStopped {
        return Err(WorkRefused::NothingOpen);
    }
    for (other, old) in works.iter_mut().enumerate() {
        if at != Some(other) && old.state != CrewWorkState::Ended {
            old.end(CrewWorkWhy::Replaced, now);
        }
    }
    let at = at.unwrap_or(works.len());
    if at == works.len() {
        works.push(work);
    } else {
        works[at] = work;
    }
    Ok((at, Vec::new()))
}

impl Work {
    /// Whether `goal` names this job.
    pub fn is_about(&self, goal: &str) -> bool {
        key(&self.goal) == key(goal)
    }

    /// Whether Stop or No thanks was pressed since `since` (epoch ms). A person
    /// who said it in words may ask for another job in the same turn.
    fn was_ended_by_press(&self, since: u64) -> bool {
        matches!(self.why, Some(CrewWorkWhy::Stopped | CrewWorkWhy::Declined))
            && self.wish != Some(Wish::UserStopped)
            && self.ended_at.is_some_and(|at| at >= since)
    }

    /// Whether the person's words change this job, not another one: the call
    /// stops it, or still names a part of it.
    fn is_changed_by(&self, told: &Told) -> bool {
        let is_its = |part: &CrewWorkPart| find(&self.before, &part.text).is_some();
        let is_person = told.words().is_some() || self.gets_smaller(told) || self.gets_less(told);
        is_person && (told.next == Wish::UserStopped || told.parts.iter().any(is_its))
    }

    fn gets_smaller(&self, told: &Told) -> bool {
        let (_, of) = work_progress(&self.parts, self.total);
        told.takes_away != TakesAway::Nothing
            && self.is_running()
            && told.total.is_some_and(|total| total < of)
    }

    /// Whether the call may leave out parts, because it brings no new work.
    fn gets_less(&self, told: &Told) -> bool {
        let is_old_or_done = |part: &CrewWorkPart| {
            let is_done = part.done && part.found != Some(CrewWorkFound::Missing);
            is_done || find(&self.before, &part.text).is_some()
        };
        told.takes_away == TakesAway::Parts
            && self.is_running()
            && told.parts.iter().all(is_old_or_done)
    }

    /// A call about this job. Without the person's words it can neither end nor
    /// get smaller, but for what the call may take away.
    fn hear(&mut self, told: Told, now: u64) -> Result<Vec<String>, WorkRefused> {
        let has_words = told.words().is_some();
        let is_allowed = match told.by {
            TurnBy::Person { .. } => self.is_about(&told.goal) || self.is_changed_by(&told),
            TurnBy::Host => false,
            TurnBy::Report => self.state == CrewWorkState::Halted,
            TurnBy::Round if self.open_round.as_ref() == Some(&told.turn) => true,
            TurnBy::Round => return Err(WorkRefused::Over),
        };
        if !is_allowed {
            return Err(WorkRefused::OneAtATime);
        }
        let changes_total = told.total.is_some() && told.total != self.total;
        let gets_smaller = self.gets_smaller(&told);
        let may_drop = has_words || self.gets_less(&told);
        if !has_words && ((changes_total && !gets_smaller) || told.next == Wish::UserStopped) {
            return Err(WorkRefused::NeedsWords);
        }
        if told.next == Wish::UserStopped {
            // Whatever is in the list: what is done stays on the card.
            self.end(CrewWorkWhy::Stopped, now);
            self.wish = Some(Wish::UserStopped);
            return Ok(Vec::new());
        }
        if told.parts.is_empty() {
            return Err(WorkRefused::NothingOpen);
        }
        if has_words {
            self.goal = told.goal;
        }
        let is_report = told.by == TurnBy::Report;
        let (_, before) = work_progress(&self.before, self.total);
        // "These three are enough", which names no number.
        let is_enough = may_drop
            && told.next == Wish::Done
            && told
                .parts
                .iter()
                .all(|part| part.done && part.found != Some(CrewWorkFound::Missing));
        // A smaller number drops no part.
        let had_total = self.total.is_some() && !gets_smaller;
        self.total = told.total.or(self.total.filter(|_| !is_enough));
        let left_out = self.set_parts(told.parts, may_drop, had_total, now);
        if self.parts.len() > MAX_PARTS {
            return Err(WorkRefused::TooMuch);
        }
        if work_progress(&self.parts, self.total).1 > before && self.last_look == LastLook::Made {
            // It got larger, and nobody looked at what is new.
            self.last_look = LastLook::No;
        }
        if is_report {
            // It still waits for the person, and hears of no end of this turn.
            self.before = self.parts.clone();
        } else {
            self.set_wish(told.next, told.wait_ms, told.why);
        }
        Ok(left_out)
    }

    fn set_wish(&mut self, wish: Wish, wait_ms: Option<u64>, why: Option<String>) {
        self.wish = Some(wish);
        self.wait_ms = wait_ms;
        self.said = why.filter(|_| matches!(wish, Wish::AskUser | Wish::Wait | Wish::Cannot));
    }

    /// Takes the member's list. What it no longer names stays as open, unless
    /// it `may_drop` it: a part that was done, and any part unless the job
    /// `had_total`, a number. Answers those.
    fn set_parts(
        &mut self,
        told: Vec<CrewWorkPart>,
        may_drop: bool,
        had_total: bool,
        now: u64,
    ) -> Vec<String> {
        let mut parts: Vec<CrewWorkPart> = Vec::with_capacity(told.len());
        for mut part in told {
            if find(&parts, &part.text).is_some() {
                continue;
            }
            if part.done {
                part.found.get_or_insert(CrewWorkFound::Unchecked);
                part.done = part.found != Some(CrewWorkFound::Missing);
            }
            let done_at = find(&self.before, &part.text).and_then(|before| before.done_at);
            part.done_at = part.done.then(|| done_at.unwrap_or(now));
            parts.push(part);
        }
        let mut left_out = Vec::new();
        for old in &self.before {
            let counts = old.done || !had_total;
            if !may_drop && counts && find(&parts, &old.text).is_none() {
                left_out.push(old.text.clone());
                parts.push(CrewWorkPart {
                    text: old.text.clone(),
                    done: false,
                    proof: None,
                    found: None,
                    done_at: None,
                });
            }
        }
        self.parts = parts;
        left_out
    }
}

/// The part named `text`, whatever its case and spaces.
pub fn find<'a>(parts: &'a [CrewWorkPart], text: &str) -> Option<&'a CrewWorkPart> {
    let text = key(text);
    parts.iter().find(|part| key(&part.text) == text)
}

/// Whether `text` holds a secret. The long id of a document in a link is none:
/// it looks like a key, and the person opens the document by it.
fn holds_secret(text: &str) -> bool {
    let mut checked = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, link) = rest.split_at(at + 3);
        let ends = |c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>');
        let (link, after) = link.split_at(link.find(ends).unwrap_or(link.len()));
        checked.push_str(before);
        checked.push_str(&without_ids(link));
        rest = after;
    }
    checked.push_str(rest);
    contains_secret(&checked)
}

/// `link` without the pieces of its path and the `id` behind it. A piece with
/// the look of a known key stays, and so does all of a link that lets anyone
/// who has it post something.
fn without_ids(link: &str) -> String {
    if link.starts_with("hooks.") || link.contains("webhook") {
        return link.to_string();
    }
    let (path, query) = link.split_at(link.find(['?', '#']).unwrap_or(link.len()));
    let is_known = |piece: &str| {
        let is_key = |prefix: &&str| piece.starts_with(prefix);
        piece.contains([':', '@']) || TOKEN_PREFIXES.iter().any(is_key)
    };
    let pieces = path.split('/').enumerate();
    let pieces = pieces.map(|(at, piece)| {
        if at == 0 || is_known(piece) {
            piece
        } else {
            "x"
        }
    });
    let path: Vec<&str> = pieces.collect();
    let is_id = |field: &str| field.trim_start_matches(['?', '#']).starts_with("id=");
    let fields = query.split('&');
    let fields: Vec<&str> = fields.map(|f| if is_id(f) { "?id=" } else { f }).collect();
    format!("{}{}", path.join("/"), fields.join("&"))
}

fn key(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
