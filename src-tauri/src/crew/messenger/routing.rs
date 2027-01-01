//! For whom a message is. Nothing here asks an AI, reads or keeps anything.
//!
//! In this order:
//! 1. It answers a message: whoever wrote that, in the same place.
//! 2. It begins with a name: that teammate or group. A name further on picks
//!    nobody.
//! 3. There is only one teammate.
//! 4. The one the person last wrote to, when that was less than 12 hours ago
//!    and nobody else has written since.
//! 5. Otherwise the person is asked.

use super::words;
use crate::crew::model::{CrewGroup, CrewMember, CrewState};

/// So long a message without a name goes on with the last talk.
const GOES_ON_FOR_MS: i64 = 12 * 60 * 60 * 1000;

/// Who gets a message, by their ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum To {
    /// In the teammate's own chat.
    Member(String),
    /// In a group, for these of its members, or its lead when there are none.
    Group { id: String, members: Vec<String> },
}

impl To {
    /// As the records name it: `mia`, `#shop` or `#shop/mia,leo`. No id has one
    /// of these three marks in it.
    pub(super) fn key(&self) -> String {
        match self {
            Self::Member(id) => id.clone(),
            Self::Group { id, members } if members.is_empty() => format!("#{id}"),
            Self::Group { id, members } => format!("#{id}/{}", members.join(",")),
        }
    }

    pub(super) fn of_key(key: &str) -> Self {
        let Some(group) = key.strip_prefix('#') else {
            return Self::Member(key.to_string());
        };
        let (id, members) = group.split_once('/').unwrap_or((group, ""));
        let members = members.split(',').filter(|member| !member.is_empty());
        Self::Group {
            id: id.to_string(),
            members: members.map(str::to_string).collect(),
        }
    }

    /// The group it is in.
    pub(super) fn group(&self) -> Option<&str> {
        match self {
            Self::Group { id, .. } => Some(id),
            Self::Member(_) => None,
        }
    }

    /// Whether both are said in one place.
    pub(super) fn is_beside(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Member(one), Self::Member(other)) => one == other,
            (Self::Group { id: one, .. }, Self::Group { id: other, .. }) => one == other,
            _ => false,
        }
    }
}

/// A message, and what was said before it.
#[derive(Debug, Clone, Default)]
pub(super) struct Asked<'a> {
    /// Only the words that the person typed.
    pub typed: &'a str,
    /// When it was written.
    pub at: i64,
    /// Whom the message was about that this one answers.
    pub answers: Option<To>,
    /// Whom the person wrote to last, and when.
    pub last: Option<(To, i64)>,
    /// Who has written since then.
    pub since: Vec<To>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Whom {
    One(To),
    /// The person has to pick one of these.
    Ask(Vec<Choice>),
    /// Nobody gets it.
    None(Nobody),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choice {
    pub words: String,
    pub to: To,
}

/// Why nobody gets a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Nobody {
    /// The group with this name keeps to itself.
    KeepsToItself(String),
    /// This one is not on the crew any more. The name, when it is still known.
    Left(Option<String>),
    /// The group was deleted or archived.
    GroupIsGone,
    /// Nobody is in the group with this name.
    EmptyGroup(String),
    /// Nobody is on the crew.
    NoCrew,
}

/// For whom `asked` is.
pub(super) fn whom(asked: &Asked<'_>, crew: &CrewState) -> Whom {
    if let Some(to) = &asked.answers {
        return in_place(to.clone(), crew);
    }
    if let Some(named) = named(asked.typed, crew) {
        return named;
    }
    match crew.members.as_slice() {
        [] => return Whom::None(Nobody::NoCrew),
        [only] => return Whom::One(To::Member(only.id.clone())),
        _ => {}
    }
    if let Some((last, at)) = &asked.last {
        let goes_on = *at <= asked.at && asked.at - at < GOES_ON_FOR_MS;
        let nobody_else = asked.since.iter().all(|who| who.is_beside(last));
        if goes_on && nobody_else {
            if let one @ Whom::One(_) = in_place(last.clone(), crew) {
                return one;
            }
        }
    }
    Whom::Ask(choices(crew.members.iter(), crew, |member| {
        To::Member(member.id.clone())
    }))
}

/// Whether `typed` is a name and nothing more, as the answer to the question for
/// whom something is.
pub(super) fn is_only_a_name(typed: &str, crew: &CrewState) -> bool {
    let named = find(
        typed,
        crew.members.iter().map(|member| member.name.as_str()),
    );
    let groups = crew.groups.iter().filter(|group| !group.archived);
    let group = find(typed, groups.map(|group| group.name.as_str()));
    let rest = named.into_iter().chain(group).map(|found| found.rest);
    rest.min_by_key(|rest| rest.len())
        .is_some_and(|rest| !rest.contains(char::is_alphanumeric))
}

/// Why nobody can get what is for `to` any more, if so.
pub(super) fn is_gone(to: &To, crew: &CrewState) -> Option<Nobody> {
    match to {
        To::Member(id) => is_let_go(id, crew),
        To::Group { id, members } => {
            let Some(group) = crew.group(id).filter(|group| !group.archived) else {
                return Some(Nobody::GroupIsGone);
            };
            if group.keeps_to_itself {
                return Some(Nobody::KeepsToItself(group.name.clone()));
            }
            let left = members.iter().find(|id| !group.members.contains(id))?;
            Some(Nobody::Left(name_of(left, crew)))
        }
    }
}

fn is_let_go(id: &str, crew: &CrewState) -> Option<Nobody> {
    match crew.member(id) {
        Some(_) => None,
        None => Some(Nobody::Left(name_of(id, crew))),
    }
}

/// The name of `id`, also of somebody who was let go.
pub(super) fn name_of(id: &str, crew: &CrewState) -> Option<String> {
    if let Some(member) = crew.member(id) {
        return Some(member.name.clone());
    }
    let mut chats = crew.retained_chats.iter().rev();
    chats.find_map(|chat| chat.name.clone().filter(|_| chat.member_id == id))
}

/// `to`, or why it does not work any more.
fn in_place(to: To, crew: &CrewState) -> Whom {
    if let Some(nobody) = is_gone(&to, crew) {
        return Whom::None(nobody);
    }
    let group = match &to {
        // Its lead may be another one by now, or nobody.
        To::Group { id, members } if members.is_empty() => crew.group(id),
        _ => None,
    };
    match group {
        Some(group) => for_group(group, crew),
        None => Whom::One(to),
    }
}

/// Rule 2. `None` when it begins with no name.
fn named(typed: &str, crew: &CrewState) -> Option<Whom> {
    let member = find(
        typed,
        crew.members.iter().map(|member| member.name.as_str()),
    );
    let groups: Vec<&CrewGroup> = crew.groups.iter().filter(|group| !group.archived).collect();
    let group = find(typed, groups.iter().map(|group| group.name.as_str()));
    // "Shop team" goes before "Shop", whoever of them is a group.
    let is_shorter = |one: &Found<'_>, other: &Option<Found<'_>>| {
        other
            .as_ref()
            .is_some_and(|other| one.rest.len() > other.rest.len())
    };
    let member = member.filter(|member| !is_shorter(member, &group));
    let group = group.filter(|group| !is_shorter(group, &member));
    let Some(member) = member else {
        let Some(group) = group else {
            return left(typed, crew);
        };
        return Some(match group.at.as_slice() {
            [at] => in_group(groups[*at], group.rest, crew),
            at => among_groups(at.iter().map(|at| groups[*at])),
        });
    };
    // A group of the same name that keeps to itself is not told of.
    let mut choices: Vec<Choice> = {
        let same = member.at.iter().map(|at| &crew.members[*at]);
        choices(same, crew, |member| To::Member(member.id.clone()))
    };
    let open = group.iter().flat_map(|group| &group.at);
    let open = open
        .map(|at| groups[*at])
        .filter(|group| !group.keeps_to_itself);
    choices.extend(open.map(group_choice));
    Some(one_of(choices))
}

/// The groups of one name that are left when those that keep to themselves are
/// not told of.
fn among_groups<'a>(groups: impl Iterator<Item = &'a CrewGroup> + Clone) -> Whom {
    let open: Vec<Choice> = groups
        .clone()
        .filter(|group| !group.keeps_to_itself)
        .map(group_choice)
        .collect();
    match (open.is_empty(), groups.last()) {
        (true, Some(group)) => Whom::None(Nobody::KeepsToItself(group.name.clone())),
        _ => one_of(open),
    }
}

fn group_choice(group: &CrewGroup) -> Choice {
    Choice {
        words: format!("{} (group)", group.name),
        to: To::Group {
            id: group.id.clone(),
            members: Vec::new(),
        },
    }
}

fn one_of(mut choices: Vec<Choice>) -> Whom {
    if choices.len() == 1 {
        return Whom::One(choices.remove(0).to);
    }
    choices.truncate(words::MAX_NAMES);
    Whom::Ask(choices)
}

/// A message to `group`, whose name `rest` stands behind: for those named next,
/// else for its lead.
fn in_group(group: &CrewGroup, rest: &str, crew: &CrewState) -> Whom {
    if group.keeps_to_itself {
        return Whom::None(Nobody::KeepsToItself(group.name.clone()));
    }
    let members: Vec<&CrewMember> = members_of(group, crew).collect();
    let mut asked: Vec<String> = Vec::new();
    let mut rest = after_and(rest);
    while let Some(found) = find(rest, members.iter().map(|member| member.name.as_str())) {
        let [at] = found.at.as_slice() else {
            let same = found.at.iter().map(|at| members[*at]);
            return one_of(choices(same, crew, |member| in_it(group, member)));
        };
        let id = &members[*at].id;
        if !asked.contains(id) {
            asked.push(id.clone());
        }
        rest = after_and(found.rest);
    }
    if asked.is_empty() {
        return for_group(group, crew);
    }
    asked.truncate(crate::crew::rooms::model::MAX_MENTIONS);
    Whom::One(To::Group {
        id: group.id.clone(),
        members: asked,
    })
}

/// A message to `group` that names nobody.
fn for_group(group: &CrewGroup, crew: &CrewState) -> Whom {
    let has_lead = |lead: &String| group.members.contains(lead) && crew.member(lead).is_some();
    if group.lead.as_ref().is_some_and(has_lead) {
        return Whom::One(To::Group {
            id: group.id.clone(),
            members: Vec::new(),
        });
    }
    let choices = choices(members_of(group, crew), crew, |member| in_it(group, member));
    if choices.is_empty() {
        return Whom::None(Nobody::EmptyGroup(group.name.clone()));
    }
    one_of(choices)
}

fn members_of<'a>(
    group: &'a CrewGroup,
    crew: &'a CrewState,
) -> impl Iterator<Item = &'a CrewMember> {
    group.members.iter().filter_map(|id| crew.member(id))
}

fn in_it(group: &CrewGroup, member: &CrewMember) -> To {
    To::Group {
        id: group.id.clone(),
        members: vec![member.id.clone()],
    }
}

/// Somebody who was let go and whose name nobody has now.
fn left(typed: &str, crew: &CrewState) -> Option<Whom> {
    let names = crew.retained_chats.iter().map(|chat| chat.name.as_deref());
    let names: Vec<&str> = names.map(Option::unwrap_or_default).collect();
    let found = find(typed, names.iter().copied())?;
    let name = found.at.first().map(|at| names[*at].to_string());
    Some(Whom::None(Nobody::Left(name)))
}

/// The first of `members`, as many as are asked about, each with its title when
/// another one on the crew has the same name.
fn choices<'a>(
    members: impl Iterator<Item = &'a CrewMember>,
    crew: &CrewState,
    to: impl Fn(&CrewMember) -> To,
) -> Vec<Choice> {
    let words = |member: &CrewMember| {
        let same = |other: &&CrewMember| is_same_name(&other.name, &member.name);
        let title = member.title.trim();
        if crew.members.iter().filter(same).count() > 1 && !title.is_empty() {
            format!("{} ({title})", member.name)
        } else {
            member.name.clone()
        }
    };
    let choices = members.map(|member| Choice {
        words: words(member),
        to: to(member),
    });
    choices.take(words::MAX_NAMES).collect()
}

fn is_same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

/// Names that a text begins with.
struct Found<'a> {
    /// Which ones: several when they are the same.
    at: Vec<usize>,
    /// What stands behind the name.
    rest: &'a str,
}

/// The longest of `names` that `text` begins with.
fn find<'a, 'n>(text: &'a str, names: impl Iterator<Item = &'n str>) -> Option<Found<'a>> {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '@');
    let mut found: Option<Found<'a>> = None;
    for (at, name) in names.enumerate() {
        let Some(rest) = after_name(text, name) else {
            continue;
        };
        match &mut found {
            Some(found) if found.rest.len() == rest.len() => found.at.push(at),
            Some(found) if found.rest.len() < rest.len() => {}
            _ => found = Some(Found { at: vec![at], rest }),
        }
    }
    found
}

/// What stands behind `name`, when `text` begins with it as a word of its own:
/// "Mia's order" and "Mia-Rose" do not begin with "Mia".
pub(super) fn after_name<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut wanted = name.trim().chars().flat_map(char::to_lowercase).peekable();
    wanted.peek()?;
    let mut rest = text.chars();
    while wanted.peek().is_some() {
        for letter in rest.next()?.to_lowercase() {
            if wanted.next() != Some(letter) {
                return None;
            }
        }
    }
    let rest = rest.as_str();
    let mut behind = rest.chars();
    let goes_on = match behind.next() {
        Some('\'' | '’' | '-' | '_') => behind.next().is_some_and(char::is_alphanumeric),
        Some(c) => c.is_alphanumeric(),
        None => false,
    };
    (!goes_on).then_some(rest)
}

/// What stands behind the comma, or the "and", after a name.
fn after_and(rest: &str) -> &str {
    let is_between = |c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '&' | '+');
    let rest = rest.trim_start_matches(is_between);
    after_name(rest, "and").map_or(rest, |rest| rest.trim_start_matches(is_between))
}

#[cfg(test)]
#[path = "routing_tests.rs"]
mod tests;
