//! The web client's chat route, `#/c/<sessionId>` (`ChatRoute.tsx`, `lib/router-navigate.ts`):
//! a chat's address that survives a reload and moves with the browser's Back and Forward.
//! Only the path counts, as in route matching: `#/c/<id>?…` is still that chat's route. The
//! session id is percent-encoded in the hash, so an id holding `?`, `#`, `/` or `%` reads back
//! whole.

use crate::code_route::CrewAt;

/// The path part of a URL hash: `#/c/a?x#y` reads `/c/a`.
#[must_use]
pub fn hash_path(hash: &str) -> &str {
    let rest = hash.strip_prefix('#').unwrap_or(hash);
    rest.split(['?', '#']).next().unwrap_or_default()
}

fn kept(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~:@!$&'()*+,;=".contains(&b)
}

pub(crate) fn encode(id: &str) -> String {
    id.bytes().map(|b| if kept(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub(crate) fn decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(hi), Some(lo)) = (bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

/// The session a hash's chat route names (`/^\/c\/(.+)$/`), or None.
#[must_use]
pub fn session_of(hash: &str) -> Option<String> {
    hash_path(hash).strip_prefix("/c/").filter(|id| !id.is_empty()).map(decode)
}

/// The hash route of `session_id`.
#[must_use]
pub fn chat_hash(session_id: &str) -> String {
    format!("#/c/{}", encode(session_id))
}

/// One URL change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// A new history entry.
    Push(String),
    /// The current entry, changed in place.
    Replace(String),
    /// The browser's own Back, to the newest entry before this one that is at this address.
    Back(String),
}

impl Write {
    /// The address the URL has after this change.
    #[must_use]
    pub fn hash(&self) -> &str {
        let (Write::Push(hash) | Write::Replace(hash) | Write::Back(hash)) = self;
        hash
    }
}

/// `navigateToChatSession`: the chat's route on the URL, unless it is there already. With
/// `replace_if_on`, the entry of that chat's route changes in place (a placeholder or a switched
/// chat must not leave a dead entry for Back).
#[must_use]
pub fn navigate(current: &str, session_id: &str, replace_if_on: Option<&str>) -> Option<Write> {
    let on = session_of(current);
    if on.as_deref() == Some(session_id) {
        return None;
    }
    let hash = chat_hash(session_id);
    Some(match replace_if_on {
        Some(from) if on.as_deref() == Some(from) => Write::Replace(hash),
        _ => Write::Push(hash),
    })
}

/// `clearChatRoute`: leave a chat route, or one of Crew in Code, for the workspace root. With `session_id`,
/// only when the URL still names that chat.
#[must_use]
pub fn clear(current: &str, session_id: Option<&str>) -> Option<Write> {
    if session_id.is_none() && CrewAt::of(current).is_some() {
        return Some(Write::Push("#/".into()));
    }
    let on = session_of(current)?;
    (session_id.is_none_or(|id| id == on)).then(|| Write::Push("#/".into()))
}

#[cfg(test)]
#[path = "chat_route_tests.rs"]
mod tests;
