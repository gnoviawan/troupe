//! A group in Code: a tab like a chat's, or the view over the panes when there is no project. The
//! page itself is `group_page`, the same one the Crew workspace shows.

use std::collections::BTreeSet;

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_requests::ApprovalRequest;
use model::workspace::{find_leaf, group_of, group_places, leaves, Event, Tab};
use rune::{col, Cx, El};
use theme::Tokens;
use ui::workspace::{ChatTab, ChatTabStatus};

use super::code_home::Kind;
use crate::new_chat::QuickView;
use crate::{Route, State};

/// What Code remembers of the groups opened in it.
#[derive(Default)]
pub(crate) struct InCode {
    /// A project and the group to open in it once its panes are here.
    waiting: Option<(String, String)>,
    /// The group that was opened from Crew's page in Code: a phone's Back goes there again.
    from_home: Option<String>,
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
        let home = self
            .code_page_on()
            .is_some_and(|page| page.kind == Kind::Home);
        self.crew_ui.groups.in_code.from_home = home.then(|| id.to_owned());
        // A member's chat still on its way must not take the place of what the user opened now.
        self.crew_ui.code_open = None;
        self.crew_ui.rooms.work.take_if(|work| work.is_in(id));
        if self.crew_ui.groups.about.as_deref() == Some(id) {
            self.close_group_about();
        }
        self.leave_ssh_workspace_if_open();
        self.route = Route::Workspace;
        match self.active_project().map(|project| project.id.clone()) {
            None => self.new_chat.quick = Some(QuickView::Group(id.to_owned())),
            Some(project) => {
                self.leave_quick_view("open-group");
                self.crew_ui.groups.in_code.waiting = Some((project, id.to_owned()));
                self.open_waiting_group();
            }
        }
        self.close_code_page();
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
    }

    /// Open the group that waits for its project's panes. True when there was one.
    pub(super) fn open_waiting_group(&mut self) -> bool {
        if !self.workspace_settled() {
            return false;
        }
        let Some((project, id)) = self.crew_ui.groups.in_code.waiting.take() else {
            return false;
        };
        // The user went to another project meanwhile.
        if self.session.workspace.project() == Some(project.as_str()) {
            self.session
                .workspace
                .step(Event::AddCrewGroupTab(id, None));
        }
        true
    }

    /// Close a group's tab in the visible project, or the view it has without one.
    fn close_code_group(&mut self, id: &str) {
        self.crew_ui.rooms.work.take_if(|work| work.is_in(id));
        if self.crew_ui.groups.about.as_deref() == Some(id) {
            self.close_group_about();
        }
        if self.new_chat.quick == Some(QuickView::Group(id.to_owned())) {
            self.leave_quick_view("close-group");
        }
        for (pane, tab) in self.code_group_tabs(|group| group == id) {
            self.session.workspace.close_in_pane(&pane, &tab);
        }
    }

    /// Close a group in Code and show where it was opened: Crew's page, or what is under it.
    pub(crate) fn leave_code_group(&mut self, id: &str) {
        self.close_code_group(id);
        if self
            .crew_ui
            .groups
            .in_code
            .from_home
            .take_if(|group| *group == id)
            .is_some()
        {
            self.open_crew_home();
        }
    }

    /// Close the tabs of groups that were deleted, here or on another device.
    pub(super) fn close_gone_group_tabs(&mut self) {
        if !self.crew.loaded {
            return;
        }
        let gone = |id: &str| self.group_named(id).is_none();
        let open: Vec<String> = self
            .code_groups()
            .into_iter()
            .filter(|id| gone(id))
            .collect();
        // The other projects' panes, off screen. Each step takes one tab.
        let trees = self.session.workspace.store.parked_trees.values();
        let tabs = trees
            .flat_map(|tree| leaves(&tree.root))
            .flat_map(|leaf| &leaf.tabs);
        let parked: Vec<String> = tabs
            .filter(|tab| group_of(tab).is_some_and(gone))
            .map(|tab| tab.id().to_owned())
            .collect();
        if open.is_empty() && parked.is_empty() {
            return;
        }
        log::info!("[crew.groups] closing what Code has open of deleted groups: {} here, {} in other projects", open.len(), parked.len());
        for id in &open {
            self.close_code_group(id);
        }
        for tab in parked {
            self.session.workspace.step(Event::RemoveTab(tab));
        }
    }

    /// The pane and id of each group tab of the visible project that `wanted` picks.
    fn code_group_tabs(&self, wanted: impl Fn(&str) -> bool) -> Vec<(String, String)> {
        let picked = |tab: &&Tab| group_of(tab).is_some_and(&wanted);
        leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| {
                leaf.tabs
                    .iter()
                    .filter(picked)
                    .map(move |tab| (leaf.id.clone(), tab.id().to_owned()))
            })
            .collect()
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
        let ssh = self.ssh.model.workspace_open && self.ssh_available();
        if self.route != Route::Workspace || ssh || self.code_page_on().is_some() {
            return Vec::new();
        }
        match &self.new_chat.quick {
            Some(QuickView::Group(id)) => return vec![id.clone()],
            Some(_) => return Vec::new(),
            None if !self.workspace_settled() => return Vec::new(),
            None => {}
        }
        let tree = self.session.workspace.tree();
        let fullscreen = tree
            .fullscreen_pane_id
            .as_deref()
            .and_then(|id| find_leaf(&tree.root, id));
        let shown = fullscreen.map_or_else(|| leaves(&tree.root), |leaf| vec![leaf]);
        let active = shown.into_iter().filter_map(|leaf| {
            leaf.tabs
                .iter()
                .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
        });
        active.filter_map(group_of).map(str::to_owned).collect()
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
        if self.code_page_on().is_some() {
            return false;
        }
        match &self.new_chat.quick {
            Some(quick) => *quick == QuickView::Group(id.to_owned()),
            None => {
                let pane = &self.session.workspace.tree().active_pane_id;
                let leaf = find_leaf(self.session.workspace.root(), pane);
                let active = leaf.and_then(|leaf| {
                    leaf.tabs
                        .iter()
                        .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
                });
                active.and_then(group_of) == Some(id)
            }
        }
    }

    /// The group on a phone's screen in Code. Its page has a header of its own.
    pub(crate) fn code_group_on_phone(&self) -> Option<String> {
        if self.in_crew() || self.route != Route::Workspace || self.code_page_on().is_some() {
            return None;
        }
        match &self.new_chat.quick {
            Some(QuickView::Group(id)) => return Some(id.clone()),
            Some(_) => return None,
            None => {}
        }
        // The launcher lies over the tab.
        if self.session.workspace.launcher_pane()
            == Some(self.session.workspace.tree().active_pane_id.as_str())
        {
            return None;
        }
        crate::view::active_phone_tab(self)
            .and_then(group_of)
            .map(str::to_owned)
    }

    /// Whether a tab over the group's page already has its name and faces.
    pub(super) fn group_has_tab(&self) -> bool {
        !self.in_crew() && self.new_chat.quick.is_none()
    }

    /// The key of a group's message field. Two groups can stand side by side in Code, and the
    /// keyboard finds a field by its key.
    pub(super) fn group_field(&self, id: &str) -> String {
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
        match self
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

    /// Put the visible project's group tabs back, once its panes and this device's Crew place are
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
        if let Some(places) = self.crew.group_tabs.get(&project).cloned() {
            log::info!("[crew.groups] {} group tabs are back in Code", places.len());
            self.session
                .workspace
                .step(Event::RestoreCrewGroupTabs(places));
            self.close_gone_group_tabs();
        }
        self.keep_group_tabs();
    }

    /// Remember where the visible project's group tabs stand. They are in this device's Crew place:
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

/// The group's name, for its tab.
pub(crate) fn title(s: &State, tab: &Tab) -> Option<String> {
    s.shown_group(group_of(tab)?).map(|group| group.name)
}

/// The group's faces, for its tab.
pub(crate) fn glyph(s: &State, t: &'static Tokens, tab: &Tab) -> Option<El> {
    let group = s.shown_group(group_of(tab)?)?;
    Some(super::group_faces::faces(
        s,
        &group,
        16.0,
        t.colors.background,
    ))
}

/// Whether somebody works in the group or it needs the user.
pub(crate) fn marks(s: &State, tab: &Tab) -> ChatTab {
    let Some(id) = group_of(tab) else {
        return ChatTab::default();
    };
    let busy = s.crew_ui.rooms.running(id) > 0;
    let status = if s.group_waiting(id) > 0 {
        ChatTabStatus::NeedsYou
    } else if busy {
        ChatTabStatus::Working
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
pub(crate) fn body(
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
pub(crate) fn over_panes(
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
fn set_width(s: &State, width: f32) {
    s.crew_ui.pane_width.set(width);
    s.crew_ui.bar_width.set(width);
}

/// A phone's screen of the group that Code shows.
pub(crate) fn phone(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    let id = s.code_group_on_phone()?;
    Some(super::group_page::pane(s, t, &id, true, layer).phone(s, t))
}
