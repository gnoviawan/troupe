//! What clients read of the crew.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::asking::AsksView;
use super::home::CrewHomes;
use super::model::{CrewState, MemberId};

/// What `crew_list`, every change reply and the `crew` watch carry: the
/// record plus each member's ROLE.md text by member id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewView {
    #[serde(flatten)]
    pub state: CrewState,
    pub roles: BTreeMap<String, String>,
    /// How much "Ask me first" asks, by member and by agent.
    pub asks: AsksView,
    /// Members whose ROLE.md is longer than the read cap; their `roles`
    /// entry is the start of the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated_roles: Vec<String>,
    /// The record is kept as found: every change is refused.
    pub read_only: bool,
    /// Why the record is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_reason: Option<String>,
    /// The members' own chats that are long now. `view_value` says it of the chat.
    #[serde(skip)]
    pub(super) long: BTreeSet<String>,
}

pub(super) fn build_view(
    state: &CrewState,
    homes: &CrewHomes,
    read_only: &Option<String>,
    asks: AsksView,
) -> CrewView {
    let mut roles = BTreeMap::new();
    let mut truncated_roles = Vec::new();
    for member in &state.members {
        let Ok(id) = MemberId::parse(&member.id) else {
            continue;
        };
        let role = homes.read_role(&id);
        if role.truncated {
            truncated_roles.push(member.id.clone());
        }
        roles.insert(member.id.clone(), role.text);
    }
    CrewView {
        state: state.clone(),
        roles,
        asks,
        truncated_roles,
        read_only: read_only.is_some(),
        read_only_reason: read_only.clone(),
        long: BTreeSet::new(),
    }
}
