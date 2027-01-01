//! What the list and the sheet say about a skill: who made it and when, whether it was used, and why it
//! waits for the person.

use model::crew_skills::{MAX_ON, MAX_SKILLS};
use model::crew_talks::asked_because_unseen;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkill, CrewSkillOffer, CrewSkillRefusal, CrewSkillWhy};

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

/// Why a skill has "Check it" in the place of its switch, a line for each reason.
pub(super) fn waits(s: &State, member: &str, skill: &CrewSkill, offer: Option<&CrewSkillOffer>) -> Vec<String> {
    let file = skill.file_changed.then(|| "Its file was changed on your computer".to_owned());
    offer.map(|offer| offered(s, member, offer)).into_iter().chain(file).collect()
}

/// What a teammate wants, and why it is not done yet: "Bima wants to change this skill. It changes or
/// takes out a line of yours."
pub(super) fn offered(s: &State, member: &str, offer: &CrewSkillOffer) -> String {
    let does = if offer.skill_id.is_some() { "wants to change this skill" } else { "suggests this skill" };
    let does = format!("{} {does}", s.crew_name(member));
    let mut why = why_asked(s, member, offer);
    if !offer.strange.is_empty() {
        why.push("An address or a number in it is not from you.".to_owned());
    }
    if why.is_empty() { does } else { format!("{does}. {}", why.join(" ")) }
}

/// Why the person is asked first. The sheet has more to say about an address nobody wrote, so that one
/// is not here.
pub(super) fn why_asked(s: &State, member: &str, offer: &CrewSkillOffer) -> Vec<String> {
    let name = s.crew_name(member);
    let own = offer.because.is_none() || offer.why == CrewSkillWhy::OwnIdea;
    let why = match offer.why {
        CrewSkillWhy::YourLine => Some("It changes or takes out a line of yours.".to_owned()),
        CrewSkillWhy::AfterUndo => Some("You took back or turned down something like it before.".to_owned()),
        CrewSkillWhy::FromPhone => Some("You wrote it in Telegram, so it waits for your yes here.".to_owned()),
        CrewSkillWhy::UnseenWords => Some(asked_because_unseen(&name)),
        CrewSkillWhy::SecondToday => Some("It is the second new skill from one chat in a day.".to_owned()),
        // These are said here for as long as they are so, whatever the reason was.
        CrewSkillWhy::OwnIdea | CrewSkillWhy::PrivateGroup | CrewSkillWhy::TooManyOn | CrewSkillWhy::NewAddress | CrewSkillWhy::Unknown => None,
    };
    // Whatever the reason was then, a new one cannot be kept while so many are on.
    let full = cannot_keep(s, member, offer).then(|| format!("{name} follows {MAX_ON} skills already. Switch one off before you keep it."));
    let own = own.then(|| format!("It is {name}'s own idea."));
    counts_where(s, member, offer).into_iter().chain(own).chain(why).chain(full).collect()
}

/// The group that keeps to itself which a suggestion comes from, and what a sentence says after it.
fn kept_to<'a>(s: &'a State, offer: &CrewSkillOffer) -> Option<(&'a str, &'static str)> {
    let group = offer.from.place.as_ref().and_then(CrewPlace::group).and_then(|id| s.group_named(id));
    match group.filter(|group| group.told_elsewhere() == Some(false)) {
        Some(group) => Some((group.name.as_str(), ", which keeps to itself")),
        None => (offer.why == CrewSkillWhy::PrivateGroup).then_some(("a group that keeps to itself", "")),
    }
}

/// The same in one, for the sheet that keeps the words after their suggestion closed.
pub(super) fn private_group(s: &State, offer: &CrewSkillOffer) -> Option<String> {
    kept_to(s, offer).map(|(group, which)| format!("{group}{which}"))
}

/// The same of a skill that is used in one group and nowhere else.
pub(super) fn only_group(s: &State, skill: &CrewSkill) -> Option<String> {
    let group = s.group_named(skill.only_in.as_deref()?);
    Some(group.map_or_else(|| "a group that is gone".to_owned(), |group| format!("{}, which keeps to itself", group.name)))
}

/// The words come from a group that keeps to itself. A new skill stays there, as one that was learned
/// there, and a change would count in every chat.
fn counts_where(s: &State, member: &str, offer: &CrewSkillOffer) -> Option<String> {
    let skill = offer.skill_id.as_deref().and_then(|id| s.crew_ui.skills.list.skill(member, id));
    if skill.is_some_and(|skill| skill.only_in.is_some()) {
        return None;
    }
    let (group, which) = kept_to(s, offer)?;
    let name = s.crew_name(member);
    Some(match &offer.skill_id {
        Some(_) => format!("This comes from {group}{which}. Keep it and {name} uses it in every chat."),
        None => format!("This comes from {group}{which}. Keep it and {name} uses it only there."),
    })
}

/// Where a new skill would count, for its card: "only for Board team". None when that is everywhere.
pub(super) fn only_there(s: &State, offer: &CrewSkillOffer) -> Option<String> {
    let (group, _) = kept_to(s, offer).filter(|_| offer.skill_id.is_none())?;
    Some(format!("only for {group}"))
}

/// Whether a teammate follows as many skills as is possible at a time.
pub(super) fn follows_enough(s: &State, member: &str) -> bool {
    s.crew_ui.skills.list.list(member).iter().filter(|skill| skill.on).count() >= MAX_ON
}

/// A new skill cannot be kept while so many are on.
pub(super) fn cannot_keep(s: &State, member: &str, offer: &CrewSkillOffer) -> bool {
    offer.skill_id.is_none() && follows_enough(s, member)
}

/// Why a teammate can get no new skill now, as the host would say it.
pub(super) fn no_room(s: &State, member: &str) -> Option<CrewSkillRefusal> {
    if s.crew_ui.skills.list.list(member).len() >= MAX_SKILLS {
        return Some(CrewSkillRefusal::Full);
    }
    follows_enough(s, member).then_some(CrewSkillRefusal::TooManyOn)
}

/// Whether a skill was used, once in one line.
fn use_words(skill: &CrewSkill, whole: bool, now: i64) -> Option<String> {
    // One that is off is not used because it is off.
    let long_ago = |ms: u64| skill.on && now - at(ms) > LONG_UNUSED;
    if skill.uses == 0 {
        return (whole || !uses_lost(skill) && long_ago(skill.from.at)).then(|| times(skill));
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

/// The computer lost its record and made the skill anew from its file. Nobody knows who wrote it then,
/// or how often it was used before.
fn uses_lost(skill: &CrewSkill) -> bool {
    skill.uses == 0 && skill.from.by == CrewNoteBy::Unclear
}

fn times(skill: &CrewSkill) -> String {
    match skill.uses {
        _ if uses_lost(skill) => "how often it was used isn't known".to_owned(),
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
