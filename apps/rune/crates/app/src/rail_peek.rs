//! The collapsed rail's hover panels (`RailHoverPanel`): when they open and close
//! ([`model::rail_peek`]), and the working copies whose uncommitted diff stat the project cards
//! show (`useProjectDiffStat`: every open project's, watched only while the rail is collapsed).

use std::collections::BTreeSet;

use model::git::Event;
use model::rail_peek::Target;

use crate::State;

impl State {
    /// The pointer entered (`on`) or left a collapsed rail trigger.
    pub(crate) fn peek_hover(&mut self, target: Target, on: bool) {
        let now = self.now;
        self.rail.peek.hover(target, on, now);
    }

    /// The pointer entered (`on`) or left the shown hover panel.
    pub(crate) fn peek_panel_hover(&mut self, on: bool) {
        let now = self.now;
        self.rail.peek.panel_hover(on, now);
    }

    /// Escape closes the shown hover panel at once (Radix `onEscapeKeyDown`). True when one was
    /// shown.
    pub(crate) fn close_peek(&mut self) -> bool {
        if self.rail.peek.shown().is_none() {
            return false;
        }
        self.rail.peek.close();
        log::debug!("[rail] hover panel closed by Escape");
        true
    }

    /// On the collapsed rail, shows the chat peek of `session_id`'s project at once, so a rename
    /// started from its icon (F2 or the row menu) draws its field in the peek.
    pub(crate) fn open_peek_for_chat(&mut self, session_id: &str) {
        if !self.rail.collapsed_drawn.get() {
            return;
        }
        let project = self
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| self.rail_project_chats(p).iter().any(|c| c.session_id == session_id))
            .map(|p| p.id.clone());
        if let Some(project) = project {
            log::debug!("[rail] chat peek opened for a rename");
            self.rail.peek.open_now(Target::Chats(project));
        }
    }

    /// The collapsed-rail trigger the focused element (by key) belongs to: a project icon opens
    /// its card, a chat icon or the "···" its project's chat peek.
    fn focused_trigger(&self, key: &str) -> Option<Target> {
        if let Some(id) = key.strip_prefix("project-item-") {
            return Some(Target::Card(id.to_owned()));
        }
        if let Some(id) = key.strip_prefix("rail-show-more-") {
            return Some(Target::Chats(id.to_owned()));
        }
        let sid = key.strip_prefix("rail-chat-")?;
        let project = self
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| self.rail_project_chats(p).iter().any(|c| c.session_id == sid))?;
        Some(Target::Chats(project.id.clone()))
    }

    /// Opens and closes the hover panels that came due, and keeps the diff-stat watches on the
    /// open projects while the rail is collapsed. `focused` is the focused element's key, whose
    /// trigger opens its panel as hovering does. Returns whether a panel changed and when to run
    /// again.
    pub(crate) fn rail_peek_tick(&mut self, now: f64, focused: Option<&str>) -> (bool, Option<f64>) {
        let collapsed = self.rail.collapsed_drawn.get();
        let mut changed = false;
        // The trigger with the focused element's own key: moving between two chat icons of one
        // project is a blur then a focus, as React's bubbled focus events make it.
        let trigger = if collapsed { focused.and_then(|key| Some((self.focused_trigger(key)?, key.to_owned()))) } else { None };
        self.rail.peek.focus(trigger, now);
        if !collapsed && (self.rail.peek.shown().is_some() || self.rail.peek.next().is_some()) {
            self.rail.peek.close();
            changed = true;
        }
        // A panel whose project went away (archived, or removed, or has no chats left to peek
        // at) has no trigger or panel on screen to fire the pointer leave, so drop it here.
        let mut peek = std::mem::take(&mut self.rail.peek);
        let dropped = peek.retain(|t| self.peek_target_drawable(t));
        self.rail.peek = peek;
        if dropped {
            log::debug!("[rail] hover panel dropped: its project or chats are gone");
            changed = true;
        }
        let hold = self.peek_held();
        if self.rail.peek.tick(now, hold) {
            log::debug!("[rail] hover panel {}", if self.rail.peek.shown().is_some() { "opened" } else { "closed" });
            changed = true;
        }
        self.sync_stat_watches(collapsed);
        (changed, self.rail.peek.next_wake(now, hold))
    }

    /// A chat menu opened on one of the chat peek's project's rows keeps the peek up meanwhile
    /// (`open={peekOpen || chatMenuOpen}` in that project's `RailProjectChats`). The project
    /// card and other projects' menus hold nothing.
    fn peek_held(&self) -> bool {
        let Some(Target::Chats(id)) = self.rail.peek.shown() else { return false };
        // A rename field open on one of its rows holds it too (`open={… || editingId !== null}`).
        let renaming = match self.rail.rename.as_ref().map(|r| &r.target) {
            Some(crate::rail::Paint::Chat(sid)) => Some(sid.as_str()),
            _ => None,
        };
        let sid = if self.overlays.is_open(crate::rail::CHAT_MENU) {
            self.rail.chat.as_deref()
        } else {
            renaming
        };
        let Some(sid) = sid else { return false };
        let Some(project) = self.session.projects.store.projects.iter().find(|p| p.id == *id) else { return false };
        self.rail_project_chats(project).iter().any(|c| c.session_id == sid)
    }

    /// Whether `target`'s panel can still draw: its project is drawn on the rail (present, not
    /// archived and not in a folded group) and, for the chat peek, it has chats shown (`RailProjectChats` unmounts
    /// with no cards or a hidden list).
    fn peek_target_drawable(&self, target: &Target) -> bool {
        let (Target::Chats(id) | Target::Card(id)) = target;
        // Drawn on the collapsed rail: open, and not in a folded group.
        let drawn = crate::rail_view::drawn_projects(self, true).into_iter().find(|p| p.id == *id);
        let Some(project) = drawn else { return false };
        match target {
            Target::Card(_) => true,
            Target::Chats(_) => {
                self.project_chats_expanded(id) && !self.rail_project_chats(project).is_empty()
            }
        }
    }

    /// The working copies the collapsed rail's project cards read their diff stat from: every
    /// open project with a path that is not known to be outside git.
    fn stat_cwds(&self) -> BTreeSet<String> {
        let (groups, ungrouped) = crate::rail_view::layout(&self.session.projects.store.projects, &self.session.projects.store.groups);
        groups
            .into_iter()
            .flat_map(|(_, members)| members)
            .chain(ungrouped)
            .filter(|p| p.client.is_git_repo != Some(false))
            .filter_map(|p| p.path.clone())
            .collect()
    }

    fn sync_stat_watches(&mut self, collapsed: bool) {
        if self.session.status != client::link::Status::Live && collapsed {
            return;
        }
        let want = if collapsed { self.stat_cwds() } else { BTreeSet::new() };
        if want == self.rail.stat_watches {
            return;
        }
        let have = std::mem::take(&mut self.rail.stat_watches);
        let (gone, added) = (have.difference(&want).count(), want.difference(&have).count());
        log::info!("[rail] diff stat watches: {added} added, {gone} released");
        for cwd in have.difference(&want) {
            self.git_step(Event::UnwatchDiffStat(cwd.clone()));
        }
        for cwd in want.difference(&have) {
            self.git_step(Event::WatchDiffStat(cwd.clone()));
            self.git_step(Event::RefreshDiffStat(cwd.clone()));
        }
        self.rail.stat_watches = want;
    }
}

#[cfg(test)]
#[path = "rail_peek_tests.rs"]
mod tests;
