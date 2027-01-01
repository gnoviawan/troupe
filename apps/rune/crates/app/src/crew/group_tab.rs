//! A group in Code: a tab like a chat's, or the view over the panes when there is no project. The
//! page itself is `group_page`, the same one the Crew workspace shows.

use std::collections::BTreeSet;

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_requests::ApprovalRequest;
use model::workspace::{group_of, group_places, leaves, page_of, CrewTab, Event, Tab};
use rune::{col, Cx, El};
use theme::Tokens;
use ui::workspace::{ChatTab, ChatTabStatus};

use super::code_tabs::Shown;
use crate::new_chat::QuickView;
use crate::{Route, State};

/// A group's tab.
pub(super) fn tab(id: &str) -> Tab {
    Tab::CrewGroup {
        id: format!("crew-group-{id}"),
        group_id: id.to_owned(),
    }
}

impl State {
    /// Show a group in the workspace on screen: a page in Crew, a tab in Code.
    pub(crate) fn open_group_here(&mut self, id: &str) {
        if self.crew.mode == WorkspaceMode::Crew {
            self.open_crew_page(CrewPage::Group { id: id.to_owned() });
        } else if self.crew.code_rail_visible() {
            self.open_code_group(id);
        }
    }

    fn open_code_group(&mut self, id: &str) {
        log::info!("[crew.groups] open a group in Code");
        self.crew_ui.rooms.work.take_if(|work| work.is_in(id));
        if self.crew_ui.groups.about.as_deref() == Some(id) {
            self.close_group_about();
        }
        self.open_code_tab(tab(id));
    }

    /// Close a group in Code and show where it was opened: Crew's page, or what is under it.
    pub(crate) fn leave_code_group(&mut self, id: &str) {
        self.crew_ui.rooms.work.take_if(|work| work.is_in(id));
        if self.crew_ui.groups.about.as_deref() == Some(id) {
            self.close_group_about();
        }
        self.leave_code_tab(tab(id).id());
    }

    /// The groups open in Code: the visible project's tabs, on screen or not, and the view over
    /// the panes.
    fn code_groups(&self) -> BTreeSet<String> {
        let tabs = leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| &leaf.tabs);
        let mut out: BTreeSet<String> = tabs.filter_map(group_of).map(str::to_owned).collect();
        if let Some(QuickView::Group(id)) = &self.new_chat.quick {
            out.insert(id.clone());
        }
        out
    }

    /// The groups whose page is on screen now.
    pub(crate) fn groups_on_screen(&self) -> Vec<String> {
        if self.in_crew() {
            return match &self.crew.crew_page {
                CrewPage::Group { id } => vec![id.clone()],
                _ => Vec::new(),
            };
        }
        let shown = self.code_crew_on_screen().into_iter();
        shown
            .filter_map(|shown| match shown {
                Shown::Group(id) => Some(id.to_owned()),
                Shown::Page(_) => None,
            })
            .collect()
    }

    /// The groups whose conversation is kept up to date: what is on screen, and in Code every tab,
    /// so one in the background says that it works or needs the user.
    pub(super) fn groups_followed(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.groups_on_screen().into_iter().collect();
        if self.crew.mode == WorkspaceMode::Code && !matches!(self.route, Route::ThreadWindow(_)) {
            out.append(&mut self.code_groups());
        }
        out.retain(|id| self.group_named(id).is_some());
        out
    }

    /// Whether `id` is what Code has in front, for its row in the rail.
    pub(crate) fn code_shows_group(&self, id: &str) -> bool {
        self.code_crew_in_front() == Some(Shown::Group(id))
    }

    /// Whether a tab over the group's page already has its name and faces.
    pub(super) fn group_has_tab(&self) -> bool {
        !self.in_crew() && self.new_chat.quick.is_none()
    }

    /// The key of a group's message field. Two groups can stand side by side in Code, and the
    /// keyboard finds a field by its key.
    pub(crate) fn group_field(&self, id: &str) -> String {
        if self.in_crew() {
            "crew-group-field".to_owned()
        } else {
            format!("crew-group-field-{id}")
        }
    }

    /// The group whose turn made a request, as far as this window knows. The host says the turn
    /// and not the group, unless the chat is a teammate's own for that group.
    pub(super) fn request_group(&self, request: &ApprovalRequest) -> Option<String> {
        if self.crew.only_to_read(&request.session_id) {
            return self.chat_group(&request.session_id).map(|group| group.id.clone());
        }
        let turn = request.turn_id.as_deref()?.strip_prefix("crew-")?;
        if let Some(id) = self.crew_ui.rooms.group_of(turn) {
            return Some(id.to_owned());
        }
        let hand_offs = &self.crew_ui.hand_offs;
        if let Some(listed) = hand_offs.group_of(turn) {
            return listed.map(str::to_owned);
        }
        // Every hand-off is known and this turn is none, so somebody wrote it in a group.
        let member = self
            .crew_approval_member(request)
            .filter(|_| hand_offs.complete())?;
        let mut theirs = self
            .crew
            .groups
            .iter()
            .filter(|group| group.members.contains(&member.id));
        theirs
            .next()
            .filter(|_| theirs.next().is_none())
            .map(|group| group.id.clone())
    }

    /// How many things in a group wait for the user.
    pub(super) fn group_waiting(&self, id: &str) -> usize {
        let Some(group) = self.group_named(id) else {
            return 0;
        };
        let jobs = self.jobs_waiting(Some(super::works_today::Whose::Group(id)));
        jobs + match self
            .crew_ui
            .rooms
            .group(id)
            .filter(|_| self.crew_ui.rooms.follows(id))
        {
            Some(room) => {
                room.room
                    .turns()
                    .filter(|turn| self.turn_needs(turn))
                    .count()
                    + self.stray_requests(group).count()
                    + self.stray_chats(id).count()
            }
            // What is read of the others can be old. The requests are not.
            None => {
                let asked = self.crew_ui.approvals.pending();
                asked
                    .filter(|r| self.request_group(r).as_deref() == Some(id))
                    .count()
                    + self.stray_chats(id).count()
            }
        }
    }

    /// Put the visible project's Crew tabs back, once its panes and this device's Crew place are
    /// both read. They come in either order.
    pub(crate) fn restore_group_tabs(&mut self) {
        if !self.crew_ui.place_loaded || !self.session.workspace.ready {
            return;
        }
        let Some(project) = self.session.workspace.project().map(str::to_owned) else {
            return;
        };
        if !self.session.sync.group_tabs_back.insert(project.clone()) {
            return;
        }
        if let Some(mut places) = self.crew.group_tabs.get(&project).cloned() {
            // A half-filled hire is in memory only, and its page is nothing without it.
            places.retain(|place| page_of(&place.tab) != Some(&CrewTab::Hire) || self.code_hiring());
            log::info!("[crew] {} tabs are back in Code", places.len());
            // The chat the address names was opened by it, maybe before these tabs came.
            let linked = model::chat_route::session_of(&self.url_hash());
            let linked = linked.filter(|chat| self.routed_chat().as_ref() == Some(chat));
            self.session
                .workspace
                .step(Event::RestoreCrewGroupTabs(places));
            if let Some(chat) = linked.filter(|chat| self.routed_chat().as_ref() != Some(chat)) {
                self.session
                    .workspace
                    .step(Event::AddAgentChatTab(chat, None));
            }
            self.session.chat_route.code.forget_front();
            self.close_gone_group_tabs();
        }
        self.keep_group_tabs();
    }

    /// Remember where the visible project's Crew tabs stand. They are in this device's Crew place:
    /// the workspace record is shared, and has no place for them.
    pub(crate) fn keep_group_tabs(&mut self) {
        if !self.crew_ui.place_loaded
            || !self.session.workspace.ready
            || matches!(self.route, Route::ThreadWindow(_))
        {
            return;
        }
        let Some(project) = self.session.workspace.project().map(str::to_owned) else {
            return;
        };
        // Before they are back, the panes say nothing about them.
        if !self.session.sync.group_tabs_back.contains(&project) {
            self.restore_group_tabs();
            return;
        }
        let places = group_places(self.session.workspace.root());
        let kept = &mut self.crew.group_tabs;
        if kept
            .get(&project)
            .map_or(places.is_empty(), |kept| *kept == places)
        {
            return;
        }
        if places.is_empty() {
            kept.remove(&project);
        } else {
            kept.insert(project, places);
        }
        let projects = &self.session.projects.store;
        if projects.is_loaded {
            kept.retain(|id, _| projects.projects.iter().any(|project| project.id == *id));
        }
        self.persist_crew();
    }
}

/// The group's faces, for its tab.
pub(super) fn glyph(s: &State, t: &'static Tokens, tab: &Tab) -> Option<El> {
    let group = s.shown_group(group_of(tab)?)?;
    Some(super::group_faces::faces(
        s,
        &group,
        16.0,
        t.colors.background,
    ))
}

/// Whether the group needs the user, somebody works in it, or something in it is unread.
pub(crate) fn marks(s: &State, tab: &Tab) -> ChatTab {
    let Some(id) = group_of(tab) else {
        return ChatTab::default();
    };
    let busy = s.crew_ui.rooms.running(id) > 0;
    let status = if s.group_waiting(id) > 0 {
        ChatTabStatus::NeedsYou
    } else if busy {
        ChatTabStatus::Working
    } else if s.group_unread(id) {
        ChatTabStatus::NewActivity
    } else {
        ChatTabStatus::Idle
    };
    ChatTab {
        status,
        busy,
        closed: false,
    }
}

/// The body of a group's tab. `width` stands in for its own before its first layout.
pub(super) fn body(
    s: &State,
    t: &'static Tokens,
    cx: &Cx<State>,
    tab: &Tab,
    width: f32,
    layer: &mut Vec<El>,
) -> Option<El> {
    let id = group_of(tab)?;
    let key = format!("crew-group-tab-{id}");
    set_width(s, cx.layout_size(&key).map_or(width, |[w, _]| w));
    Some(
        col()
            .key(key)
            .w_full()
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(super::group_page::pane(s, t, id, false, layer).desktop(s, t, 0.0)),
    )
}

/// The group over the panes, while there is no project. `width` is the main area's.
pub(super) fn over_panes(
    s: &State,
    t: &'static Tokens,
    width: f32,
    layer: &mut Vec<El>,
) -> Option<El> {
    let Some(QuickView::Group(id)) = &s.new_chat.quick else {
        return None;
    };
    set_width(s, width);
    Some(super::group_page::pane(s, t, id, false, layer).desktop(s, t, 0.0))
}

/// What the page measures itself by. The window's buttons take none of it: Code has the row of
/// tabs, or an empty one, between them and the page. So the page is laid out for no buttons.
pub(super) fn set_width(s: &State, width: f32) {
    s.crew_ui.pane_width.set(width);
    s.crew_ui.bar_width.set(width);
}

/// A phone's screen of the group that Code shows.
pub(super) fn phone(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    let id = s.code_group_on_phone()?;
    Some(super::group_page::pane(s, t, id, true, layer).phone(s, t))
}
