//! Hand-offs across the whole crew, as `crew_handoffs` lists them: what a turn handed to others,
//! limits that were reached, hand-offs that failed, and the requests that are done.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::crew_room_words as words;
use crate::crew_rooms::{Cause, Turn, TurnState};

/// The most hand-offs and limits the host lists at once.
pub const LISTED: usize = 100;

/// The rows of a `crew_handoffs` reply, newest first. One in another shape is left out.
#[must_use]
pub fn parse(value: &Value) -> Vec<Turn> {
    let rows = value.get("turns").and_then(Value::as_array);
    rows.into_iter().flatten().filter_map(|row| Turn::deserialize(row).ok()).collect()
}

/// Whether a `crew_handoffs` reply has every hand-off it was asked for.
#[must_use]
pub fn whole(value: &Value) -> bool {
    value.get("turns").and_then(Value::as_array).is_some_and(|rows| rows.len() < LISTED)
}

/// `handoffsRev` of a `groups` frame: another number once a hand-off was stored or changed. None
/// from a host that has no hand-offs.
#[must_use]
pub fn rev(value: &Value) -> Option<i64> {
    value.get("handoffsRev").and_then(Value::as_i64)
}

/// Whether the host may have left out hand-offs made at `since` or later: it listed as many as it
/// can, and none is older.
#[must_use]
pub fn cut(turns: &[Turn], since: i64) -> bool {
    turns.len() >= LISTED && turns.iter().all(|turn| turn.created_at >= since)
}

/// The turns someone tried again: the newer one speaks for each.
fn retried(turns: &[Turn]) -> BTreeSet<&str> {
    turns.iter().filter_map(|turn| turn.retry_of.as_deref()).collect()
}

/// The hand-offs that went to somebody, oldest first.
fn made(turns: &[Turn]) -> Vec<&Turn> {
    let retried = retried(turns);
    let mut out: Vec<&Turn> = turns
        .iter()
        .filter(|t| t.cause == Cause::Handoff && t.state != TurnState::Refused && !retried.contains(t.id.as_str()))
        .collect();
    out.sort_by_key(|t| (t.created_at, t.seq));
    out
}

/// "Nina handed 3 jobs to Bima, Raka and Mia".
fn handed_words(turns: &[&Turn]) -> String {
    let asker = turns.first().and_then(|turn| turn.from_member_name.as_deref()).unwrap_or("Someone");
    let jobs = if turns.len() == 1 { "1 job".to_owned() } else { format!("{} jobs", turns.len()) };
    let mut names: Vec<&str> = Vec::new();
    for turn in turns {
        if !names.contains(&turn.member_name.as_str()) {
            names.push(&turn.member_name);
        }
    }
    format!("{asker} handed {jobs} to {}", words::name_list(&names))
}

/// What one turn handed to others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handed<'a> {
    /// At least one, in the order it asked.
    pub turns: Vec<&'a Turn>,
    /// The group's name, while the group exists.
    pub group: Option<&'a str>,
}

impl<'a> Handed<'a> {
    #[must_use]
    pub fn first(&self) -> &'a Turn {
        self.turns[0]
    }

    #[must_use]
    pub fn title(&self) -> String {
        handed_words(&self.turns)
    }

    /// "Shop team · Weekend promo".
    #[must_use]
    pub fn about(&self) -> String {
        placed(self.group, &words::title(self.first()))
    }
}

/// A request that reached its hand-off limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capped<'a> {
    /// The turn of the member who tells the user.
    pub turn: &'a Turn,
    pub group: Option<&'a str>,
    /// How many hand-offs it took. None when the host may have left some out.
    after: Option<usize>,
}

impl Capped<'_> {
    /// "Nina stopped the back and forth in Shop team after 3 jobs".
    #[must_use]
    pub fn title(&self) -> String {
        let place = self.group.map(|group| format!(" in {group}")).unwrap_or_default();
        let after = match self.after {
            None => String::new(),
            Some(1) => " after 1 job".to_owned(),
            Some(after) => format!(" after {after} jobs"),
        };
        format!("{} stopped the back and forth{place}{after}", self.turn.member_name)
    }
}

/// "Shop team · " in front of `about`, when it is in a group.
#[must_use]
pub fn placed(group: Option<&str>, about: &str) -> String {
    group.map_or_else(|| about.to_owned(), |group| format!("{group} · {about}"))
}

/// What a hand-off that failed reads as: "“Weekend promo” didn't finish".
#[must_use]
pub fn failed_words(turn: &Turn) -> String {
    let end = if turn.started_at.is_some() { "finish" } else { "start" };
    format!("“{}” didn't {end}", words::title(turn))
}

/// The listed hand-offs, as Activity shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HandOffs<'a> {
    pub handed: Vec<Handed<'a>>,
    pub capped: Vec<Capped<'a>>,
    pub failed: Vec<&'a Turn>,
}

impl<'a> HandOffs<'a> {
    /// `name` gives the name of a group that still exists.
    pub fn of(turns: &'a [Turn], name: impl Fn(&str) -> Option<&'a str>) -> Self {
        let group = |turn: &Turn| turn.group_id.as_deref().and_then(&name);
        let made = made(turns);
        // One turn asked for all of these. A host that does not say which stands for itself.
        let mut asked: BTreeMap<&str, Vec<&'a Turn>> = BTreeMap::new();
        for turn in &made {
            asked.entry(turn.from_turn_id.as_deref().unwrap_or(&turn.id)).or_default().push(*turn);
        }
        let capped = turns.iter().filter(|turn| turn.cause == Cause::Cap).map(|turn| {
            // Counted as the host counts them: a hand-off somebody tried again is one.
            let before = |t: &&Turn| {
                t.cause == Cause::Handoff
                    && t.state != TurnState::Refused
                    && t.retry_of.is_none()
                    && t.request_id == turn.request_id
                    && t.seq < turn.seq
            };
            let before: Vec<&Turn> = turns.iter().filter(before).collect();
            let whole = turns.len() < LISTED || before.iter().any(|t| t.hop == 1);
            Capped { turn, group: group(turn), after: Some(before.len()).filter(|count| whole && *count > 0) }
        });
        Self {
            handed: asked.into_values().map(|turns| Handed { group: group(turns[0]), turns }).collect(),
            capped: capped.collect(),
            failed: made.iter().filter(|turn| turn.state == TurnState::Failed).copied().collect(),
        }
    }
}

/// A request whose hand-offs are all done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished<'a> {
    turns: Vec<&'a Turn>,
    pub at: i64,
}

impl<'a> Finished<'a> {
    /// The key of the row: the first hand-off's id.
    #[must_use]
    pub fn id(&self) -> &'a str {
        &self.turns[0].id
    }

    /// Whose face stands by it: one hand-off is the work of who did it, several are the work of
    /// who handed them out.
    #[must_use]
    pub fn member(&self) -> &'a str {
        match self.turns.as_slice() {
            [one] => &one.member_id,
            turns => turns[0].from_member_id.as_deref().unwrap_or(&turns[0].member_id),
        }
    }

    #[must_use]
    pub fn group_id(&self) -> Option<&'a str> {
        self.turns[0].group_id.as_deref()
    }

    /// "Weekend promo", or "Nina handed 3 jobs to Bima, Raka and Mia".
    #[must_use]
    pub fn title(&self) -> String {
        match self.turns.as_slice() {
            [one] => words::title(one),
            turns => {
                // Who began it stands for the whole request, also for what others handed on.
                let lead = turns[0].from_member_id.as_ref();
                let own: Vec<&Turn> = turns.iter().filter(|t| t.from_member_id.as_ref() == lead).copied().collect();
                handed_words(&own)
            }
        }
    }
}

/// The requests that ended at `since` or later with every hand-off done, newest first. `listed`
/// says that a chat's turn has its own row already, such as a routine's run.
#[must_use]
pub fn finished(turns: &[Turn], since: i64, listed: impl Fn(&str) -> bool) -> Vec<Finished<'_>> {
    let mut requests: BTreeMap<&str, Vec<&Turn>> = BTreeMap::new();
    for turn in made(turns) {
        let request = if turn.request_id.is_empty() { &turn.id } else { &turn.request_id };
        requests.entry(request).or_default().push(turn);
    }
    let mut out: Vec<Finished<'_>> = requests
        .into_values()
        .filter(|turns| turns.iter().all(|t| t.state == TurnState::Done))
        .filter(|turns| !turns.iter().any(|t| t.from_chat_turn_id.as_deref().is_some_and(&listed)))
        .filter_map(|turns| {
            let at = turns.iter().filter_map(|t| t.finished_at).max()?;
            (at >= since).then_some(Finished { turns, at })
        })
        .collect();
    out.sort_by_key(|done| std::cmp::Reverse(done.at));
    out
}

/// What the turns of one member's own chat handed to others: by the chat's turn id, in the order
/// they asked. What the host turned down is among them.
#[must_use]
pub fn by_chat_turn<'a>(turns: impl Iterator<Item = &'a Turn>, member: &str) -> BTreeMap<&'a str, Vec<&'a Turn>> {
    let turns: Vec<&Turn> = turns.collect();
    let retried: BTreeSet<&str> = turns.iter().filter_map(|turn| turn.retry_of.as_deref()).collect();
    let mut out: BTreeMap<&str, Vec<&Turn>> = BTreeMap::new();
    for turn in turns {
        if turn.cause != Cause::Handoff || turn.from_member_id.as_deref() != Some(member) || retried.contains(turn.id.as_str()) {
            continue;
        }
        if let Some(from) = turn.from_chat_turn_id.as_deref() {
            out.entry(from).or_default().push(turn);
        }
    }
    for turns in out.values_mut() {
        turns.sort_by_key(|t| t.seq);
    }
    out
}

#[cfg(test)]
#[path = "crew_handoffs_tests.rs"]
mod tests;
