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

/// "Shop team, 3 new since Tuesday". `group` is what the group is called now.
#[must_use]
pub fn place_words(place: &PromptKnowsPlace, group: Option<&str>, since: &str) -> String {
    let whose = match (&place.group_id, &place.name) {
        (Some(_), name) => group.or(name.as_deref()).unwrap_or("a group").to_owned(),
        (None, Some(teammate)) => format!("what {teammate} asked"),
        (None, None) => "own ideas".to_owned(),
    };
    format!("{whose}, {} new since {since}", place.count)
}

/// "Raka looked in their chat with you and Ads team". None for a turn that looked nowhere else.
#[must_use]
pub fn looked_words(turn: &Turn, group: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut places: Vec<String> = turn
        .looked_in
        .iter()
        .map(|place| match place {
            CrewPlace::Personal => "their chat with you".to_owned(),
            CrewPlace::Group { id } => group(id).unwrap_or_else(|| "a group that is gone".to_owned()),
            CrewPlace::Teammates => "what teammates asked".to_owned(),
            CrewPlace::Initiative => "their own ideas".to_owned(),
        })
        .collect();
    // Two groups that are gone read as one.
    places.dedup();
    let names: Vec<&str> = places.iter().map(String::as_str).collect();
    (!names.is_empty()).then(|| format!("{} looked in {}", turn.member_name, name_list(&names)))
}

#[cfg(test)]
#[path = "crew_knows_tests.rs"]
mod tests;
