//! What an answer to a permission came to.

use crate::crew::requests::Unseen;

/// Outcome of a successful [`super::PermissionRendezvous::try_respond`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespondOutcome {
    /// The ticket was unresolved; this response won and was forwarded to the
    /// agent. The browser should show success.
    Resolved,
}

/// Why a [`super::PermissionRendezvous::try_respond`] call was rejected. Each variant
/// maps to a stable WS `err.code` (see [`RespondError::wire_code`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespondError {
    /// No outstanding ticket for this `request_id` (never seen, resolved and
    /// aged out of the tombstones, or not yet promoted from the session
    /// queue). Wire `err.code: "stale"`.
    NotFound,
    /// The ticket was already resolved — by another client (first-wins) or by
    /// a lifecycle release — and is still in the bounded tombstone memory.
    /// Wire `err.code: "already_resolved"`.
    AlreadyResolved,
    /// The *same* client already responded to this ticket (double-respond).
    /// Wire `err.code: "duplicate"`.
    Duplicate,
    /// The `option_id` was not among the ticket's original immutable `options`
    /// (TOCTOU defense — an attacker can't approve an option that wasn't in the
    /// original request). Wire `err.code: "permission_denied"`.
    InvalidOption,
    /// A yes to a crew request from somebody who did not see what it lets out.
    /// It still waits. Wire: [`Unseen::code`].
    Unseen(Unseen),
}

impl RespondError {
    /// The stable snake_case WS `err.code` for this rejection (mirrors the
    /// `WsErrorCode` set in [`crate::web::ws`]).
    #[must_use]
    pub const fn wire_code(self) -> &'static str {
        match self {
            Self::NotFound => "stale",
            Self::AlreadyResolved => "already_resolved",
            Self::Duplicate => "duplicate",
            Self::InvalidOption => "permission_denied",
            Self::Unseen(why) => why.code(),
        }
    }
}
