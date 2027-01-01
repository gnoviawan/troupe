//! New chat and new tabs (`open-new-chat.ts`, `NewTabMenu.tsx`, `use-workspace-keyboard.ts`).
//! Composer-first, as React: New chat shows the agent launcher (over the pane when it has
//! tabs) with its composer focused, and the agent starts only on Send (`launch.rs`). No
//! session is created here. With no project, New chat opens the quick chat launcher in the
//! main area (`openNewQuickChat`, `QuickChatMain`).

use model::workspace::{CrewTab, Query, Reply, Tab};
use rune::Tx;

use crate::composer::Host;
use crate::{Route, State};

/// The launcher host of a quick chat: no project, a folder the host mints.
pub const QUICK: &str = "__quick_chat__";

/// What the quick chat view in the main area shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickView {
    /// The launcher of a new quick chat.
    Launcher,
    /// The quick chat Send started, while its agent spawns and its session is created: the
    /// placeholder chat `launchChat` opens on Send (`createLaunchPlaceholder`).
    Starting,
    /// A quick chat the launcher started, by session.
    Chat(String),
    /// A Crew group's conversation, by its id: with no project there are no panes for its tab.
    Group(String),
    /// One of Crew's pages, for the same reason.
    Crew(CrewTab),
}

#[derive(Default)]
pub struct NewChatUi {
    /// The quick chat view, over the workspace while set.
    pub quick: Option<QuickView>,
    /// A New chat for a project that is still coming on screen.
    pub when_shown: Option<String>,
    /// The launcher field to focus on the next poll (a caller with no `Tx`).
    pub focus: Option<String>,
}

/// The key of the launcher composer's field for `project_id` ([`QUICK`] for a quick chat).
pub fn launcher_field(project_id: &str) -> String {
    format!("{}-field", Host::Launcher(project_id.to_owned()).key())
}

impl State {
    /// `openNewChat`: the launcher for `project` (the active one when None) in `pane` (the
    /// active pane when None). No project at all opens a quick chat instead.
    pub fn open_new_chat(&mut self, project: Option<&str>, pane: Option<String>, reason: &str) {
        self.leave_ssh_workspace_if_open();
        let project = project
            .map(str::to_owned)
            .or_else(|| self.active_project().map(|p| p.id.clone()))
            .filter(|id| !id.is_empty());
        let Some(project) = project else {
            return self.open_new_quick_chat(reason);
        };
        // The launcher goes in the project tree; a quick chat on top would hide it.
        self.leave_quick_view(reason);
        self.route = Route::Workspace;
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        let shown = self.session.workspace.project() == Some(project.as_str())
            && self.active_project().map(|p| p.id.as_str()) == Some(project.as_str())
            && self.session.workspace.ready;
        if !shown {
            log::info!("[new-chat] reason={reason}: waiting for {project} to show");
            self.new_chat.when_shown = Some(project.clone());
            if self.active_project().map(|p| p.id.as_str()) != Some(project.as_str()) {
                self.select_project(&project);
            }
            return;
        }
        self.new_chat.when_shown = None;
        self.show_launcher_in(&project, pane, reason);
    }

    fn show_launcher_in(&mut self, project: &str, pane: Option<String>, reason: &str) {
        let pane = pane.unwrap_or_else(|| self.session.workspace.tree().active_pane_id.clone());
        if model::workspace::find_leaf(self.session.workspace.root(), &pane).is_none() {
            log::warn!("[new-chat] reason={reason} skipped: pane {pane} is not on screen");
            return;
        }
        self.session.workspace.show_launcher(&pane);
        self.new_chat.focus = Some(launcher_field(project));
        self.restore_launch_isolation(project);
        log::info!("[new-chat] reason={reason} opened the launcher in pane {pane} of {project}");
    }

    /// `openNewQuickChat`: the quick chat launcher in the main area, its composer focused. A
    /// launcher already on screen keeps its draft.
    pub fn open_new_quick_chat(&mut self, reason: &str) {
        self.leave_ssh_workspace_if_open();
        if self.new_chat.quick == Some(QuickView::Launcher) {
            log::info!("[new-chat] reason={reason} focused the quick chat launcher");
        } else {
            log::info!("[new-chat] reason={reason} opened the quick chat launcher");
        }
        self.new_chat.quick = Some(QuickView::Launcher);
        self.new_chat.when_shown = None;
        // A project launcher overlay stays hidden under the quick view; drop it.
        self.hide_workspace_launcher();
        self.route = Route::Workspace;
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        self.new_chat.focus = Some(launcher_field(QUICK));
    }

    /// The launcher shortcut (`newTerminal`, Ctrl+T): the launcher in the active pane, or
    /// closed when it already covers that pane.
    pub(crate) fn launcher_shortcut(&mut self) {
        let pane = self.session.workspace.tree().active_pane_id.clone();
        if self.session.workspace.tree().agent_launcher_pane_id.as_deref() == Some(pane.as_str()) && self.new_chat.quick.is_none() {
            self.hide_workspace_launcher();
            log::info!("[new-chat] shortcut closed the launcher in pane {pane}");
            return;
        }
        self.open_new_chat(None, Some(pane), "shortcut");
    }

    /// The chat `from` goes on as `to` (`followQuickLaunch`): the quick chat view goes with it when it shows `from`.
    pub(crate) fn quick_chat_follows(&mut self, from: &str, to: &str) {
        if self.new_chat.quick.as_ref() != Some(&QuickView::Chat(from.to_owned())) {
            return;
        }
        log::info!("[new-chat] the quick chat goes on as another chat; its view follows");
        self.new_chat.quick = Some(QuickView::Chat(to.to_owned()));
        self.chat_route_follows(from, to);
    }

    /// `leaveQuickChatView`: the quick chat view closes and the project view shows again. A
    /// quick launch already sent keeps going, as React's `launchChat` does: its chat opens
    /// from the rail with the first prompt delivered, so no empty quick chat is left behind.
    pub(crate) fn leave_quick_view(&mut self, reason: &str) {
        let Some(view) = self.new_chat.quick.take() else {
            return;
        };
        if matches!(view, QuickView::Launcher | QuickView::Starting) {
            // The quick launcher is dismissed: a read its Send left waiting never sends, even if
            // it opens again before the reply (in the same frame, before any tick).
            self.drop_send_reads(&crate::composer::Host::Launcher(QUICK.into()));
        }
        if view == QuickView::Starting {
            log::info!("[new-chat] reason={reason} left a starting quick chat; its launch goes on");
        }
        log::info!("[new-chat] reason={reason} left the quick chat view");
    }

    /// Escape over the launcher overlay, or over the quick chat launcher, closes it (the
    /// launcher's `dismiss`). Over a quick chat that is still starting it calls the launch
    /// off: the draft stays and the spawned agent is killed (`LaunchAbort`).
    pub(crate) fn close_launcher_overlay(&mut self) -> bool {
        match self.new_chat.quick {
            Some(QuickView::Launcher) => {
                self.leave_quick_view("agentLauncher.dismiss");
                return true;
            }
            Some(QuickView::Starting) => {
                self.cancel_launch("agentLauncher.dismiss");
                self.leave_quick_view("agentLauncher.dismiss");
                return true;
            }
            Some(QuickView::Chat(_) | QuickView::Group(_) | QuickView::Crew(_)) => return false,
            None => {}
        }
        if self.session.workspace.launcher_pane().is_none() {
            return false;
        }
        self.hide_workspace_launcher()
    }

    /// Hides the project's launcher overlay. The Sends it left waiting are dropped with it, so
    /// a reply that lands after it opens again starts nothing.
    pub(crate) fn hide_workspace_launcher(&mut self) -> bool {
        if let Some(project) = self.session.workspace.project().map(str::to_owned) {
            self.drop_send_reads(&crate::composer::Host::Launcher(project));
        }
        self.session.workspace.hide_launcher()
    }

    /// Tab cycling (`nextTerminal` / `prevTerminal`) in the active pane.
    pub(crate) fn cycle_tab(&mut self, step: i8) {
        if let Reply::TabId(Some(tab)) = model::workspace::query(&self.session.workspace.store, Query::GetNextTabId(step)) {
            let pane = self.session.workspace.tree().active_pane_id.clone();
            self.session.workspace.select(&pane, &tab);
        }
    }

    /// `closeTab`: the active tab, unless the launcher is open. A page or a group of Crew over the
    /// panes closes as one.
    pub(crate) fn close_active_tab(&mut self) {
        self.crew_hire_asks();
        if matches!(self.new_chat.quick, Some(QuickView::Group(_) | QuickView::Crew(_))) {
            if !self.ask_to_close_hire_page() {
                self.leave_quick_view("close-tab");
            }
            return;
        }
        if self.session.workspace.tree().agent_launcher_pane_id.is_some() {
            return;
        }
        if let Reply::Tab(Some(tab)) = model::workspace::query(&self.session.workspace.store, Query::GetActiveTab) {
            self.sync_terminal_close_setting();
            self.session.workspace.close(tab.id());
            // A terminal's confirm goes on the overlay stack now, not at the next poll.
            self.sync_terminal_close_setting();
        }
    }

    /// Opens a deferred New chat once its project shows, and focuses a launcher asked for by a
    /// caller with no `Tx`.
    pub(crate) fn sync_new_chat(&mut self, tx: &mut Tx) {
        if let Some(project) = self.new_chat.when_shown.clone()
            && self.session.workspace.project() == Some(project.as_str())
            && self.session.workspace.ready
        {
            self.new_chat.when_shown = None;
            self.show_launcher_in(&project, None, "deferred");
        }
        if let Some(field) = self.new_chat.focus.take() {
            tx.focus(field, true);
        }
    }

    /// What the tab bar's `+` menu offers.
    pub(crate) fn new_tab_spec(&self) -> ui::workspace::NewTab {
        let project = self.active_project();
        ui::workspace::NewTab {
            chat: project.is_some_and(|p| p.path.as_deref().is_some_and(|path| !path.is_empty())),
            switching: !self.workspace_settled(),
            chat_shortcut: self.shortcut_label("newTerminal"),
            terminal_shortcut: self.shortcut_label("worktreeOpenTerminal"),
            browser_shortcut: self.shortcut_label("newBrowserTab"),
            shells: self.shell_choices(),
            launcher_field: project.map(|p| launcher_field(&p.id)),
        }
    }

    /// True when `pane` is a leaf of the tree on screen and that tree is the selected
    /// project's (`committedPaneProject`).
    pub(crate) fn pane_committed(&self, pane: &str) -> bool {
        self.workspace_settled() && model::workspace::find_leaf(self.session.workspace.root(), pane).is_some()
    }

    /// `useWorkspaceSettled`: the tree on screen is the selected project's. False while a
    /// project switch is still loading the next project's workspace.

    pub(crate) fn workspace_settled(&self) -> bool {
        let Some(active) = self.active_project().map(|p| p.id.as_str()).filter(|id| !id.is_empty()) else {
            return true;
        };
        self.session.workspace.project() == Some(active) && self.session.workspace.ready
    }

    fn shell_choices(&self) -> ui::workspace::Shells {
        use ui::workspace::{ShellChoice, Shells};
        if self.settings_ui.shells_failed {
            return Shells::Failed;
        }
        if self.settings_ui.shells_loading {
            return Shells::Detecting;
        }
        let Some(list) = &self.settings_ui.shells else {
            return Shells::Detecting;
        };
        let wanted = self.settings.get("defaultShell").as_str().map(str::to_owned).filter(|s| !s.is_empty());
        let default = wanted
            .as_deref()
            .and_then(|w| list.iter().find(|s| s.path == w || s.name == w))
            .map(|s| s.path.clone())
            .or_else(|| self.settings_ui.shells_default.clone());
        Shells::Found(
            list.iter()
                .map(|s| ShellChoice {
                    path: s.path.clone(),
                    display_name: if s.display_name.is_empty() { s.name.clone() } else { s.display_name.clone() },
                    default: default.as_deref() == Some(s.path.as_str()),
                })
                .collect(),
        )
    }

    /// The `+` menu asked for its shells: detect them, again after a failure.
    pub(crate) fn detect_shells(&mut self) {
        if self.settings_ui.shells_failed {
            self.settings_ui.shells_failed = false;
            self.settings_ui.shells = None;
        }
        self.fetch_shells();
    }

    /// The chat tab the quick chat view shows.
    pub(crate) fn quick_chat_tab(&self) -> Option<Tab> {
        match &self.new_chat.quick {
            Some(QuickView::Chat(session_id)) => Some(Tab::AgentChat {
                // `ids::agent_chat`, which the model keeps to itself.
                id: format!("chat-{session_id}"),
                session_id: session_id.clone(),
                mount_key: None,
            }),
            _ => None,
        }
    }
}
