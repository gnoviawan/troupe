//! The command palette's own state and its matching: the recent commands (this device's
//! `settings/recent-commands`), the pinned ones (the shared `settings/pinned-commands`), and
//! cmdk's `commandScore` (`troupe_fuzzy`), which decides which rows a query keeps and in what
//! order. Port of `recent-commands-store.ts` and `pinned-commands-store.ts`.

use serde::{Deserialize, Serialize};
use troupe_fuzzy::command_score;

/// This device's recent commands (a device key).
pub const RECENT_KEY: &str = "settings/recent-commands";
pub const PINNED_KEY: &str = "settings/pinned-commands";
const MAX_RECENT: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commands {
    pub recent_command_ids: Vec<String>,
    pub pinned_command_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    AddRecentCommand(String),
    SetRecentCommands(Vec<String>),
    TogglePinned(String),
    SetPinned(Vec<String>),
}

impl Commands {
    pub fn step(&mut self, event: Event) {
        match event {
            Event::AddRecentCommand(id) => {
                self.recent_command_ids.retain(|r| *r != id);
                self.recent_command_ids.insert(0, id);
                self.recent_command_ids.truncate(MAX_RECENT);
            }
            Event::SetRecentCommands(ids) => self.recent_command_ids = ids,
            Event::TogglePinned(id) => match self.pinned_command_ids.iter().position(|p| *p == id) {
                Some(at) => {
                    self.pinned_command_ids.remove(at);
                }
                None => self.pinned_command_ids.push(id),
            },
            Event::SetPinned(ids) => self.pinned_command_ids = ids,
        }
    }
}

/// `CommandCategory`, in `COMMAND_CATEGORY_ORDER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Projects,
    Workspace,
    Navigation,
    Tools,
}

impl Category {
    pub const ORDER: [Category; 4] = [Category::Projects, Category::Workspace, Category::Navigation, Category::Tools];

    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Category::Projects => "projects",
            Category::Workspace => "workspace",
            Category::Navigation => "navigation",
            Category::Tools => "tools",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Category::Projects => "Projects",
            Category::Workspace => "Workspace",
            Category::Navigation => "Navigation",
            Category::Tools => "Tools",
        }
    }
}

/// One palette command (`CommandDef` without its icon and action).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub category: Category,
    pub label: String,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub shortcut: Option<String>,
}

impl Row {
    /// `getSearchableValue`, trimmed as cmdk trims an item's value.
    #[must_use]
    pub fn searchable(&self) -> String {
        let mut parts: Vec<&str> = vec![&self.label];
        parts.extend(self.description.as_deref());
        parts.push(self.category.id());
        parts.push(self.category.label());
        parts.extend(self.keywords.iter().map(String::as_str));
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ").trim().to_owned()
    }
}

/// A group heading of the palette's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    /// Teammates and groups matching the query.
    Crew,
    /// The active project's chats matching the query (`CommandPaletteChats`).
    Chats,
    /// Quick chats matching the query (`CommandPaletteQuickChats`).
    QuickChats,
    /// Chats on the window's other computers matching the query: their own chats
    /// while they are reachable, the chats saved on this device while they are not.
    OtherComputers,
    Pinned,
    Recent,
    Category(Category),
}

impl Heading {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Heading::Crew => "Crew",
            Heading::Chats => "Chats",
            Heading::QuickChats => "Quick chats",
            Heading::OtherComputers => "On other computers",
            Heading::Pinned => "Pinned",
            Heading::Recent => "Recent",
            Heading::Category(c) => c.label(),
        }
    }
}

/// The groups the palette shows for `query`, each with its rows in order, as cmdk 1.1 leaves
/// them: with no query, Pinned and Recent above every category, unfiltered; with one, only the
/// categories, each keeping the rows that score above 0, best first (a stable sort). cmdk does
/// not reorder the groups.
#[must_use]
pub fn groups<'a>(rows: &'a [Row], query: &str, lists: &Commands) -> Vec<(Heading, Vec<&'a Row>)> {
    let mut out = Vec::new();
    if query.is_empty() {
        let find = |id: &String| rows.iter().find(|r| r.id == *id);
        out.push((Heading::Pinned, lists.pinned_command_ids.iter().filter_map(find).collect()));
        let mut recent: Vec<&Row> = rows.iter().filter(|r| lists.recent_command_ids.contains(&r.id)).collect();
        recent.sort_by_key(|r| lists.recent_command_ids.iter().position(|id| *id == r.id));
        out.push((Heading::Recent, recent));
        for category in Category::ORDER {
            out.push((Heading::Category(category), rows.iter().filter(|r| r.category == category).collect()));
        }
    } else {
        for category in Category::ORDER {
            let mut scored: Vec<(f64, &Row)> = rows
                .iter()
                .filter(|r| r.category == category)
                .map(|r| (command_score(&r.searchable(), query, &[]), r))
                .filter(|(score, _)| *score > 0.0)
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            out.push((Heading::Category(category), scored.into_iter().map(|(_, r)| r).collect()));
        }
    }
    out.retain(|(_, rows)| !rows.is_empty());
    out
}

/// At most this many quick chats in the palette (`PALETTE_QUICK_CHATS_LIMIT`).
pub const QUICK_CHATS_LIMIT: usize = 5;

/// A chat card of the active project (`ChatCardData`, the fields the palette searches).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatCard {
    pub id: String,
    pub title: String,
    /// The configured agent's name, when known.
    pub agent_name: Option<String>,
    /// The model the session index recorded (`modelName || modelId`).
    pub index_model: Option<String>,
    /// The branch line; empty when the project has no git.
    pub branch: String,
}

impl ChatCard {
    /// `modelLineOf`: the recorded model, else the agent's name, else "Agent".
    #[must_use]
    pub fn model_line(&self) -> &str {
        self.index_model.as_deref().filter(|m| !m.is_empty()).or(self.agent_name.as_deref().filter(|a| !a.is_empty())).unwrap_or("Agent")
    }

    /// `filterChatCards`: a case-insensitive substring of the title, agent name, branch or
    /// model line.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || self.title.to_lowercase().contains(&q)
            || self.agent_name.as_ref().is_some_and(|a| a.to_lowercase().contains(&q))
            || self.branch.to_lowercase().contains(&q)
            || self.model_line().to_lowercase().contains(&q)
    }

    /// The item's cmdk value and keywords (`chat:<id>` and the matched fields).
    fn score(&self, query: &str) -> f64 {
        let keywords: Vec<String> = [self.title.as_str(), self.agent_name.as_deref().unwrap_or_default(), &self.branch, self.model_line()]
            .into_iter()
            .filter(|k| !k.is_empty())
            .map(|k| k.trim().to_owned())
            .collect();
        command_score(&format!("chat:{}", self.id), query, &keywords)
    }
}

/// A quick chat (no project): its id, its title (`UNTITLED_HOST_TITLE` when unnamed) and when
/// it was made.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickChat {
    pub id: String,
    pub title: String,
    pub created_at: f64,
}

/// The palette's Chats and Quick chats groups for `query`, each in the order cmdk leaves it:
/// with no query, neither shows. Chats are the cards `filterChatCards` keeps; quick chats are
/// the newest five whose title holds the query. cmdk then keeps each item scoring above 0,
/// best first.
#[must_use]
pub fn chat_groups<'a>(cards: &'a [ChatCard], quick: &'a [QuickChat], query: &str) -> (Vec<&'a ChatCard>, Vec<&'a QuickChat>) {
    if query.trim().is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut chats: Vec<(f64, &ChatCard)> = cards.iter().filter(|c| c.matches(query)).map(|c| (c.score(query), c)).filter(|(s, _)| *s > 0.0).collect();
    chats.sort_by(|a, b| b.0.total_cmp(&a.0));
    let needle = query.trim().to_lowercase();
    let mut newest: Vec<&QuickChat> = quick.iter().filter(|q| q.title.to_lowercase().contains(&needle)).collect();
    newest.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
    newest.truncate(QUICK_CHATS_LIMIT);
    let mut quick: Vec<(f64, &QuickChat)> = newest
        .into_iter()
        .map(|q| (command_score(format!("{} quick-chat:{}", q.title, q.id).trim(), query, &[q.title.trim().to_owned(), "quick chat".into()]), q))
        .filter(|(s, _)| *s > 0.0)
        .collect();
    quick.sort_by(|a, b| b.0.total_cmp(&a.0));
    (chats.into_iter().map(|(_, c)| c).collect(), quick.into_iter().map(|(_, q)| q).collect())
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
