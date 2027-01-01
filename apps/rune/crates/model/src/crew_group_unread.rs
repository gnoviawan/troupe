//! What of a group nobody has read yet. The host keeps one mark for each group and all devices: a
//! point in the order of what changes there. It also says of each turn from which point on there is
//! something of it to read.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::crew_rooms::{Item, Reading, Room, Turn};

/// How far one group was read, as the host has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupRead {
    /// Everything up to here was read.
    pub read: i64,
    /// The newest thing a member said, or that a turn failed. 0 when there is none.
    pub said: i64,
}

impl GroupRead {
    #[must_use]
    pub fn is_unread(self) -> bool {
        self.said > self.read
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    group_id: String,
    read_rev: Option<i64>,
    #[serde(default)]
    said_rev: i64,
}

/// The groups in a `groups` frame and how far each was read. None where the host does not say it.
#[must_use]
pub fn read_marks(value: &Value) -> BTreeMap<String, Option<GroupRead>> {
    let rows = value.get("groups").and_then(Value::as_array);
    let rows = rows.into_iter().flatten().filter_map(|row| Row::deserialize(row).ok());
    rows.map(|row| (row.group_id, row.read_rev.map(|read| GroupRead { read, said: row.said_rev }))).collect()
}

/// The newest point of what is here to read. The list of groups can be a moment behind.
#[must_use]
pub fn said_upto(room: &Room, mark: GroupRead) -> i64 {
    room.turns().filter_map(|turn| turn.said_rev).fold(mark.said, i64::max)
}

/// When the person last wrote in the group. They have read what was there then. What a routine posts
/// there they did not write.
#[must_use]
pub fn wrote_upto(room: &Room) -> i64 {
    let written = room.messages().into_iter().filter(|message| message.routine.is_none());
    written.map(|message| message.rev).max().unwrap_or(0)
}

/// What was new when somebody looked. What comes later is not in it, so the line above it stays
/// where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewPart {
    after: i64,
    upto: i64,
}

impl NewPart {
    #[must_use]
    pub fn of(room: &Room, mark: GroupRead) -> Option<Self> {
        let (after, upto) = (mark.read.max(wrote_upto(room)), said_upto(room, mark));
        (upto > after).then_some(Self { after, upto })
    }

    /// Nobody has written since it came.
    #[must_use]
    pub fn is_unanswered(self, room: &Room) -> bool {
        wrote_upto(room) <= self.upto
    }

    fn has(self, turn: &Turn) -> bool {
        turn.said_rev.is_some_and(|said| said > self.after && said <= self.upto)
    }

    /// The first item of the transcript that is new. A row in a plan or a chain counts when nothing
    /// that stands by itself is new. The routine that asked for the first of them is new with it. None
    /// when nothing of it shows.
    #[must_use]
    pub fn begins(self, reading: &Reading<'_>) -> Option<usize> {
        let stands = |item: &Item<'_>| matches!(item, Item::Turn(turn) if self.has(turn));
        let holds = |item: &Item<'_>| match item {
            Item::Turn(turn) => reading.asked(&turn.id).any(|turn| self.has(turn)),
            Item::Chain { turns, .. } => turns.iter().any(|turn| self.has(turn)),
            Item::Message(_) | Item::Deciding(_) | Item::Stopped(_) => false,
        };
        let first = reading.items.iter().position(stands).or_else(|| reading.items.iter().position(holds))?;
        let asks = |at: &usize| matches!(&reading.items[*at], Item::Message(message) if message.routine.is_some() && message.rev > self.after);
        Some(first.checked_sub(1).filter(asks).unwrap_or(first))
    }
}

#[cfg(test)]
#[path = "crew_group_unread_tests.rs"]
mod tests;
