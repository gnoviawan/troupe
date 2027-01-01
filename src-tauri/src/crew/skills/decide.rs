//! What becomes of a skill that a member wants to keep: it is saved at once,
//! waits for the user's yes, or is refused.
//!
//! At once only with the user's own words as proof ([`super::proof`]), and
//! when nothing in it is for the user alone to say: a line of the user's, an
//! address nobody wrote, a skill the user took back. Everything else asks, and
//! so does all that the user wrote on their phone, and all from a member that knows
//! of words from there which nobody has seen: whoever has the phone could change
//! how the member works from then on.
//! This decides from what it is given and changes nothing.

use std::collections::BTreeSet;

use troupe_protocol::ws::{
    CrewNoteBy, CrewNoteFrom, CrewSkillChangeKind, CrewSkillFields, CrewSkillLine, CrewSkillLineBy,
    CrewSkillOffer, CrewSkillOfferState, CrewSkillRefusal, CrewSkillText, CrewSkillWhy,
};

use super::book::{checked, A_WHILE_MS, MAX_ON, MAX_SKILLS};
use super::change::lines;
use super::proof::Said;
use super::sentence::shortened;
use super::similar::{is_like, long_words};
use super::tell::opened;
use super::{Book, Draft, Lesson, Skill, SkillError};
use crate::crew::addresses::addresses;
use crate::crew::secrets::contains_secret;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// The most of the user's words that are kept with a skill.
const MAX_BECAUSE: usize = 240;
/// What the host puts behind a line of the user's, for the member to read.
pub(super) const USERS: &str = " [user]";

/// What the member wants to keep, as it says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    /// The name of the skill it changes; `None` for a new one.
    pub skill: Option<String>,
    /// The `rev` the change was made over.
    pub base: Option<u64>,
    pub fields: CrewSkillFields,
    pub because: Option<String>,
    /// This is other work than that of the skill the host named.
    pub other_work: bool,
}

/// When and where it wants that.
pub(super) struct Moment<'a> {
    pub(super) said: &'a Said,
    /// `at` is now.
    pub(super) from: CrewNoteFrom,
    /// The chat is for a group that keeps to itself.
    pub(super) is_private: bool,
    /// The user wrote on their phone what the chat works on.
    pub(super) on_phone: bool,
    /// The chat knows of words from there that the user has not seen in Troupe.
    pub(super) has_unseen: bool,
    /// Whether the skill may be told in this chat.
    pub(super) may_tell: &'a dyn Fn(&Skill) -> bool,
}

/// Why the member may not do that. `message` is for the member to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotDone {
    pub code: &'static str,
    pub message: String,
}

pub(super) fn not_done<T>(code: &'static str, message: impl Into<String>) -> Result<T, NotDone> {
    let message = message.into();
    Err(NotDone { code, message })
}

impl From<SkillError> for NotDone {
    fn from(error: SkillError) -> Self {
        let SkillError::Refused(refused) = error else {
            let message = "The skill could not be saved. Go on without it.".to_string();
            let code = error.code();
            return Self { code, message };
        };
        let field = refused.field.unwrap_or_else(|| "skill".to_string());
        let (code, why) = match refused.reason {
            CrewSkillRefusal::Missing => ("missing", "is empty"),
            CrewSkillRefusal::TooLong => ("too_long", "is too long"),
            CrewSkillRefusal::TooMany => ("too_many", "has too many lines"),
            CrewSkillRefusal::NotOneLine => ("not_one_line", "has a line break in a line"),
            CrewSkillRefusal::MayHoldSecret => (
                "may_hold_secret",
                "may hold a password or a key, which no skill may have",
            ),
            _ => ("not_saved", "could not be saved"),
        };
        let message = format!("`{field}` {why}.");
        Self { code, message }
    }
}

/// What becomes of `wish`, for the skills in `book`.
pub(super) fn decide(book: &Book, wish: &Wish, moment: &Moment<'_>) -> Result<Lesson, NotDone> {
    if !book.learns {
        return not_done(
            "learning_off",
            "The user switched learning off. A skill can be taught in About.",
        );
    }
    let old = match &wish.skill {
        Some(name) => Some(own(book, name, moment.may_tell)?),
        None => None,
    };
    let text = checked(owned(
        &wish.fields,
        old.map(|skill| &skill.text),
        moment.said,
    ))?;
    match old {
        Some(skill) => check_change(book, skill, &text, wish, moment)?,
        None => check_new(book, &text, wish, moment)?,
    }
    let because = proof(wish.because.as_deref(), moment.said)?;
    let is_own_idea = because.is_none();
    let strange = strange_lines(old, &text, moment.said);
    let why = why_ask(book, old, &text, moment, is_own_idea, !strange.is_empty());
    if is_own_idea && !may_suggest(book, old, &text, moment) {
        return not_done(
            "not_now",
            "Do not suggest a skill now. Go on without it, and do not try again in this chat.",
        );
    }
    let draft = Draft {
        skill_id: old.map(|skill| skill.id.clone()),
        text,
        because,
        from: moment.from.clone(),
    };
    Ok(match why {
        Some(why) => Lesson::Ask(draft, why, strange),
        None => Lesson::Save(draft),
    })
}

/// The skill of the member called `name`. One that may not be told here is not
/// there at all.
pub(super) fn own<'a>(
    book: &'a Book,
    name: &str,
    may_tell: &dyn Fn(&Skill) -> bool,
) -> Result<&'a Skill, NotDone> {
    let skill = book
        .named(name.trim(), None)
        .filter(|skill| may_tell(skill));
    match skill {
        Some(skill) if skill.on => Ok(skill),
        Some(_) => not_done(
            "switched_off",
            "The user switched this skill off. Do the work without it.",
        ),
        None => not_done("no_such_skill", "You have no skill with this name."),
    }
}

/// `fields` with the owner of each line: a line that was there keeps its own,
/// and one that stands in the user's message is the user's.
fn owned(fields: &CrewSkillFields, old: Option<&CrewSkillText>, said: &Said) -> CrewSkillText {
    let each = |new: &[String], old: &[CrewSkillLine]| {
        let line = |text: &String| {
            let text = text.trim();
            let text = text.strip_suffix(USERS.trim()).unwrap_or(text).trim();
            let was = old.iter().find(|line| line.text == text);
            let by = match was {
                Some(line) => line.by,
                None if said.has_line(text) => CrewSkillLineBy::User,
                None => CrewSkillLineBy::Member,
            };
            let text = text.to_string();
            CrewSkillLine { text, by }
        };
        new.iter().map(line).collect()
    };
    let none: &[CrewSkillLine] = &[];
    CrewSkillText {
        name: fields.name.clone(),
        when: fields.when.clone(),
        steps: each(&fields.steps, old.map_or(none, |old| old.steps.as_slice())),
        look_out: each(
            &fields.look_out,
            old.map_or(none, |old| old.look_out.as_slice()),
        ),
    }
}

fn check_change(
    book: &Book,
    skill: &Skill,
    text: &CrewSkillText,
    wish: &Wish,
    moment: &Moment<'_>,
) -> Result<(), NotDone> {
    if wish.base != Some(skill.rev) {
        let now = opened(skill, true);
        return not_done(
            "changed_meanwhile",
            format!("The skill is not as you read it. Make your change to this:\n{now}"),
        );
    }
    if *text == skill.text {
        return not_done("nothing_new", "The skill says all of this already.");
    }
    check_name(book, text, Some(&skill.id), moment)
}

/// A name belongs to one skill, also to one the member may not hear of here.
fn check_name(
    book: &Book,
    text: &CrewSkillText,
    but: Option<&str>,
    moment: &Moment<'_>,
) -> Result<(), NotDone> {
    match book.named(&text.name, but) {
        None => Ok(()),
        Some(other) if (moment.may_tell)(other) => is_there(other),
        Some(_) => not_done("choose_another_name", "Choose a name that says more."),
    }
}

fn is_there(skill: &Skill) -> Result<(), NotDone> {
    let name = &skill.text.name;
    if !skill.on {
        return not_done(
            "switched_off",
            format!("The user switched off your skill \"{name}\" for work like this. Leave it."),
        );
    }
    not_done(
        "one_is_there",
        format!(
            "You have the skill \"{name}\" for work like this. Read it and change it. Only if \
             this is different work, call again with `otherWork` and another name."
        ),
    )
}

fn check_new(
    book: &Book,
    text: &CrewSkillText,
    wish: &Wish,
    moment: &Moment<'_>,
) -> Result<(), NotDone> {
    check_name(book, text, None, moment)?;
    if !wish.other_work {
        let mut told = book.skills.iter().filter(|skill| (moment.may_tell)(skill));
        if let Some(skill) = told.find(|skill| is_like(&skill.text, text)) {
            return is_there(skill);
        }
        let mut used = book.last_uses.iter().rev();
        let used = used.find(|used| is_here_today(&used.from, moment));
        let used = used.and_then(|used| book.skill(&used.skill_id).ok());
        if let Some(skill) = used.filter(|skill| skill.on && (moment.may_tell)(skill)) {
            return is_there(skill);
        }
    }
    if book.skills.len() >= MAX_SKILLS {
        return not_done(
            "full",
            "You have as many skills as you can have. The user can delete some in About.",
        );
    }
    Ok(())
}

/// Whether `from` is this chat, at most a day ago.
fn is_here_today(from: &CrewNoteFrom, moment: &Moment<'_>) -> bool {
    from.chat_id == moment.from.chat_id && is_within(from.at, DAY_MS, moment)
}

fn is_within(at: u64, time: u64, moment: &Moment<'_>) -> bool {
    at.saturating_add(time) > moment.from.at
}

/// The whole sentence of the user that led to it, when the user wrote it.
fn proof(because: Option<&str>, said: &Said) -> Result<Option<String>, NotDone> {
    let quote = because.unwrap_or_default();
    let Some(sentence) = said.sentence_with(quote) else {
        return Ok(None);
    };
    if contains_secret(&sentence) {
        return not_done(
            "may_hold_secret",
            "`because` stands beside what may be a password or a key. Copy other words of the \
             user.",
        );
    }
    Ok(Some(shortened(sentence, quote, MAX_BECAUSE)))
}

/// Why the user is asked first; `None` when it is saved at once.
fn why_ask(
    book: &Book,
    old: Option<&Skill>,
    text: &CrewSkillText,
    moment: &Moment<'_>,
    is_own_idea: bool,
    is_strange: bool,
) -> Option<CrewSkillWhy> {
    let is_elsewhere_too = |skill: &Skill| moment.is_private && skill.only_in.is_none();
    // First, because a yes takes the words of the group everywhere.
    if old.is_some_and(is_elsewhere_too) {
        Some(CrewSkillWhy::PrivateGroup)
    } else if moment.on_phone {
        Some(CrewSkillWhy::FromPhone)
    } else if moment.has_unseen {
        Some(CrewSkillWhy::UnseenWords)
    } else if moment.said.has_from_phone() {
        // Somebody looked meanwhile. That is no yes to a skill.
        Some(CrewSkillWhy::FromPhone)
    } else if is_strange {
        Some(CrewSkillWhy::NewAddress)
    } else if old.is_some_and(|skill| touches_the_users(skill, text, moment.said)) {
        Some(CrewSkillWhy::YourLine)
    } else if was_taken_back(book, old, text, moment) || is_careful(book, moment) {
        Some(CrewSkillWhy::AfterUndo)
    } else if is_own_idea {
        Some(CrewSkillWhy::OwnIdea)
    } else if old.is_none() && book.count_on() >= MAX_ON {
        Some(CrewSkillWhy::TooManyOn)
    } else if old.is_none() && learned_here_today(book, moment) {
        Some(CrewSkillWhy::SecondToday)
    } else {
        None
    }
}

fn is_careful(book: &Book, moment: &Moment<'_>) -> bool {
    book.asks_until.is_some_and(|until| until > moment.from.at)
}

fn learned_here_today(book: &Book, moment: &Moment<'_>) -> bool {
    book.changes.iter().any(|change| {
        change.kind == CrewSkillChangeKind::Learned
            && change.from.by == CrewNoteBy::Member
            && is_here_today(&change.from, moment)
    })
}

/// Whether the user took back a change of this skill, or one that was like it.
fn was_taken_back(
    book: &Book,
    old: Option<&Skill>,
    text: &CrewSkillText,
    moment: &Moment<'_>,
) -> bool {
    let is_recent = |at| is_within(at, A_WHILE_MS, moment);
    let Some(skill) = old else {
        let mut taken = book.taken_back.iter();
        return taken.any(|taken| is_recent(taken.at) && taken.is_like(text));
    };
    let mut changes = book.changes.iter();
    changes.any(|change| change.skill_id == skill.id && change.undone_at.is_some_and(is_recent))
}

/// Whether the member may suggest what the user said nothing of.
fn may_suggest(
    book: &Book,
    old: Option<&Skill>,
    text: &CrewSkillText,
    moment: &Moment<'_>,
) -> bool {
    let is_in_the_way = |offer: &CrewSkillOffer| {
        let waits = offer.state == CrewSkillOfferState::Open;
        let is_todays = offer.because.is_none() && is_here_today(&offer.from, moment);
        let is_like_it = match old {
            Some(skill) => offer.skill_id.as_deref() == Some(skill.id.as_str()),
            None => is_like(&offer.text, text),
        };
        let was_refused = offer.state == CrewSkillOfferState::Refused
            && offer
                .closed_at
                .is_some_and(|at| is_within(at, A_WHILE_MS, moment));
        waits || is_todays || (is_like_it && was_refused)
    };
    !book.offers.iter().any(is_in_the_way)
        && !was_taken_back(book, old, text, moment)
        && !is_careful(book, moment)
}

/// The lines of `text` with an address that is neither in the user's message
/// nor in the skill as it was.
fn strange_lines(old: Option<&Skill>, text: &CrewSkillText, said: &Said) -> Vec<String> {
    let all_of = |text: &CrewSkillText| {
        let mut all = vec![text.name.clone(), text.when.clone()];
        all.extend(lines(text));
        all
    };
    let known = old.map_or_else(Vec::new, |skill| all_of(&skill.text));
    let known = known.iter().map(String::as_str).chain(said.messages());
    let known: BTreeSet<String> = known.flat_map(addresses).collect();
    let mut all = all_of(text);
    all.retain(|line| !addresses(line).is_subset(&known));
    all
}

/// Whether `text` changes what the user wrote in `skill`, and not to other
/// words of the user's.
fn touches_the_users(skill: &Skill, text: &CrewSkillText, said: &Said) -> bool {
    let old = &skill.text;
    let is_theirs = skill.from.by == CrewNoteBy::User;
    let changes = |old: &str, new: &str| old != new && !said.proves(new);
    ((is_theirs || skill.named_by_user) && changes(&old.name, &text.name))
        || ((is_theirs || skill.when_by_user) && changes(&old.when, &text.when))
        || !keeps_the_users(&old.steps, &text.steps)
        || !keeps_the_users(&old.look_out, &text.look_out)
}

/// Whether each of the user's lines in `old` is in `new`, in the same order. In
/// the place of one, between the lines that stay, there may be another of the
/// user's own about the same.
fn keeps_the_users(old: &[CrewSkillLine], new: &[CrewSkillLine]) -> bool {
    let replaces = |new: &[CrewSkillLine], missing: &[&str]| {
        let is_new = |line: &&CrewSkillLine| {
            line.by == CrewSkillLineBy::User && !old.iter().any(|old| old.text == line.text)
        };
        let mut new: Vec<_> = new.iter().filter(is_new).collect();
        missing.iter().all(|missing| {
            let words = long_words(missing);
            let is_about_it = |line: &&CrewSkillLine| !words.is_disjoint(&long_words(&line.text));
            let found = new.iter().position(is_about_it);
            found.map(|at| new.remove(at)).is_some()
        })
    };
    let (mut at, mut missing) = (0, Vec::new());
    for line in old {
        let is_it = |new: &CrewSkillLine| new.text == line.text;
        match new[at..].iter().position(is_it) {
            Some(next) => {
                if !replaces(&new[at..at + next], &missing) {
                    return false;
                }
                missing.clear();
                at += next + 1;
            }
            None if line.by == CrewSkillLineBy::Member => {}
            None if new.iter().any(is_it) => return false,
            None => missing.push(line.text.as_str()),
        }
    }
    replaces(&new[at..], &missing)
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
