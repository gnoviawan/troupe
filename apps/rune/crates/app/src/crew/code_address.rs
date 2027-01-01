//! The address of what Code has in front, and Code's side of a link. A chat's address is written
//! by the stores (`crate::chat_route`). A group and each page of Crew have one of their own, so a
//! reload and a link open them in Code again, and each is a step for Back. Every other tab is at
//! the root: this device's panes bring it back after a reload, and Back leads to what was in front
//! before it.

use model::chat_route::{self, Write};
use model::code_route::{self, CrewAt};
use model::crew::WorkspaceMode;
use model::crew_route::same;
use model::workspace::{CrewTab, find_pane_containing_tab};

use super::code_tabs::{Shown, shown_id, view_id};
use super::places::Way;
use crate::new_chat::QuickView;
use crate::{Route, State};

const ROOT: &str = "#/";

/// What Code has in front: the active pane's tab, or the view over the panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Front {
    /// None in a pane with no tab.
    tab: Option<String>,
    address: String,
}

/// The router's memory of Code between two polls.
#[derive(Default)]
pub(crate) struct CodeAt {
    /// What was in front at the last poll, or None when it was not known.
    front: Option<Front>,
    /// The last tab in front that is at the root.
    root: Option<String>,
    /// What an address names of Crew, until the crew and this device's panes are read.
    crew: Option<CrewAt>,
}

impl CodeAt {
    /// The browser moved to `hash`, or the app was opened on it.
    pub fn arrived(&mut self, hash: &str) {
        self.front = None;
        self.crew = CrewAt::of(hash);
    }

    /// The person went elsewhere while the address waited, so what it names does not jump in front.
    pub fn drop_link(&mut self) {
        if self.crew.take().is_some() {
            log::info!("[route] something else was opened before what the URL names of Crew");
        }
    }

    /// What comes to the front next comes there by itself: Crew covers Code, or tabs come back.
    pub fn forget_front(&mut self) {
        self.front = None;
    }
}

fn is_crews(hash: &str) -> bool {
    CrewAt::of(hash).is_some()
}

impl State {
    /// A chat, a group or a page that a link names is not open yet.
    pub(super) fn code_link_waits(&self) -> bool {
        self.session.chat_route.pending.is_some() || self.session.chat_route.code.crew.is_some()
    }

    /// None while it is not known: panes that load, a chat on its way, a launcher or another page
    /// over the panes.
    pub(crate) fn code_front(&self) -> Option<Front> {
        let coming = self.code_link_waits() || self.session.chat.open_when_shown.is_some() || self.crew_ui.code_open.is_some();
        let ssh = self.ssh.model.workspace_open && self.ssh_available();
        if self.route != Route::Workspace || self.in_crew() || coming || ssh || !self.workspace_settled() {
            return None;
        }
        let tab = match &self.new_chat.quick {
            Some(QuickView::Launcher | QuickView::Starting) => return None,
            Some(QuickView::Chat(id)) => Some(format!("quick-{id}")),
            Some(view) => view_id(view),
            None => self.active_code_tab_id(),
        };
        let address = if let Some(chat) = self.routed_chat() {
            chat_route::chat_hash(&chat)
        } else {
            match self.code_crew_in_front() {
                Some(Shown::Group(id)) => {
                    CrewAt::Group { id: id.to_owned(), about: self.crew_ui.groups.about.as_deref() == Some(id) }.hash()
                }
                Some(Shown::Page(page)) => CrewAt::Page(page.clone()).hash(),
                None => ROOT.to_owned(),
            }
        };
        Some(Front { tab, address })
    }

    /// The address of what Code has in front.
    pub(super) fn code_address(&self) -> String {
        self.code_front().map_or_else(|| ROOT.to_owned(), |front| front.address)
    }

    fn code_has(&self, tab: &str) -> bool {
        self.new_chat.quick.as_ref().and_then(view_id).as_deref() == Some(tab)
            || find_pane_containing_tab(self.session.workspace.root(), tab).is_some()
    }

    /// The change that brings the URL in line with what came to the front of Code since the last
    /// poll. None for a chat after a chat, but by an arrow: the stores wrote that one.
    pub(crate) fn code_address_sync(&mut self) -> Option<Write> {
        let left = std::mem::take(&mut self.crew_address.up);
        let front = self.code_front();
        let was = std::mem::replace(&mut self.session.chat_route.code.front, front.clone());
        let Front { tab, address } = front.filter(|front| was.as_ref() != Some(front))?;
        if address == ROOT {
            self.session.chat_route.code.root = tab;
        }
        let here = self.session.chat_route.hash.clone();
        if same(&here, &address) {
            // A write that still waits is for what was in front before.
            self.session.chat_route.queued = None;
            return None;
        }
        let Some(was) = was else {
            // It came back by itself: a restart, another project, the way out of Crew.
            return (is_crews(&here) || is_crews(&address)).then_some(Write::Replace(address));
        };
        let chat = |hash: &str| chat_route::session_of(hash).is_some();
        if !left && chat(&here) && chat(&address) {
            return None;
        }
        let left = left || was.tab.as_deref().is_some_and(|tab| !self.code_has(tab));
        Some(code_route::step(&here, &address, self.crew_address.last(), left))
    }

    /// The browser is at the root now: show the tab that was there last. With no project the group
    /// or page over the panes closes, and a filled hire asks first.
    pub(crate) fn code_root_arrived(&mut self) {
        let mut over = false;
        // Closing one shows the one it was opened over.
        while let Some(view) = self.new_chat.quick.as_ref().and_then(view_id) {
            if view == CrewTab::Hire.tab_id() && self.hire_filled() {
                self.leave_hire();
                return;
            }
            self.leave_code_tab(&view);
            over = true;
        }
        if over {
            return;
        }
        let root = self.session.chat_route.code.root.clone().and_then(|tab| {
            let pane = find_pane_containing_tab(self.session.workspace.root(), &tab)?;
            Some((pane.id.clone(), tab))
        });
        if let Some((pane, tab)) = root {
            self.session.workspace.select(&pane, &tab);
            return;
        }
        // No tab is there, so what the user went back from closes. A half-filled hire stays.
        let shown = self.code_crew_in_front().filter(|shown| *shown != Shown::Page(&CrewTab::Hire));
        if let Some(id) = shown.map(shown_id) {
            self.leave_code_tab(&id);
        }
    }

    /// Whether what an address names of Crew is still there to show.
    fn code_crew_has(&self, at: &CrewAt) -> bool {
        self.crew.code_rail_visible()
            && match at {
                CrewAt::Group { id, .. } => self.group_named(id).is_some(),
                CrewAt::Page(CrewTab::About { member }) => self.crew.members.iter().any(|m| m.id == *member),
                CrewAt::Page(_) => true,
            }
    }

    /// Opens what an address of Code names of Crew, once the crew and the panes are read. Whether
    /// it did. A group or a teammate who is gone leaves what is in front.
    pub(crate) fn code_crew_tick(&mut self) -> bool {
        let read = self.crew_ui.place_loaded && self.crew_is_read() && self.session.projects.store.is_loaded && self.workspace_settled();
        let Some(at) = read.then(|| self.session.chat_route.code.crew.take()).flatten() else { return false };
        self.leave_crew_for_code();
        // The tabs of this device come first, and what the address names goes in front of them.
        self.restore_group_tabs();
        if !self.code_crew_has(&at) {
            log::info!("[route] what the URL names of the crew is gone");
            return true;
        }
        log::info!("[route] opening what the URL names of Crew in Code");
        match &at {
            CrewAt::Page(page) => {
                // A hire is in memory only, so after a reload its tab has no form to show.
                if *page == CrewTab::Hire || self.code_crew_in_front() != Some(Shown::Page(page)) {
                    self.code_tab_again(page.tab_id(), |s| s.show_code_page(page));
                }
            }
            CrewAt::Group { id, about } => {
                if self.code_crew_in_front() != Some(Shown::Group(id)) {
                    self.code_tab_again(super::group_tab::tab(id).id(), |s| s.open_group_here(id));
                }
                if *about {
                    self.open_group_about(id);
                } else if self.crew_ui.groups.about.as_deref() == Some(id.as_str()) {
                    self.close_group_about();
                }
            }
        }
        true
    }

    /// Whether the address is of a hire that is over. It leaves no entry: Back would open an empty
    /// form.
    pub(crate) fn code_hire_over(&self, hash: &str) -> bool {
        CrewAt::of(hash) == Some(CrewAt::Page(CrewTab::Hire)) && !self.code_hiring()
    }

    /// The crew is read, or this host has none.
    pub(crate) fn crew_is_read(&self) -> bool {
        self.crew.loaded || self.crew.unavailable.is_some()
    }

    /// Opens a chat of the crew that a link names on the page it is read on, in the workspace on
    /// screen. False when no page of the crew has it.
    pub(crate) fn show_linked_crew_chat(&mut self, chat: &str) -> bool {
        if self.back_under(chat) {
            return true;
        }
        match self.way_to_chat(chat) {
            Some(Way::Member(id)) if self.crew.mode == WorkspaceMode::Code => self.show_code_crew_member(&id),
            Some(Way::Member(id)) => self.show_crew_member(&id),
            _ => return self.open_chat_in_place(chat),
        }
        true
    }
}

#[cfg(test)]
#[path = "code_address_tests.rs"]
mod tests;
