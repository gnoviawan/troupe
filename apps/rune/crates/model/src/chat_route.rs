//! The web client's chat route, `#/c/<sessionId>` (`ChatRoute.tsx`, `lib/router-navigate.ts`):
//! a chat's address that survives a reload and moves with the browser's Back and Forward.
//! Only the path counts, as in route matching: `#/c/<id>?…` is still that chat's route.

/// The path part of a URL hash: `#/c/a?x#y` reads `/c/a`.
#[must_use]
pub fn hash_path(hash: &str) -> &str {
    let rest = hash.strip_prefix('#').unwrap_or(hash);
    rest.split(['?', '#']).next().unwrap_or_default()
}

/// The session a hash's chat route names (`/^\/c\/(.+)$/`), or None.
#[must_use]
pub fn session_of(hash: &str) -> Option<&str> {
    hash_path(hash).strip_prefix("/c/").filter(|id| !id.is_empty())
}

/// The hash route of `session_id`.
#[must_use]
pub fn chat_hash(session_id: &str) -> String {
    format!("#/c/{session_id}")
}

/// What the URL should do for the chat on screen (`navigateToChatSession`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Nothing: the URL already names that chat, or nothing changed.
    Stay,
    /// A new history entry for this hash.
    Push(String),
    /// Leave the chat route for the workspace root (`clearChatRoute`).
    Root,
}

/// The URL step when the chat on screen goes from `was` to `now` while the URL hash is
/// `current`. A chat that comes on screen gets its route; a chat leaving the screen for a tab
/// that is not a chat keeps the route, as React's `setActiveTab` only navigates for chat tabs.
#[must_use]
pub fn step(current: &str, was: Option<&str>, now: Option<&str>) -> Nav {
    match now {
        Some(id) if was != Some(id) && session_of(current) != Some(id) => Nav::Push(chat_hash(id)),
        _ => Nav::Stay,
    }
}

/// The URL step when the project on screen changes (`setActiveProject`'s `clearChatRoute`):
/// a chat route of the project left behind goes to the workspace root.
#[must_use]
pub fn project_left(current: &str) -> Nav {
    if session_of(current).is_some() { Nav::Root } else { Nav::Stay }
}

#[cfg(test)]
#[path = "chat_route_tests.rs"]
mod tests;
