//! A member's first day: the prompt that makes a new hire speak first, the marker the chat shows
//! in its place, who counts as new, and what Today offers to ask for.

use serde_json::Value;

use crate::chat_activity::ChatActivity;
use crate::crew::{CrewMemberView, State};

/// How long after the hire a member still counts as new.
pub const NEW_FOR_MS: u64 = 24 * 60 * 60 * 1000;

/// How many ideas Today offers under "Or try".
pub const IDEAS: usize = 3;

const MARKER: &str = "Hired · ";

/// A member hired without a title still needs a name for the job.
fn role_name(title: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() { "Teammate".to_owned() } else { title }
}

/// What the chat records in place of [`first_prompt`].
#[must_use]
pub fn marker(title: &str) -> String {
    format!("{MARKER}{}", role_name(title))
}

/// The title in a message that is exactly the hire marker.
#[must_use]
pub fn hired_marker(text: &str) -> Option<&str> {
    let title = text.trim().strip_prefix(MARKER)?.trim();
    (!title.is_empty() && !title.contains('\n')).then_some(title)
}

/// The first message a new member gets. The chat never shows it.
#[must_use]
pub fn first_prompt(title: &str) -> String {
    format!(
        "You were just hired. Your role is {}. This is your first message to the person who hired you.\n\n\
         Greet them in one short line. Then ask exactly one question, the one whose answer lets you start. \
         If you have a tool for asking the user a question, use it for that question. \
         Do nothing else yet.\n\n\
         After they answer, do one small sample of your work and show it. \
         Then propose better wording for your job from what you learned. \
         If something you do should repeat, offer at most one routine.\n\n\
         Reply in the user's language. If they have not written yet, use the language your role is written in. \
         Take no action outside this chat until the user asks for it.",
        role_name(title)
    )
}

/// Hired less than a day ago, and no turn of theirs has ended yet.
#[must_use]
pub fn is_new(member: &CrewMemberView, activity: &ChatActivity, now_ms: u64) -> bool {
    let Some(hired) = member.rest.get("createdAt").and_then(Value::as_u64) else {
        return false;
    };
    let answered = member
        .chat_id
        .as_deref()
        .and_then(|chat| activity.get(chat))
        .is_some_and(|record| record.turn_end.is_some());
    now_ms.saturating_sub(hired) < NEW_FOR_MS && !answered
}

/// Nobody has spoken to them yet: no chat, or a new hire's chat where nothing has started.
#[must_use]
pub fn unspoken(member: &CrewMemberView, activity: &ChatActivity, now_ms: u64) -> bool {
    let Some(chat) = member.chat_id.as_deref() else {
        return true;
    };
    is_new(member, activity, now_ms) && !activity.get(chat).is_some_and(|record| record.busy || record.needs_you)
}

/// Whether these words came from an idea, so another idea may take their place.
#[must_use]
pub fn is_idea(words: &str) -> bool {
    JOB_IDEAS.iter().any(|(_, idea)| idea.words == words)
}

/// Every member is new, so Today reads as the crew's first day.
#[must_use]
pub fn first_day(crew: &State, activity: &ChatActivity, now_ms: u64) -> bool {
    !crew.members.is_empty() && crew.members.iter().all(|m| is_new(m, activity, now_ms))
}

/// Who gets what is typed on Today: the chief of staff, else the member last used here.
#[must_use]
pub fn today_target(crew: &State) -> Option<&CrewMemberView> {
    crew.members
        .iter()
        .find(|m| m.job.to_lowercase().contains("chief of staff"))
        .or_else(|| crew.ask_target())
}

/// Something to ask for on the first day, with the icon that goes beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idea {
    pub icon: &'static str,
    pub words: &'static str,
}

/// Job words, then the idea they bring. The first match wins.
const JOB_IDEAS: [(&[&str], Idea); 9] = [
    (&["inbox", "email"], Idea { icon: "Inbox", words: "Sort this week's email" }),
    (&["bookkeep", "invoice", "finance"], Idea { icon: "Banknote", words: "Who hasn't paid yet?" }),
    (&["instagram", "social", "writer"], Idea { icon: "Camera", words: "A post for this week" }),
    (&["schedul", "calendar"], Idea { icon: "Calendar", words: "What is on my calendar this week?" }),
    (&["order", "stock"], Idea { icon: "FileText", words: "Which orders are late?" }),
    (&["website", "shop"], Idea { icon: "Globe", words: "Check the site for old prices" }),
    (&["design"], Idea { icon: "Palette", words: "A banner for our next promo" }),
    (&["research"], Idea { icon: "Search", words: "Compare three suppliers" }),
    (&["customer", "support"], Idea { icon: "MessageSquare", words: "What do customers ask most?" }),
];

/// Up to [`IDEAS`] ideas, each with the member whose job it came from, the target's own first.
#[must_use]
pub fn ideas(crew: &State) -> Vec<(Idea, &CrewMemberView)> {
    let target = today_target(crew);
    let rest = crew.members.iter().filter(|m| target.is_none_or(|t| t.id != m.id));
    ideas_of(target.into_iter().chain(rest))
}

/// Up to [`IDEAS`] ideas from the jobs of these members, in their order.
#[must_use]
pub fn ideas_of<'a>(members: impl IntoIterator<Item = &'a CrewMemberView>) -> Vec<(Idea, &'a CrewMemberView)> {
    let mut out: Vec<(Idea, &CrewMemberView)> = Vec::new();
    for member in members {
        let job = member.job.to_lowercase();
        let idea = JOB_IDEAS.iter().find(|(words, _)| words.iter().any(|w| job.contains(w)));
        if let Some((_, idea)) = idea
            && !out.iter().any(|(taken, _)| taken == idea)
        {
            out.push((*idea, member));
        }
    }
    out.truncate(IDEAS);
    out
}

#[cfg(test)]
#[path = "crew_intro_tests.rs"]
mod tests;
