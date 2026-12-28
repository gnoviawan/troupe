//! What a teammate knows of their own work elsewhere: what the host told them with a message in
//! their own chat, and where a turn in a group looked.

use serde_json::Value;
use troupe_protocol::ws::{CrewPlace, PromptKnows, PromptKnowsPlace};

use crate::acp::types::{ChatMessage, Object};
use crate::crew_room_words::name_list;
use crate::crew_rooms::Turn;

/// Where a message keeps it.
const KEY: &str = "knows";

pub(crate) fn keep(rest: &mut Object, knows: Option<Value>) {
    if let Some(knows) = knows.filter(Value::is_object) {
        rest.insert(KEY.to_owned(), knows);
    }
}

/// The news a message brought to the teammate. None when they were told nothing, or only what goes
/// on now.
#[must_use]
pub fn news(message: &ChatMessage) -> Option<PromptKnows> {
    let knows: PromptKnows = serde_json::from_value(message.rest.get(KEY)?.clone()).ok()?;
    (!knows.places.is_empty()).then_some(knows)
}

/// What a place is called: a group, "what Nina asked", or "Bima's own ideas". `teammate` is who was
/// told, and `group` what the group is called now.
#[must_use]
pub fn place_name(place: &PromptKnowsPlace, teammate: &str, group: Option<&str>) -> String {
    match (&place.group_id, &place.name) {
        (Some(_), name) => group.or(name.as_deref()).unwrap_or("a group").to_owned(),
        (None, Some(asker)) => format!("what {asker} asked"),
        (None, None) => format!("{teammate}'s own ideas"),
    }
}

/// "Raka looked in Raka's chat with you and Ads team". None for a turn that looked nowhere else.
#[must_use]
pub fn looked_words(turn: &Turn, group: impl Fn(&str) -> Option<String>) -> Option<String> {
    let who = &turn.member_name;
    let mut places: Vec<String> = turn
        .looked_in
        .iter()
        .map(|place| match place {
            CrewPlace::Personal => format!("{who}'s chat with you"),
            CrewPlace::Group { id } => group(id).unwrap_or_else(|| "a group that is gone".to_owned()),
            CrewPlace::Teammates => "what teammates asked".to_owned(),
            CrewPlace::Initiative => format!("{who}'s own ideas"),
        })
        .collect();
    // Two groups that are gone read as one.
    places.dedup();
    let names: Vec<&str> = places.iter().map(String::as_str).collect();
    (!names.is_empty()).then(|| format!("{who} looked in {}", name_list(&names)))
}

/// The lines the host wraps what a teammate was told in.
const TOLD: [&str; 2] = ["<troupe-elsewhere>", "</troupe-elsewhere>"];

/// The talk in what a teammate was told: a line for each piece of work, without the sentences and
/// the turn numbers that are for the AI. All of it when the host wrote it in another way.
#[must_use]
pub fn told(text: &str) -> String {
    let inner = text.strip_prefix(TOLD[0]).and_then(|rest| rest.strip_suffix(TOLD[1]));
    let talk = inner.unwrap_or_default().lines().filter(|line| line.starts_with("- ")).map(without_turn);
    let talk = talk.collect::<Vec<_>>().join("\n");
    if talk.is_empty() { text.to_owned() } else { talk }
}

fn without_turn(line: &str) -> &str {
    let is_number = |of: &str| !of.is_empty() && of.bytes().all(|byte| byte.is_ascii_digit());
    match line.strip_suffix(']').and_then(|line| line.rsplit_once(" [turn ")) {
        Some((talk, turn)) if is_number(turn) => talk,
        _ => line,
    }
}

#[cfg(test)]
#[path = "crew_knows_tests.rs"]
mod tests;
