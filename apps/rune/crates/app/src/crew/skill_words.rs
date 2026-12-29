//! What the list and the sheet say about a skill: who made it and when, and whether it was used.

use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkill};

use super::local_time;
use crate::State;

/// A skill that was not used for so long says so.
const LONG_UNUSED: i64 = 90 * 86_400_000;

/// The quiet line under a skill in the list. Who made it and when comes first, then one thing about
/// its use, then its folder. `whole` has all of it. Without it only what a person has to know is
/// there: whose copy it is, the group it is for, and that nobody used it for a long time.
pub(super) fn under(s: &State, skill: &CrewSkill, whole: bool, now: i64) -> String {
    let made = local_time::day_and_year(at(skill.from.at), now);
    let who = match &skill.given_by {
        Some(giver) => Some(format!("from {}", s.skill_giver(giver))),
        None if whole && skill.only_in.is_none() => learned(s, &skill.from),
        None => None,
    };
    let group = skill.only_in.as_deref().map(|group| {
        s.group_named(group).map_or_else(|| "learned in a group that is gone".to_owned(), |group| format!("only for {}", group.name))
    });
    let mut parts: Vec<String> = who.map(|who| format!("{who} \u{b7} {made}")).into_iter().chain(group).collect();
    parts.extend(use_words(skill, whole, now));
    parts.extend(whole.then(|| skill.path.clone()));
    first_big(&parts.join(" \u{b7} "))
}

/// Whether a skill was used, once in one line.
fn use_words(skill: &CrewSkill, whole: bool, now: i64) -> Option<String> {
    // One that is off is not used because it is off.
    let long_ago = |ms: u64| skill.on && now - at(ms) > LONG_UNUSED;
    if skill.uses == 0 {
        return (whole || long_ago(skill.from.at)).then(|| "not used yet".to_owned());
    }
    match skill.last_used_at.filter(|last| long_ago(*last)) {
        Some(_) if whole => Some(used(skill, now)),
        Some(last) => Some(format!("not used since {}", local_time::day_and_year(at(last), now))),
        None => whole.then(|| times(skill)),
    }
}

/// "used 4 times, last on 2 Dec".
pub(super) fn used(skill: &CrewSkill, now: i64) -> String {
    match skill.last_used_at.map(|last| day(last, now)).filter(|_| skill.uses > 0) {
        None => times(skill),
        Some(last) if skill.uses == 1 => format!("{}, {last}", times(skill)),
        Some(last) => format!("{}, last {last}", times(skill)),
    }
}

fn times(skill: &CrewSkill) -> String {
    match skill.uses {
        0 => "not used yet".to_owned(),
        1 => "used once".to_owned(),
        n => format!("used {n} times"),
    }
}

/// These words at the start of a line.
pub(super) fn first_big(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn at(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

/// A day inside a sentence: "today", "yesterday", "on 2 Dec".
fn day(ms: u64, now: i64) -> String {
    match local_time::days_from(at(ms), now) {
        0 => "today".to_owned(),
        -1 => "yesterday".to_owned(),
        _ => format!("on {}", local_time::ended(at(ms), now)),
    }
}

/// Where a skill was learned. None when nobody knows.
fn learned(s: &State, from: &CrewNoteFrom) -> Option<String> {
    match from.by {
        CrewNoteBy::Unclear => return None,
        CrewNoteBy::User => return Some("added by you".to_owned()),
        CrewNoteBy::Member => {}
    }
    let place = from.place.as_ref()?;
    Some(match place {
        CrewPlace::Personal => "taught in chat".to_owned(),
        CrewPlace::Group { .. } => {
            let group = place.group().and_then(|id| s.group_named(id));
            group.map_or_else(|| "learned in a group".to_owned(), |group| format!("learned in {}", group.name))
        }
        CrewPlace::Teammates | CrewPlace::Initiative => "learned at work".to_owned(),
    })
}

#[cfg(test)]
#[path = "skill_words_tests.rs"]
mod tests;
