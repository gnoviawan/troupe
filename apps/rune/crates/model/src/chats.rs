//! The host's persisted chats as the rail and the phone drawer list them: the
//! `list_persisted_sessions` reply, newest first, read again on every
//! `chat_history` watch frame.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;

use crate::acp::{ChainNode, fold_nodes};

/// One persisted chat (`PersistedSessionSummary`, the fields the lists show).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub session_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    /// A chat nobody has prompted yet comes with `"title": null`, which reads as
    /// `UNTITLED_HOST_TITLE` (`fromPersistedSessionSummary`).
    #[serde(default = "untitled", deserialize_with = "null_as_untitled")]
    pub title: String,
    /// Epoch milliseconds.
    #[serde(default)]
    pub last_activity_at: f64,
    /// The folder the chat's agent runs in.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Epoch milliseconds.
    #[serde(default)]
    pub created_at: f64,
    /// `quick` for a quick chat.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub discovered: bool,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    /// The parent chat whose agent started this one, when it is a sub-agent chat.
    #[serde(default)]
    pub started_by: Option<String>,
    /// The session this one continues after an in-chat agent switch.
    #[serde(default)]
    pub continued_from: Option<String>,
    /// Where the title came from (`titleSource`); `local_alias` is the user's own title.
    #[serde(default)]
    pub title_source: Option<String>,
    /// The older sessions of a switched conversation this row stands for, oldest first
    /// ([`fold_chains`]); empty on a listed row.
    #[serde(skip)]
    pub absorbed: Vec<String>,
}

/// The project id the host files quick and older chats under (`UNASSIGNED_PROJECT_ID`).
pub const UNASSIGNED_PROJECT: &str = "__unassigned__";

/// The title a listed chat reads with before anyone names it (`UNTITLED_HOST_TITLE`).
pub const UNTITLED_HOST_TITLE: &str = "Untitled Chat";

fn untitled() -> String {
    UNTITLED_HOST_TITLE.to_owned()
}

fn null_as_untitled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(|title| title.unwrap_or_else(untitled))
}

impl Chat {
    /// A quick chat is one the host stamped `kind: "quick"` (`quickSessions`). The host
    /// files it under the `__unassigned__` project sentinel, so the project id does not
    /// decide it; a legacy unassigned chat with no `kind` is not a quick chat.
    #[must_use]
    pub fn is_quick(&self) -> bool {
        self.kind.as_deref() == Some("quick")
    }

    /// A crew member's home chat (`kind: "crew"`). It opens like a quick chat and belongs to
    /// Crew, so no chat list, search or palette shows it.
    #[must_use]
    pub fn is_crew(&self) -> bool {
        self.kind.as_deref() == Some("crew")
    }

    /// The user chose this title (`titleSource: local_alias`), so it is never a placeholder.
    #[must_use]
    pub fn is_local_alias(&self) -> bool {
        self.title_source.as_deref() == Some("local_alias")
    }

    /// The chat's project; the host's unassigned sentinel (a quick or older chat) and an empty
    /// id name none (`chatProjectId`).
    #[must_use]
    pub fn project(&self) -> Option<&str> {
        self.project_id.as_deref().filter(|p| !p.is_empty() && *p != UNASSIGNED_PROJECT)
    }

    /// The title someone or the agent gave this chat: None while it is empty or still the
    /// untitled placeholder, so a caller can fall back to the agent's name.
    #[must_use]
    pub fn named_title(&self) -> Option<&str> {
        let title = crate::js_trim(&self.title);
        (!title.is_empty() && title != UNTITLED_HOST_TITLE).then_some(self.title.as_str())
    }

    /// Whether this row is the chat `session_id`: its own session or one it absorbed
    /// (`isOpenChatCard`).
    #[must_use]
    pub fn shows(&self, session_id: &str) -> bool {
        self.session_id == session_id || self.absorbed.iter().any(|id| id == session_id)
    }

    /// The title a row shows; an untitled chat (blank by `String.trim`) reads "New chat".
    #[must_use]
    pub fn label(&self) -> &str {
        if crate::js_trim(&self.title).is_empty() {
            "New chat"
        } else {
            &self.title
        }
    }
}

/// The chats this client knows, newest first.
#[derive(Clone, Debug)]
pub struct Chats {
    list: Vec<Chat>,
    pub is_loaded: bool,
    /// See [`Chats::set_local`]; also in `list`.
    local: Vec<Chat>,
    /// Moves on every write to `list` and never comes back to an old value, so equal
    /// revisions mean the same list.
    rev: u64,
}

fn newest_first(list: &mut [Chat]) {
    list.sort_by(|a, b| b.last_activity_at.total_cmp(&a.last_activity_at).then_with(|| a.session_id.cmp(&b.session_id)));
}

fn next_rev() -> u64 {
    static REV: AtomicU64 = AtomicU64::new(1);
    REV.fetch_add(1, Ordering::Relaxed)
}

impl Default for Chats {
    fn default() -> Self {
        Self { list: Vec::new(), local: Vec::new(), is_loaded: false, rev: next_rev() }
    }
}

impl PartialEq for Chats {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list && self.is_loaded == other.is_loaded
    }
}

impl Chats {
    /// Replaces the list with a reply, ordered newest first (ties by id, so a
    /// reload paints the same order). The host lists a crew chat with no project, so that an
    /// older client files it nowhere; here it gets back the sentinel its session has.
    pub fn replace(&mut self, mut list: Vec<Chat>) {
        for chat in list.iter_mut().filter(|c| c.is_crew() && c.project().is_none()) {
            chat.project_id = Some(UNASSIGNED_PROJECT.to_owned());
        }
        list.extend(self.local.iter().cloned());
        newest_first(&mut list);
        // A reply equal to the list keeps the revision, so the rail's cache stamp holds.
        if self.list != list {
            self.list = list;
            self.rev = next_rev();
        }
        self.is_loaded = true;
    }

    /// The chats only this client has: launches that failed, which the host never listed. They
    /// stay in the list whatever it answers, until they are no longer given here.
    pub fn set_local(&mut self, local: Vec<Chat>) {
        if self.local == local {
            return;
        }
        let old = std::mem::replace(&mut self.local, local);
        let local = self.local.clone();
        let list = self.list_mut();
        list.retain(|chat| !old.iter().any(|o| o.session_id == chat.session_id));
        list.extend(local);
        newest_first(list);
    }

    /// Every chat, newest first.
    #[must_use]
    pub fn list(&self) -> &[Chat] {
        &self.list
    }

    /// The list to edit in place; the revision moves.
    pub fn list_mut(&mut self) -> &mut Vec<Chat> {
        self.rev = next_rev();
        &mut self.list
    }

    /// The list's revision: unchanged while the list is.
    #[must_use]
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// The project's chats, newest first, without the ones another program started (an agent's
    /// own command line, mirrored by older clients). The unassigned sentinel gives a quick chat's `@` menu
    /// the other chats with no project; a crew chat has it too, and is not one of them.
    pub fn of_project<'a>(&'a self, project_id: &'a str) -> impl Iterator<Item = &'a Chat> + 'a {
        self.list
            .iter()
            .filter(move |c| c.project_id.as_deref() == Some(project_id) && !c.discovered && !c.is_crew())
    }

    pub fn quick(&self) -> impl Iterator<Item = &Chat> {
        self.list.iter().filter(|c| c.is_quick())
    }

    pub fn get(&self, session_id: &str) -> Option<&Chat> {
        self.list.iter().find(|c| c.session_id == session_id)
    }

    /// Drops a chat the host deleted, before the next list lands.
    pub fn remove(&mut self, session_id: &str) {
        self.list_mut().retain(|c| c.session_id != session_id);
    }
}

/// `UNTITLED_PATTERN`: the host's placeholder title, numbered or not.
fn untitled_title(title: &str) -> bool {
    let title = crate::js_trim(title);
    title.strip_prefix(UNTITLED_HOST_TITLE).is_some_and(|rest| {
        rest.is_empty() || rest.strip_prefix(' ').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// `foldEntries` over listed chats: a switched conversation is one row, its newest session,
/// with the chain's newest real title, oldest creation and newest activity, and `absorbed`
/// naming the older sessions. `edge` is a chat's `continuedFrom`. Rows come newest activity
/// first, the id breaking a tie.
#[must_use]
pub fn fold_chains<'a, 'e>(chats: Vec<&'a Chat>, edge: impl Fn(&'a Chat) -> Option<&'e str>) -> Vec<Cow<'a, Chat>> {
    let by_id: BTreeMap<&str, &Chat> = chats.iter().map(|&c| (c.session_id.as_str(), c)).collect();
    // A createdAt that is not a finite number reads as missing, as it did through JSON.
    let nodes: Vec<ChainNode<'_>> = chats
        .iter()
        .map(|&c| ChainNode {
            id: c.session_id.as_str(),
            source: edge(c).filter(|from| !from.is_empty()),
            created_at: Some(c.created_at).filter(|at| at.is_finite()),
        })
        .collect();
    let mut rows: Vec<Cow<'a, Chat>> = fold_nodes(&nodes)
        .into_iter()
        .filter_map(|chain| {
            let members: Vec<&Chat> = chain.iter().filter_map(|id| by_id.get(*id).copied()).collect();
            let (&newest, older) = members.split_last()?;
            if older.is_empty() {
                return Some(Cow::Borrowed(newest));
            }
            let mut row = newest.clone();
            // The user's own title shows even when it reads like the placeholder (`localAlias`).
            if let Some(named) = members.iter().rev().find(|m| m.is_local_alias() || !untitled_title(&m.title)) {
                row.title.clone_from(&named.title);
            }
            row.created_at = members.iter().map(|m| m.created_at).fold(f64::INFINITY, f64::min);
            row.last_activity_at = members.iter().map(|m| m.last_activity_at).fold(f64::NEG_INFINITY, f64::max);
            row.started_by = members.iter().find_map(|m| m.started_by.clone().filter(|p| !p.is_empty()));
            row.absorbed = older.iter().map(|m| m.session_id.clone()).collect();
            Some(Cow::Owned(row))
        })
        .collect();
    rows.sort_by(|a, b| b.last_activity_at.total_cmp(&a.last_activity_at).then_with(|| a.session_id.cmp(&b.session_id)));
    rows
}

#[cfg(test)]
#[path = "chats_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "chats_props_tests.rs"]
mod props_tests;
