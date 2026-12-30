//! What the host writes in a member's own chat to start a turn: a routine's run, a message in a
//! group, a hand-off and its answers, an idea the person started. The message's id says who wrote it, never its text: a
//! person can type "From Nina" too.

use crate::acp::older_band::{SpliceOrigin, splice_origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Routine,
    Group,
    /// "From Nina · Shop team", "Replies · Raka, Bima", and what else the crew's own turns say.
    HandOff,
    /// An idea the person started. Its words can be the person's own by then.
    Idea,
    /// The chat went on by itself after a limit: on another account, or once the limit reset.
    Notice,
    /// News from the member's sub-agents.
    SubAgents,
}

impl Kind {
    /// The kind in a word. None where the post's own line says it.
    #[must_use]
    pub fn word(self) -> Option<&'static str> {
        match self {
            Kind::Routine => Some("Routine"),
            Kind::Group => Some("Group"),
            Kind::Idea => Some("Idea"),
            Kind::HandOff | Kind::Notice | Kind::SubAgents => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Post<'a> {
    pub kind: Kind,
    /// The routine or the group, or a hand-off's first line.
    pub name: &'a str,
    /// What is under it.
    pub body: &'a str,
}

/// What a hand-off's post says: who asked, or what came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandOff<'a> {
    /// Another member handed them work.
    From { name: &'a str, group: Option<&'a str> },
    /// The answers to what they handed off.
    Replies { count: usize, group: Option<&'a str> },
    /// The hand-off limit was reached.
    Limit { count: usize, group: Option<&'a str> },
    /// The person let them hand off again.
    More { count: usize, group: Option<&'a str> },
}

impl<'a> HandOff<'a> {
    #[must_use]
    pub fn group(&self) -> Option<&'a str> {
        match *self {
            HandOff::From { group, .. }
            | HandOff::Replies { group, .. }
            | HandOff::Limit { group, .. }
            | HandOff::More { group, .. } => group,
        }
    }

    /// The row in the chat of the member called `me`: "Nina got 3 replies".
    #[must_use]
    pub fn words(&self, me: &str) -> String {
        let many = |count: usize, one: &str, more: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {more}") };
        match *self {
            HandOff::From { name, .. } => format!("From {name}"),
            HandOff::Replies { count, .. } => format!("{me} got {}", many(count, "reply", "replies")),
            HandOff::Limit { count: 1, .. } => "They asked each other once and stopped".to_owned(),
            HandOff::Limit { count, .. } => format!("They asked each other {count} times and stopped"),
            HandOff::More { count, .. } => format!("You let them try {}", many(count, "more time", "more times")),
        }
    }
}

/// The number in a line that is exactly `start`, a number, then one of `ends`.
fn counted(line: &str, start: &str, ends: [&str; 2]) -> Option<usize> {
    let rest = line.strip_prefix(start)?;
    ends.iter().find_map(|end| rest.strip_suffix(end)?.parse().ok())
}

/// What came with a routine that an app or a page started: how many items, and what each is called,
/// as far as it has a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    pub count: usize,
    pub titles: Vec<String>,
    /// It is what changed on a page.
    pub page: bool,
}

impl Arrived {
    /// "With 1 new item", and of a page "With 1 change".
    #[must_use]
    pub fn words(&self) -> String {
        let what = if self.page { "change" } else { "new item" };
        format!("With {} {what}{}", self.count, if self.count == 1 { "" } else { "s" })
    }
}

/// What changed on a page: "Rp 890.000, under Rp 900.000", or the line that is there now.
fn change_title(item: &serde_json::Value) -> Option<String> {
    let of = |key: &str| {
        let words = match item.get(key)? {
            serde_json::Value::Array(lines) => lines.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join(" "),
            words => words.as_str()?.trim().to_owned(),
        };
        (!words.is_empty()).then_some(words)
    };
    if let Some(price) = of("price") {
        return Some(of("limit").map_or(price.clone(), |limit| format!("{price}, {limit}")));
    }
    of("now").or_else(|| of("was").map(|was| format!("Gone: {was}")))
}

/// The name of an item from an app. Its shape is the app's own, so this looks for the usual fields.
fn item_title(item: &serde_json::Value) -> Option<String> {
    let of = |key: &str| item.get(key).and_then(serde_json::Value::as_str).map(str::trim).filter(|words| !words.is_empty());
    let words = item.as_str().map(str::trim).filter(|words| !words.is_empty());
    let words = words.or_else(|| ["title", "subject", "name", "summary", "text", "message"].into_iter().find_map(of))?;
    words.lines().next().map(str::to_owned)
}

impl<'a> Post<'a> {
    /// A routine's instructions as a person wrote them, without what the host put after them for the
    /// member, and what that says came in.
    #[must_use]
    pub fn task(&self) -> (&'a str, Option<Arrived>) {
        let mut said = self.body.rmatch_indices("What arrived (").map(|(at, _)| at).filter(|_| self.kind == Kind::Routine);
        // At the start of its own paragraph, and with the block the host always adds. The words can
        // stand in what arrived too.
        let host = said.find(|at| *at == 0 || self.body[..*at].ends_with("\n\n"));
        let arrived = host.and_then(|at| {
            let rest = &self.body[at + "What arrived (".len()..];
            let (count, said) = rest.split_once(')')?;
            let (count, page) = (count.parse().ok()?, said.starts_with(". Troupe looked at "));
            let block = rest.split_once("```json\n")?.1.split_once("\n```")?.0;
            let items: Vec<serde_json::Value> = serde_json::from_str(block).unwrap_or_default();
            let title = if page { change_title } else { item_title };
            Some((at, Arrived { count, titles: items.iter().filter_map(title).collect(), page }))
        });
        match arrived {
            Some((at, arrived)) => (self.body[..at].trim_end(), Some(arrived)),
            None => (self.body, None),
        }
    }

    /// What the post says about hand-offs. None for one that says nothing about them, and for a
    /// line a newer host words otherwise. `is_group` knows the groups: a limit nobody had answered
    /// before names either a group or who was asked.
    #[must_use]
    pub fn hand_off(&self, is_group: impl Fn(&str) -> bool) -> Option<HandOff<'a>> {
        let more = |line| counted(line, "The user lets you try ", [" more hand-off.", " more hand-offs."]);
        match self.kind {
            Kind::Group => more(self.body).map(|count| HandOff::More { count, group: Some(self.name) }),
            Kind::HandOff => {
                if let Some(who) = self.name.strip_prefix("From ") {
                    let (name, group) = who.split_once(" · ").map_or((who, None), |(name, group)| (name, Some(group)));
                    return Some(HandOff::From { name, group });
                }
                let Some(place) = self.name.strip_prefix("Replies · ") else {
                    return more(self.name).map(|count| HandOff::More { count, group: None });
                };
                let answered: Vec<&str> = self.body.lines().filter_map(|line| line.strip_prefix("- ")).collect();
                // Outside a group the line names who answered, and so does each answer.
                let mut names: Vec<&str> = Vec::new();
                for name in answered.iter().filter_map(|line| line.split_once(": ")).map(|(name, _)| name) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                let in_group = if names.is_empty() { is_group(place) } else { names.join(", ") != place };
                let group = in_group.then_some(place);
                let first = self.body.lines().next().unwrap_or_default();
                Some(match counted(first, "They stopped after ", [" hand-off.", " hand-offs."]) {
                    Some(count) => HandOff::Limit { count, group },
                    None => HandOff::Replies { count: answered.len(), group },
                })
            }
            _ => None,
        }
    }
}

/// The chat's own id of the turn that the message with this id began.
#[must_use]
pub fn turn_id(id: &str) -> Option<String> {
    let origin = splice_origin(id);
    own_id(id, origin.as_ref()).strip_prefix("turn:").map(str::to_owned)
}

/// Whether the host wrote the message with this id. An edited approval and a sentence for a new
/// routine go through the host too, but they are the person's own words.
#[must_use]
pub fn by_host(id: &str) -> bool {
    let origin = splice_origin(id);
    let id = own_id(id, origin.as_ref());
    let of = |host: &str, person: &str| id.starts_with(host) && !id.starts_with(person);
    // `idea-<ideaId>`, and `idea-<ideaId>-<n>` after n starts that were stopped.
    of("turn:crew-", "turn:crew-edit-") || of("turn:routine-", "turn:routine-ask-") || id.starts_with("turn:idea-")
}

/// Whether it asks a member to look again at what is strange in a request. The person pressed for
/// it, and the words are the host's: sent again as typed they would make that thing known.
fn is_check(id: &str) -> bool {
    id.strip_prefix("turn:crew-edit-").is_some_and(|request| request.contains('~'))
}

/// Whether it asks a member to tidy up the notes. The host sent it with what holds for that, which a
/// message with the same words has not: the person presses the button in Memory again.
fn is_tidying(id: &str) -> bool {
    id.starts_with("turn:notes-tidy-")
}

/// The id a message had when it was written: an agent switch puts a prefix on it.
fn own_id<'a>(id: &'a str, origin: Option<&'a SpliceOrigin>) -> &'a str {
    origin.map_or(id, |origin| &origin.original_id)
}

/// The id a message had when it was written, also when an earlier chat stands before this one.
#[must_use]
pub fn written_as(id: &str) -> String {
    let origin = splice_origin(id);
    own_id(id, origin.as_ref()).to_owned()
}

fn is_notice(id: &str) -> bool {
    ["turn:claude-limit-", "turn:codex-limit-", "turn:antigravity-limit-"].iter().any(|start| id.starts_with(start))
}

/// Whether the message with this id must not go again as the person's own words: the host's post, a
/// check, what asks to tidy up, and in a member's chat also its notice after a limit. An ordinary chat keeps Retry and ArrowUp
/// on the notice, which only asks the agent to go on.
#[must_use]
pub fn not_typed(id: &str, member_chat: bool) -> bool {
    let origin = splice_origin(id);
    let own = own_id(id, origin.as_ref());
    by_host(id) || is_check(own) || is_tidying(own) || member_chat && is_notice(own)
}

/// The host's own word that the chat went on after a limit, which can be in any chat.
#[must_use]
pub fn notice<'a>(id: &str, text: &'a str) -> Option<Post<'a>> {
    let origin = splice_origin(id);
    if !is_notice(own_id(id, origin.as_ref())) {
        return None;
    }
    // "Troupe moved this chat from Claude account Work to Home because Work reached its limit."
    let text = text.trim();
    let (name, body) = text.split_once(" because ").map_or((text, ""), |(name, _)| (name, text));
    (!name.is_empty()).then_some(Post { kind: Kind::Notice, name, body })
}

/// The host's post in the message `id` with this text. None for a person's.
#[must_use]
pub fn read<'a>(id: &str, text: &'a str) -> Option<Post<'a>> {
    if !by_host(id) {
        return None;
    }
    if let Some((name, body)) = crate::crew_routines::chat_marker(text) {
        return Some(Post { kind: Kind::Routine, name, body });
    }
    if let Some((name, body)) = crate::crew_rooms::chat_marker(text) {
        return Some(Post { kind: Kind::Group, name, body });
    }
    if let Some((name, body)) = crate::crew_initiative::chat_marker(text) {
        return Some(Post { kind: Kind::Idea, name, body });
    }
    let (name, body) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
    (!name.is_empty()).then_some(Post { kind: Kind::HandOff, name: name.trim(), body: body.trim() })
}

#[cfg(test)]
#[path = "crew_posts_tests.rs"]
mod tests;
