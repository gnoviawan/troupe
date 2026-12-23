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
//!
//! Admission decides from the in-memory index and binds the turn to the
//! member's hire; only the ROLE.md read touches the disk, on a blocking
//! thread, and its text is used only when the chat is still on that hire
//! after the read.

use std::collections::HashMap;
use std::sync::Arc;

use super::model::{CrewState, MemberId};
use super::store::{now_ms, CrewStore};
use crate::web::prompt_turn::TurnOrigin;

/// A member chat as a turn needs it, by chat id. Rebuilt from the record
/// each time the record is stored, so a turn looks one chat up instead of
/// scanning the members.
#[derive(Debug, Default)]
pub(super) struct ChatIndex {
    members: HashMap<String, IndexedMember>,
    /// Let-go members' chats: the member and its parked folder name.
    retained: HashMap<String, (MemberId, Option<String>)>,
    paused_until: Option<u64>,
}

#[derive(Debug, Clone)]
struct IndexedMember {
    id: MemberId,
    /// The member's `createdAt`: which hire of `id` owns the chat.
    hire: u64,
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
                        hire: member.created_at,
                        paused: member.paused,
                    },
                ))
            })
            .collect();
        let retained = state
            .retained_chats
            .iter()
            .filter_map(|kept| {
                let id = MemberId::parse(&kept.member_id).ok()?;
                Some((kept.chat_id.clone(), (id, kept.home.clone())))
            })
            .collect();
        Self {
            members,
            retained,
            paused_until: state.paused_until,
        }
    }

    /// The member whose home chat `chat` is.
    pub(super) fn member(&self, chat: &str) -> Option<MemberId> {
        self.members.get(chat).map(|member| member.id.clone())
    }

    /// The member whose home chat `chat` is, and its hire.
    pub(super) fn member_hire(&self, chat: &str) -> Option<(MemberId, u64)> {
        self.members
            .get(chat)
            .map(|member| (member.id.clone(), member.hire))
    }

    /// The let-go member whose chat `chat` was, and its parked folder name.
    pub(super) fn retained(&self, chat: &str) -> Option<(MemberId, Option<String>)> {
        self.retained.get(chat).cloned()
    }
}

/// A turn admitted on a member's home chat: the member whose role it
/// carries, bound to the hire that owned the chat when it was admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedTurn {
    pub chat: String,
    pub member: MemberId,
    pub hire: u64,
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

/// Escape every Troupe tag opener in text the member or agent controls,
/// whatever its case, so it cannot close or imitate the hidden envelopes.
pub(crate) fn escape_troupe_tags(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut escaped = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &lower[at..];
        let next = match (rest.find("<troupe-"), rest.find("</troupe-")) {
            (Some(open), Some(close)) => open.min(close),
            (Some(open), None) => open,
            (None, Some(close)) => close,
            (None, None) => break,
        };
        escaped.push_str(&text[at..at + next]);
        escaped.push_str("&lt;");
        at += next + 1;
    }
    escaped.push_str(&text[at..]);
    escaped
}

/// The newest end of `text` under `cap` bytes, cut only at a character
/// boundary, and whether anything was dropped.
fn tail_within_cap(text: &str, cap: usize) -> (&str, bool) {
    if text.len() <= cap {
        return (text, false);
    }
    let mut start = text.len() - cap;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    (&text[start..], true)
}

/// The hidden block that carries `role` on a turn of `member`'s chat.
#[must_use]
pub fn role_envelope(member: &MemberId, role: &str) -> String {
    let safe = escape_troupe_tags(role);
    format!(
        "<troupe-role member=\"{member}\">\nYou are this Troupe crew member. This is your role, \
         from ROLE.md in your home folder. Follow it on this turn. The user does not see this \
         block.\nAlways ask before paying, refunding or making payment links; messaging more than 10 people at once; deleting email, chats or files; posting publicly in a new place; or using an app you were not given.\n{safe}\n</troupe-role>"
    )
}

impl CrewStore {
    /// The member whose home chat is `chat`.
    #[must_use]
    pub fn member_of_chat(&self, chat: &str) -> Option<MemberId> {
        self.chat_index().member(chat)
    }

    /// Admit a turn on `chat`. `Ok(None)`: the chat is no member's, or the
    /// chat is not a member's, so the turn goes as sent. `Ok(Some)`: the
    /// role and memory blocks the turn carries, read fresh from ROLE.md on a blocking
    /// thread. `Err`: a host turn while the member or the crew is paused.
    pub async fn admit_turn(
        self: &Arc<Self>,
        chat: &str,
        origin: TurnOrigin,
    ) -> Result<Option<String>, PausedTurn> {
        let Some(admitted) = self.admit_turn_at(chat, origin, now_ms())? else {
            return Ok(None);
        };
        let store = Arc::clone(self);
        match tokio::task::spawn_blocking(move || store.role_block(&admitted)).await {
            Ok(role) => Ok(role),
            Err(error) => {
                log::warn!("[crew] the role read of a member turn did not finish: {error}");
                Ok(None)
            }
        }
    }

    /// The admission decision of [`Self::admit_turn`] at `now` (epoch ms),
    /// with no disk read: the member and hire whose role the turn carries.
    pub fn admit_turn_at(
        &self,
        chat: &str,
        origin: TurnOrigin,
        now: u64,
    ) -> Result<Option<AdmittedTurn>, PausedTurn> {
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
        Ok(Some(AdmittedTurn {
            chat: chat.to_string(),
            member: member.id,
            hire: member.hire,
        }))
    }

    /// The role block for an admitted turn, or `None` when its ROLE.md is
    /// blank or unreadable, or the chat left the hire it was admitted on
    /// (the member was let go) before the read finished. Hires only move
    /// forward, so a chat still on the same hire after the read was on it
    /// for the whole read: the text is that hire's, never a later one's.
    /// Blocking.
    #[must_use]
    pub fn role_block(&self, admitted: &AdmittedTurn) -> Option<String> {
        if self.homes().removable_home(&admitted.member).is_err() {
            log::warn!("[crew] refused turn context for an unsafe member home");
            return None;
        }
        let role = self.homes().read_role(&admitted.member);
        let memory = self.homes().read_memory(&admitted.member).unwrap_or_else(|_| {
            log::warn!("[crew] memory could not be read for an admitted turn");
            super::home::RoleText::default()
        });
        let still_on_hire = self
            .chat_index()
            .member_hire(&admitted.chat)
            .is_some_and(|(id, hire)| id == admitted.member && hire == admitted.hire);
        if !still_on_hire {
            log::info!(
                "[crew] {} left its hire while a turn was admitted; the turn carries no role",
                admitted.member
            );
            return None;
        }
        let mut blocks = Vec::new();
        if !role.text.trim().is_empty() {
            blocks.push(role_envelope(&admitted.member, &role.text));
        }
        // Even an empty memory carries the instructions for saving its first note.
        {
            let escaped = escape_troupe_tags(&memory.text);
            let (safe, escaped_truncated) =
                tail_within_cap(&escaped, super::memory::MAX_MEMORY_BYTES);
            let warning = if memory.truncated || escaped_truncated {
                "Memory is truncated: only the newest notes that fit are shown. MEMORY.md is too \
                 large to send in full; ask the user to prune it before relying on older notes.\n"
            } else {
                ""
            };
            blocks.push(format!(
                "<troupe-memory>\nThese are notes you saved earlier in MEMORY.md in your home folder. \
                 To remember something new, append one line there as: \
                 - <text> <!-- crew-note:<unique-id> added:<unix secs> -->. \
                 Notes save immediately; never store secrets.\n{warning}{safe}\n</troupe-memory>"
            ));
        }
        Some(blocks.join("\n"))
    }
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod turns_tests;
