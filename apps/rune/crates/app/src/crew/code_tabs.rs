//! Crew's pages and groups in Code. Each one is a tab like any other. With no project there are no
//! panes, so it is the view over them. A phone shows it under one header with a way back.

use std::collections::BTreeMap;

use model::crew::WorkspaceMode;
use model::workspace::{find_leaf, group_of, leaves, page_of, CrewTab, Event, Tab};
use rune::{col, el, icon, row, text, Cx, El};
use theme::{icons as i, Tokens};
use ui::crew_face::Motion;
use ui::mobile;
use ui::paint::shadows;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::code_hire::Start;
use super::members::Editor;
use super::{
    activity, code_hire_page, code_home, code_home_view, editor, group_tab, hire, member_view,
    routine_dialog, routine_panel,
};
use crate::new_chat::QuickView;
use crate::{Route, State};

/// What Code remembers of the Crew tabs opened in it.
#[derive(Default)]
pub(crate) struct CodeTabs {
    /// The way to start that is picked on an empty crew's page.
    pub pick: Start,
    /// A project and the tab to open in it once its panes are here.
    waiting: Option<(String, Tab)>,
    /// What each tab was opened over, by its id: a phone's Back shows that again.
    from: BTreeMap<String, Under>,
    /// Whose card over their chat has its ⋯ open.
    pub card_menu: Option<String>,
    /// Whose About was on screen last. Leaving it saves the words typed there.
    about: Option<String>,
    /// The half-filled hire of the workspace that is not on screen, or the one under an edit of
    /// a teammate.
    aside: Option<Editor>,
    /// Crew's own filled hire, left for another page. "Hire someone" goes on with it.
    pub(super) left: Option<Editor>,
}

impl CodeTabs {
    /// A half-filled hire is not on screen.
    pub(super) fn hire_waits(&self) -> bool {
        self.aside.is_some() || self.left.is_some()
    }

    /// Another page was opened over the hire, and its way back leads there. This is so only without
    /// a project: among the panes the hire has its tab.
    fn hire_under(&self) -> bool {
        self.from.values().any(Under::is_hire)
    }

    /// The hire is over, so nothing leads back to it.
    fn forget_hire(&mut self) {
        self.from.remove(CrewTab::Hire.tab_id());
        self.from.retain(|_, under| !under.is_hire());
    }
}

enum Under {
    Tab(String),
    View(QuickView),
}

impl Under {
    fn is_hire(&self) -> bool {
        matches!(self, Under::View(QuickView::Crew(CrewTab::Hire)))
    }
}

/// One of Crew's things in front of the user in Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown<'a> {
    Group(&'a str),
    Page(&'a CrewTab),
}

fn shown(tab: &Tab) -> Option<Shown<'_>> {
    group_of(tab)
        .map(Shown::Group)
        .or_else(|| page_of(tab).map(Shown::Page))
}

fn view_shown(view: &QuickView) -> Option<Shown<'_>> {
    match view {
        QuickView::Group(id) => Some(Shown::Group(id)),
        QuickView::Crew(page) => Some(Shown::Page(page)),
        _ => None,
    }
}

pub(super) fn view_id(view: &QuickView) -> Option<String> {
    view_shown(view).map(shown_id)
}

pub(super) fn shown_id(shown: Shown<'_>) -> String {
    match shown {
        Shown::Group(id) => group_tab::tab(id).id().to_owned(),
        Shown::Page(page) => page.tab_id().to_owned(),
    }
}

fn page_tab(page: CrewTab) -> Tab {
    Tab::CrewPage {
        id: page.tab_id().to_owned(),
        page,
    }
}

impl State {
    /// Crew's pages and groups that Code has on screen: what each pane shows, or the view over
    /// the panes.
    pub(crate) fn code_crew_on_screen(&self) -> Vec<Shown<'_>> {
        let ssh = self.ssh.model.workspace_open && self.ssh_available();
        if self.crew.mode != WorkspaceMode::Code || self.route != Route::Workspace || ssh {
            return Vec::new();
        }
        if let Some(view) = &self.new_chat.quick {
            return view_shown(view).into_iter().collect();
        }
        if !self.workspace_settled() {
            return Vec::new();
        }
        let tree = self.session.workspace.tree();
        let fullscreen = tree
            .fullscreen_pane_id
            .as_deref()
            .and_then(|id| find_leaf(&tree.root, id));
        let panes = fullscreen.map_or_else(|| leaves(&tree.root), |leaf| vec![leaf]);
        let active = panes.into_iter().filter_map(|leaf| {
            leaf.tabs
                .iter()
                .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
        });
        active.filter_map(shown).collect()
    }

    /// The one that takes the keyboard: the active pane's, or the view over the panes.
    pub(crate) fn code_crew_in_front(&self) -> Option<Shown<'_>> {
        if let Some(view) = &self.new_chat.quick {
            return view_shown(view);
        }
        let leaf = find_leaf(
            self.session.workspace.root(),
            &self.session.workspace.tree().active_pane_id,
        )?;
        leaf.tabs
            .iter()
            .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
            .and_then(shown)
    }

    fn code_shows_page(&self, page: &CrewTab) -> bool {
        self.code_crew_on_screen().contains(&Shown::Page(page))
    }

    /// Crew's page is on screen in Code.
    pub(crate) fn code_home_on(&self) -> bool {
        self.code_shows_page(&CrewTab::Home)
    }

    pub(crate) fn code_activity_on(&self) -> bool {
        self.code_shows_page(&CrewTab::Activity)
    }

    pub(super) fn code_hire_on(&self) -> bool {
        self.code_shows_page(&CrewTab::Hire)
    }

    /// The teammate whose About page is on screen in Code.
    pub(super) fn code_about(&self) -> Option<&str> {
        self.code_crew_on_screen()
            .into_iter()
            .find_map(|shown| match shown {
                Shown::Page(CrewTab::About { member }) => Some(member.as_str()),
                _ => None,
            })
    }

    /// Open one of Crew's pages in Code, or show it where it is open.
    pub(crate) fn open_code_page(&mut self, page: CrewTab) {
        if self.crew.mode != WorkspaceMode::Code {
            return;
        }
        log::info!("[crew] open {} in Code", page.tab_id());
        self.open_code_tab(page_tab(page));
    }

    /// Open one of Crew's pages as the control that leads to it does.
    pub(crate) fn show_code_page(&mut self, page: &CrewTab) {
        match page {
            CrewTab::Home => self.open_crew_home(),
            CrewTab::Activity => self.open_code_page(CrewTab::Activity),
            CrewTab::Hire => self.open_code_hire(Start::Job),
            // It is still on the tab that was picked there.
            CrewTab::About { member } if self.crew_ui.role.member.as_ref() == Some(member) => {
                self.open_code_page(page.clone());
            }
            CrewTab::About { member } => self.open_about_here(member),
        }
    }

    /// Back or Forward shows a tab with `open`. What it was opened over stays: the page the user
    /// comes from now is not where its arrow leads.
    pub(super) fn code_tab_again(&mut self, id: &str, open: impl FnOnce(&mut State)) {
        let from = self.crew_ui.code_tabs.from.remove(id);
        open(self);
        if let Some(from) = from {
            self.crew_ui.code_tabs.from.insert(id.to_owned(), from);
        }
    }

    pub(super) fn open_code_tab(&mut self, tab: Tab) {
        let under = match &self.new_chat.quick {
            // Its launch goes on, and the chat opens from the rail.
            Some(QuickView::Starting) => None,
            Some(view) => Some(Under::View(view.clone())),
            None => self
                .active_code_tab_id()
                .filter(|_| self.workspace_settled())
                .map(Under::Tab),
        };
        let again = match &under {
            Some(Under::Tab(id)) => id == tab.id(),
            Some(Under::View(view)) => view_shown(view) == shown(&tab),
            None => false,
        };
        let from = &mut self.crew_ui.code_tabs.from;
        match under {
            _ if again => {}
            Some(under) => {
                from.insert(tab.id().to_owned(), under);
            }
            None => {
                from.remove(tab.id());
            }
        }
        // A member's chat still on its way must not take the place of what the user opened now.
        self.crew_ui.code_open = None;
        self.leave_ssh_workspace_if_open();
        self.route = Route::Workspace;
        self.leave_quick_view("open-crew");
        match self.active_project().map(|project| project.id.clone()) {
            None => {
                self.new_chat.quick = match tab {
                    Tab::CrewGroup { group_id, .. } => Some(QuickView::Group(group_id)),
                    Tab::CrewPage { page, .. } => Some(QuickView::Crew(page)),
                    _ => None,
                }
            }
            Some(project) => {
                self.crew_ui.code_tabs.waiting = Some((project, tab));
                self.open_waiting_code_tab();
            }
        }
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
    }

    /// Open the tab that waits for its project's panes. True when there was one.
    fn open_waiting_code_tab(&mut self) -> bool {
        if !self.workspace_settled() {
            return false;
        }
        let Some((project, tab)) = self.crew_ui.code_tabs.waiting.take() else {
            return false;
        };
        // The user went to another project meanwhile.
        if self.session.workspace.project() == Some(project.as_str()) {
            match tab {
                Tab::CrewGroup { group_id, .. } => self
                    .session
                    .workspace
                    .step(Event::AddCrewGroupTab(group_id, None)),
                Tab::CrewPage { page, .. } => self
                    .session
                    .workspace
                    .step(Event::AddCrewPageTab(page, None)),
                _ => return false,
            };
        }
        true
    }

    /// Close one of Crew's tabs, or its view, and show what it was opened over.
    pub(crate) fn leave_code_tab(&mut self, id: &str) {
        self.crew_address.up = true;
        let from = self.crew_ui.code_tabs.from.remove(id);
        if id == CrewTab::Hire.tab_id() {
            self.crew_ui.code_tabs.forget_hire();
        }
        if self.new_chat.quick.as_ref().and_then(view_id).as_deref() == Some(id) {
            self.leave_quick_view("close-crew");
        } else {
            self.session.workspace.step(Event::RemoveTab(id.to_owned()));
        }
        match from {
            Some(Under::View(view)) => self.new_chat.quick = Some(view),
            Some(Under::Tab(tab)) => {
                let pane =
                    model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab);
                if let Some(pane) = pane.map(|leaf| leaf.id.clone()) {
                    self.session.workspace.select(&pane, &tab);
                }
            }
            None => {}
        }
        // A hire closes with its page.
        self.keep_hire_and_tab();
    }

    /// What the arrow of a group's page on a phone says: where [`State::leave_code_tab`] goes.
    pub(super) fn leave_code_words(&self) -> &'static str {
        let id = self.code_crew_on_phone().map(shown_id);
        let from = id.and_then(|id| self.crew_ui.code_tabs.from.get(&id));
        let under = match from {
            Some(Under::View(QuickView::Chat(_))) => return "Back to the chat",
            Some(Under::View(view)) => view_shown(view),
            Some(Under::Tab(id)) => {
                let mut tabs = leaves(self.session.workspace.root())
                    .into_iter()
                    .flat_map(|leaf| &leaf.tabs);
                let tab = tabs.find(|tab| tab.id() == id);
                if matches!(tab, Some(Tab::AgentChat { .. })) {
                    return "Back to the chat";
                }
                tab.and_then(shown)
            }
            None => None,
        };
        match under {
            Some(Shown::Group(_)) => "Back to the group",
            Some(Shown::Page(CrewTab::Home)) => "Back to Crew",
            Some(Shown::Page(CrewTab::Activity)) => "Back to Activity",
            Some(Shown::Page(CrewTab::About { .. })) => "Back to About",
            Some(Shown::Page(CrewTab::Hire)) | None => "Back to Code",
        }
    }

    /// Take every tab that `gone` picks out of the panes, in projects off screen too, and out of
    /// the view over them. How many there were.
    pub(super) fn drop_code_tabs(&mut self, gone: impl Fn(&State, Shown<'_>) -> bool) -> usize {
        let store = &self.session.workspace.store;
        let trees = std::iter::once(&store.tree).chain(store.parked_trees.values());
        let ids: Vec<String> = trees
            .flat_map(|tree| leaves(&tree.root))
            .flat_map(|leaf| &leaf.tabs)
            .filter(|tab| shown(tab).is_some_and(|shown| gone(self, shown)))
            .map(|tab| tab.id().to_owned())
            .collect();
        let view = self
            .new_chat
            .quick
            .as_ref()
            .and_then(view_shown)
            .is_some_and(|shown| gone(self, shown));
        if view {
            self.leave_quick_view("close-crew");
        }
        for id in &ids {
            self.session.workspace.step(Event::RemoveTab(id.clone()));
        }
        ids.len() + usize::from(view)
    }

    /// Close the tabs of groups that were deleted and of teammates who left, here or on another
    /// device.
    pub(super) fn close_gone_group_tabs(&mut self) {
        if !self.crew.loaded {
            return;
        }
        if self
            .crew_ui
            .groups
            .about
            .as_deref()
            .is_some_and(|id| self.group_named(id).is_none())
        {
            self.close_group_about();
        }
        let closed = self.drop_code_tabs(|s, shown| match shown {
            Shown::Group(id) => s.group_named(id).is_none(),
            Shown::Page(CrewTab::About { member }) => {
                !s.crew.members.iter().any(|m| m.id == *member)
            }
            Shown::Page(_) => false,
        });
        if closed > 0 {
            log::info!("[crew] closed {closed} tabs in Code of groups and teammates that are gone");
        }
    }

    /// The open form is Code's hire.
    pub(super) fn code_hire_form(&self) -> bool {
        self.crew_ui
            .editor
            .as_ref()
            .is_some_and(|e| e.id.is_none() && e.in_code)
    }

    /// The half-filled hire on Code's page, on screen or aside.
    pub(super) fn code_hiring(&self) -> bool {
        let ui = &self.crew_ui;
        ui.editor
            .iter()
            .chain(&ui.code_tabs.aside)
            .any(|e| e.id.is_none() && e.in_code)
    }

    /// Whether the hire page is open somewhere: in panes, in the view over them or under it, or in
    /// a project whose panes are not read yet.
    pub(super) fn hire_tab_open(&self) -> bool {
        let hire = |tab: &Tab| page_of(tab) == Some(&CrewTab::Hire);
        let store = &self.session.workspace.store;
        let read = self.session.workspace.project().filter(|project| {
            self.session.workspace.ready && self.session.sync.group_tabs_back.contains(*project)
        });
        self.new_chat.quick == Some(QuickView::Crew(CrewTab::Hire))
            || self.crew_ui.code_tabs.hire_under()
            || self
                .crew_ui
                .code_tabs
                .waiting
                .as_ref()
                .is_some_and(|(_, tab)| hire(tab))
            || std::iter::once(&store.tree)
                .chain(store.parked_trees.values())
                .flat_map(|tree| leaves(&tree.root))
                .any(|leaf| leaf.tabs.iter().any(hire))
            || self.crew.group_tabs.iter().any(|(project, places)| {
                Some(project.as_str()) != read && places.iter().any(|place| hire(&place.tab))
            })
    }

    /// The hire and its page close together, whichever goes first. A hire on its way to the host
    /// keeps its form until the answer.
    fn keep_hire_and_tab(&mut self) -> bool {
        match (self.code_hiring(), self.hire_tab_open()) {
            (true, false) => {
                let waited = self
                    .crew_ui
                    .code_tabs
                    .aside
                    .take_if(|e| e.in_code)
                    .is_some();
                let open = self
                    .crew_ui
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.id.is_none() && e.in_code && !e.saving);
                if open {
                    log::info!("[crew] the hire closed with its tab");
                    editor::close_editor(self);
                }
                waited || open
            }
            (false, true) => self.drop_hire_tab(),
            _ => false,
        }
    }

    pub(super) fn drop_hire_tab(&mut self) -> bool {
        for places in self.crew.group_tabs.values_mut() {
            places.retain(|place| page_of(&place.tab) != Some(&CrewTab::Hire));
        }
        self.crew_ui.code_tabs.forget_hire();
        self.drop_code_tabs(|_, shown| shown == Shown::Page(&CrewTab::Hire)) > 0
    }

    /// Code and Crew each keep a half-filled hire of their own, and the one of the workspace that
    /// is on screen now takes the form. An edit, and a hire on its way to the host, keep it.
    pub(super) fn sort_hires(&mut self) {
        let code = self.crew.mode == WorkspaceMode::Code;
        let ui = &mut self.crew_ui;
        if ui
            .editor
            .as_ref()
            .is_some_and(|e| e.id.is_none() && !e.saving && e.in_code != code)
        {
            std::mem::swap(&mut ui.editor, &mut ui.code_tabs.aside);
        }
        self.take_hire_back();
    }

    /// An edit of a teammate opens over Code's hire page: what is typed there waits.
    pub(super) fn put_hire_aside(&mut self) {
        if self
            .crew_ui
            .editor
            .as_ref()
            .is_some_and(|e| e.id.is_none() && e.in_code && !e.saving)
        {
            self.crew_ui.code_tabs.aside = self.crew_ui.editor.take();
        }
    }

    /// The hire of the workspace on screen is back once nothing is over it.
    pub(super) fn take_hire_back(&mut self) {
        let code = self.crew.mode == WorkspaceMode::Code;
        let ui = &mut self.crew_ui;
        if ui.editor.is_none() {
            ui.editor = ui.code_tabs.aside.take_if(|e| e.in_code == code);
        }
    }

    /// Save what was typed on an About page that is not on screen any more.
    fn about_left(&mut self) -> bool {
        let now = self.code_about().map(str::to_owned);
        if self.crew_ui.code_tabs.about == now {
            return false;
        }
        if self.crew_ui.code_tabs.about.is_some() {
            self.save_about_role();
            self.crew_ui.role.focused = false;
        }
        self.crew_ui.code_tabs.about = now;
        // The host does not say when a memory changed.
        self.crew_ui.memory.stale = true;
        true
    }

    /// What the tabs still need: panes that arrived, and a hire, a routine or words that belong to
    /// a page the user left.
    pub(crate) fn crew_code_tick(&mut self) -> bool {
        let mut changed = self.open_waiting_code_tab();
        changed |= self.keep_hire_and_tab();
        changed |= self.about_left();
        let routines = &self.crew_ui.routines;
        if self.crew.mode == WorkspaceMode::Code
            && (routines.panel.is_some() || routines.dialog.is_some())
            && !self
                .code_crew_on_screen()
                .iter()
                .any(|shown| matches!(shown, Shown::Page(page) if **page != CrewTab::Hire))
        {
            routine_panel::close(self);
            routine_dialog::put_aside(self);
            changed = true;
        }
        changed |= self.hire_reads();
        changed
    }

    /// What a phone shows of Crew in Code. It has a header of its own, with its way back.
    fn code_crew_on_phone(&self) -> Option<Shown<'_>> {
        if self.crew.mode != WorkspaceMode::Code || self.route != Route::Workspace {
            return None;
        }
        if let Some(view) = &self.new_chat.quick {
            return view_shown(view);
        }
        // The launcher lies over the tab.
        if self.session.workspace.launcher_pane()
            == Some(self.session.workspace.tree().active_pane_id.as_str())
        {
            return None;
        }
        crate::view::active_phone_tab(self).and_then(shown)
    }

    pub(crate) fn code_group_on_phone(&self) -> Option<&str> {
        match self.code_crew_on_phone()? {
            Shown::Group(id) => Some(id),
            Shown::Page(_) => None,
        }
    }

    /// Whether what a phone shows of Crew in Code draws its own header.
    pub(crate) fn code_crew_heads_phone(&self) -> bool {
        self.code_crew_on_phone().is_some_and(|shown| match shown {
            Shown::Group(id) => self.shown_group(id).is_some(),
            Shown::Page(_) => true,
        })
    }
}

/// The name of a group's or an About page's tab. The other pages have the same name always.
pub(crate) fn title(s: &State, tab: &Tab) -> Option<String> {
    match shown(tab)? {
        Shown::Group(id) => s.shown_group(id).map(|group| group.name),
        Shown::Page(CrewTab::About { member }) => s
            .crew
            .members
            .iter()
            .find(|m| m.id == *member)
            .map(|m| format!("About {}", m.name)),
        Shown::Page(_) => None,
    }
}

/// The faces of a group, or of the teammate an About page is about.
pub(crate) fn glyph(s: &State, t: &'static Tokens, tab: &Tab) -> Option<El> {
    match shown(tab)? {
        Shown::Group(_) => group_tab::glyph(s, t, tab),
        Shown::Page(CrewTab::About { member }) => {
            let m = s.crew.members.iter().find(|m| m.id == *member)?;
            Some(member_view::avatar(s, m, 16.0, Motion::Still))
        }
        Shown::Page(_) => None,
    }
}

/// The body of a Crew tab. `width` stands in for its own before its first layout.
pub(crate) fn body(
    s: &State,
    t: &'static Tokens,
    cx: &Cx<State>,
    tab: &Tab,
    width: f32,
    layer: &mut Vec<El>,
) -> Option<El> {
    let page = match shown(tab)? {
        Shown::Group(_) => return group_tab::body(s, t, cx, tab, width, layer),
        Shown::Page(page) => page,
    };
    let key = format!("{}-body", page.tab_id());
    group_tab::set_width(s, cx.layout_size(&key).map_or(width, |[w, _]| w));
    let body = page_body(s, t, page, false, layer);
    Some(
        col()
            .key(key)
            .w_full()
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(body),
    )
}

/// The view over the panes, while there is no project. `width` is the main area's.
pub(crate) fn over_panes(
    s: &State,
    t: &'static Tokens,
    width: f32,
    layer: &mut Vec<El>,
) -> Option<El> {
    match view_shown(s.new_chat.quick.as_ref()?)? {
        Shown::Group(_) => group_tab::over_panes(s, t, width, layer),
        Shown::Page(page) => {
            group_tab::set_width(s, width);
            Some(page_body(s, t, page, false, layer))
        }
    }
}

/// The name of a page over the panes and the way to close it: there is no tab to say either.
pub(crate) fn view_name(s: &State, t: &'static Tokens) -> Option<El> {
    let Some(QuickView::Crew(page)) = &s.new_chat.quick else {
        return None;
    };
    let c = &t.colors;
    let (tab, id) = (page_tab(page.clone()), page.tab_id());
    let (mark, name) = ui::workspace::tab_identity(&tab, title(s, &tab), t.dark);
    Some(shadows(
        row()
            .key("code-crew-tab")
            .h(32.0)
            .pl(10.0)
            .pr(4.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .fill(c.keycap_fill)
            .child(icon(mark, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(
                text(name.clone())
                    .font(sans(12.0, 500.0, 16.0))
                    .color(c.foreground)
                    .single_line(),
            )
            .child(
                Button::icon_only(&i::X, format!("Close {name}"), ButtonSize::IconXs)
                    .variant(ButtonVariant::Ghost)
                    .build(t)
                    .key("code-crew-close")
                    .on_press(move |s: &mut State| s.close_code_view(id)),
            ),
        &t.shadows.keycap_shadow,
    ))
}

/// A phone's screen of what Code shows of Crew.
pub(crate) fn phone(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    let page = match s.code_crew_on_phone()? {
        Shown::Group(_) => return group_tab::phone(s, t, layer),
        Shown::Page(page) => page,
    };
    // About and the hire are Crew's own pages, header and all.
    let whole = match page {
        CrewTab::About { member } => s.crew.members.iter().any(|m| m.id == *member),
        CrewTab::Hire => s.code_hire_form(),
        _ => false,
    };
    if whole {
        return Some(page_body(s, t, page, true, layer));
    }
    Some(
        col()
            .key("code-crew-page")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(phone_bar(s, t, page))
            .children((*page == CrewTab::Activity).then(|| member_view::banner(s, t, true)))
            .child(page_body(s, t, page, true, layer)),
    )
}

/// The one header of a page on a phone: the way back, its name and, for the crew, "+".
fn phone_bar(s: &State, t: &'static Tokens, page: &CrewTab) -> El {
    let name = match page {
        CrewTab::Home => "Crew",
        CrewTab::Activity => "Activity",
        CrewTab::Hire => "Hire someone",
        CrewTab::About { .. } => "About",
    };
    let id = page.tab_id();
    row()
        .key("code-crew-bar")
        .w_full()
        .h(mobile::HEADER)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            mobile::icon_button(t, &i::ARROW_LEFT, &format!("Back from {name}"))
                .key("code-crew-close")
                .on_press(move |s: &mut State| s.leave_code_tab(id)),
        )
        .child(
            text(name)
                .role("heading")
                .font(sans(16.0, 500.0, 24.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children((*page == CrewTab::Home).then(|| code_home::page_add_button(s, t)))
}

fn page_body(
    s: &State,
    t: &'static Tokens,
    page: &CrewTab,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    // The tab has the page's name, so the page has no bar of its own over it.
    let put = |page: super::page::Page| {
        if phone {
            page.phone(s, t)
        } else {
            page.bar(el()).desktop(s, t, 0.0)
        }
    };
    match page {
        CrewTab::Home => code_home_view::page(s, t, phone),
        CrewTab::Activity => put(activity::page(s, t, phone, layer)),
        // An edit of a teammate is over it for a moment.
        CrewTab::Hire if !s.code_hire_form() => el().grow(1.0),
        CrewTab::Hire if phone => hire::page(s, t, true).phone(s, t),
        CrewTab::Hire => code_hire_page::page(s, t),
        CrewTab::About { member } => match s.crew.members.iter().find(|m| m.id == *member) {
            Some(m) => {
                // Its bar says "Saved" on a phone, and the tab has no bar.
                let saved = if phone {
                    None
                } else {
                    super::about_saved::in_bar(s, t, false)
                };
                put(super::about::page(s, t, m, phone, layer))
                    .children(saved.map(|e| e.pin(None, Some(10.0), Some(24.0), None)))
            }
            None => row()
                .px(16.0)
                .py(16.0)
                .gap(8.0)
                .child(icon(&i::USER, 14.0).a11y_hidden())
                .child(
                    text("Loading crew…")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground),
                ),
        },
    }
}
