//! What a teammate did outside the talk with the person, in one line: what others asked of them and
//! the ideas they began by themselves. That work has chats of its own (`crew_places`); the
//! teammate's own chat only says that it is there.

use crate::crew_initiative::{CrewIdea, IdeaState};
use crate::crew_rooms::{Cause, Turn, TurnState};

/// How many days back work is still news, today included.
const DAYS: i64 = 7;

/// What happened in one chat on the last day that something did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Did {
    /// Each asker once, who asked last first.
    askers: Vec<String>,
    asked: usize,
    ideas: usize,
    /// When the last of it began.
    pub at: i64,
}

impl Did {
    /// What `chat` has of these turns and ideas. `day` numbers the day a moment is in: 0 for today,
    /// -1 for the day before. None when a week or more went by without any.
    #[must_use]
    pub fn in_chat<'a>(
        chat: &str,
        turns: impl Iterator<Item = &'a Turn>,
        ideas: impl Iterator<Item = &'a CrewIdea>,
        day: impl Fn(i64) -> i64,
    ) -> Option<Self> {
        let mut turns: Vec<&Turn> = turns.filter(|turn| turn.chat_id.as_deref() == Some(chat)).collect();
        // The newer try speaks for both.
        let tries: Vec<&str> = turns.iter().copied().filter_map(|turn| turn.retry_of.as_deref()).collect();
        turns.retain(|turn| {
            turn.cause == Cause::Handoff && turn.state != TurnState::Refused && !tries.contains(&turn.id.as_str())
        });
        turns.sort_by_key(|turn| std::cmp::Reverse((turn.created_at, turn.seq)));
        let ideas: Vec<i64> = ideas
            .filter(|idea| idea.by_member && idea.chat_id.as_deref() == Some(chat))
            .filter(|idea| matches!(idea.state, IdeaState::Starting | IdeaState::Started))
            .map(|idea| idea.answered_at.unwrap_or(idea.created_at))
            .collect();
        let at = turns.iter().map(|turn| turn.created_at).chain(ideas.iter().copied()).max()?;
        let last = day(at);
        if last <= -DAYS {
            return None;
        }
        turns.retain(|turn| day(turn.created_at) == last);
        let mut askers: Vec<String> = Vec::new();
        for turn in &turns {
            let name = turn.from_member_name.as_deref().map(str::trim).filter(|name| !name.is_empty());
            let name = name.unwrap_or("Someone");
            if !askers.iter().any(|known| known == name) {
                askers.push(name.to_owned());
            }
        }
        let ideas = ideas.into_iter().filter(|at| day(*at) == last).count();
        Some(Self { askers, asked: turns.len(), ideas, at })
    }

    /// "Nina asked for 2 things today", "1 idea of Bima's". `name` is the teammate's own, and `day`
    /// says when it was; without it that was today.
    #[must_use]
    pub fn words(&self, name: &str, day: Option<&str>) -> String {
        let count = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let asked = (self.asked > 0).then(|| {
            let who = match self.askers.as_slice() {
                [one] => one.clone(),
                [one, other] => format!("{one} and {other}"),
                more => format!("{} teammates", more.len()),
            };
            format!("{who} asked for {} {}", count(self.asked, "thing"), day.unwrap_or("today"))
        });
        let began = (self.ideas > 0).then(|| {
            let ideas = format!("{} of {name}'s", count(self.ideas, "idea"));
            match day {
                Some(day) => format!("{ideas} {day}"),
                None => ideas,
            }
        });
        let did: Vec<String> = asked.into_iter().chain(began).collect();
        did.join(" and ")
    }
}

#[cfg(test)]
#[path = "crew_apart_tests.rs"]
mod tests;
