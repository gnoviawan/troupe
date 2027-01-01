//! The member a turn is for: as it was hired when the turn was made, and as the
//! crew has it now.

use crate::crew::rooms::model::{RoomError, Target, Turn};
use crate::crew::{CrewError, CrewMember, CrewState};

/// The member `turn` was made for, unless that hire was let go.
pub(super) fn hired<'a>(crew: &'a CrewState, turn: &Turn) -> Option<&'a CrewMember> {
    crew.member(&turn.member_id)
        .filter(|member| hire(member) == turn.hire)
}

/// The member `turn` was made for, or why it can no longer take it.
pub(super) fn seat<'a>(crew: &'a CrewState, turn: &Turn) -> Result<&'a CrewMember, &'static str> {
    let member = hired(crew, turn).ok_or("member_gone")?;
    if let Some(id) = &turn.group_id {
        let group = crew.group(id).ok_or("group_deleted")?;
        if !group.members.contains(&member.id) {
            return Err("not_in_group");
        }
    }
    Ok(member)
}

pub(super) fn hire(member: &CrewMember) -> i64 {
    i64::try_from(member.created_at).unwrap_or(i64::MAX)
}

pub(super) fn target(crew: &CrewState, id: &str) -> Result<Target, RoomError> {
    let member = crew
        .member(id)
        .ok_or_else(|| CrewError::UnknownMember(id.to_string()))?;
    Ok(Target {
        member_id: member.id.clone(),
        name: member.name.clone(),
        hire: hire(member),
    })
}
