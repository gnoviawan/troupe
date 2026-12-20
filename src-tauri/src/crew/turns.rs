//! What a turn on a member's home chat carries and when it is refused.
//!
//! Every turn of a member chat, sent by a person or started by the host,
//! carries the member's ROLE.md as a hidden `<troupe-role>` block: the
//! agent reads it, the transcript never shows it. ROLE.md is read when the
//! turn is sent, so an edit applies on the next turn. A member that was let
//! go has left the record, so its chat gets no role.
//!
//! While the member is paused, or the whole crew is paused until a time
//! still ahead, the host starts no turn on the chat; a person still can.

use std::collections::HashMap;

use super::model::{CrewState, MemberId};
use super::store::{now_ms, CrewStore};
use crate::web::prompt_turn::TurnOrigin;

/// A member chat as a turn needs it, by chat id. Rebuilt from the record
/// each time the record is stored, so a turn looks one chat up instead of
/// scanning the members.
#[derive(Debug, Default)]
pub(super) struct ChatIndex {
    members: HashMap<String, IndexedMember>,
    paused_until: Option<u64>,
}

#[derive(Debug, Clone)]
struct IndexedMember {
    id: MemberId,
    paused: bool,
}

impl ChatIndex {
    pub(super) fn of(state: &CrewState) -> Self {
        let members = state
            .members
            .iter()
            .filter_map(|member| {
                let chat = member.chat_id.clone()?;
                let id = MemberId::parse(&member.id).ok()?;
                Some((
                    chat,
                    IndexedMember {
                        id,
                        paused: member.paused,
                    },
                ))
            })
            .collect();
        Self {
            members,
            paused_until: state.paused_until,
        }
    }
}

/// Why the host may not start a turn on a member's chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PausedTurn {
    /// The member is paused.
    Member { member: String },
    /// The whole crew is paused until `until` (epoch ms).
    Crew { member: String, until: u64 },
}

impl PausedTurn {
    /// The error code a refused host turn carries.
    pub const CODE: &'static str = "CREW_PAUSED";
}

impl std::fmt::Display for PausedTurn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Member { member } => write!(f, "crew member {member} is paused"),
            Self::Crew { member, until } => write!(
                f,
                "the crew is paused until {until} (epoch ms), so crew member {member} takes no \
                 messages from Troupe"
            ),
        }
    }
}

impl std::error::Error for PausedTurn {}

/// The hidden block that carries `role` on a turn of `member`'s chat.
#[must_use]
pub fn role_envelope(member: &MemberId, role: &str) -> String {
    let safe = role.replace("</troupe-role>", "<\\/troupe-role>");
    format!(
        "<troupe-role member=\"{member}\">\nYou are this Troupe crew member. This is your role, \
         from ROLE.md in your home folder. Follow it on this turn. The user does not see this \
         block.\n{safe}\n</troupe-role>"
    )
}

impl CrewStore {
    /// The member whose home chat is `chat`.
    #[must_use]
    pub fn member_of_chat(&self, chat: &str) -> Option<MemberId> {
        self.chat_index()
            .members
            .get(chat)
            .map(|member| member.id.clone())
    }

    /// Admit a turn on `chat`. `Ok(None)`: the chat is no member's, or the
    /// member's ROLE.md is blank, so the turn goes as sent. `Ok(Some)`: the
    /// role block the turn carries. `Err`: a host turn while the member or
    /// the crew is paused.
    pub fn admit_turn(&self, chat: &str, origin: TurnOrigin) -> Result<Option<String>, PausedTurn> {
        self.admit_turn_at(chat, origin, now_ms())
    }

    /// [`Self::admit_turn`] at `now` (epoch ms).
    pub fn admit_turn_at(
        &self,
        chat: &str,
        origin: TurnOrigin,
        now: u64,
    ) -> Result<Option<String>, PausedTurn> {
        let (member, paused_until) = {
            let index = self.chat_index();
            let Some(member) = index.members.get(chat).cloned() else {
                return Ok(None);
            };
            (member, index.paused_until)
        };
        if origin == TurnOrigin::Host {
            if member.paused {
                log::info!(
                    "[crew] a host turn to paused member {} was refused",
                    member.id
                );
                return Err(PausedTurn::Member {
                    member: member.id.to_string(),
                });
            }
            if let Some(until) = paused_until.filter(|until| *until > now) {
                log::info!(
                    "[crew] a host turn to member {} was refused: the crew is paused",
                    member.id
                );
                return Err(PausedTurn::Crew {
                    member: member.id.to_string(),
                    until,
                });
            }
        }
        let role = self.homes().read_role(&member.id);
        if role.text.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(role_envelope(&member.id, &role.text)))
    }
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod turns_tests;
