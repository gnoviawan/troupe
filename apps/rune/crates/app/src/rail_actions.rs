//! The Rail chat row menu's actions (`use-chat-row-menu-actions.ts`): open the chat in a
//! split beside the active pane, show its folder in the system file manager, copy its path.
//! "Open terminal here" is `State::open_terminal_at`.

use model::workspace::{Event as WorkspaceEvent, Position};
use rune::Tx;
use ui::overlay::ToastKind;

use crate::State;

impl State {
    /// "Open in split" (`openAgentChatPlaced(id, { paneId: activePane, zone: 'right' })`): the
    /// chat's tab opens in (or moves to) a new split right of the active pane.
    pub(crate) fn open_chat_in_split(&mut self, session_id: &str) {
        let pane = self.workspace.tree().active_pane_id.clone();
        self.open_chat_placed(session_id, &pane, Position::Right, "open-in-split");
    }

    /// `openAgentChatPlaced(id, source, { paneId, zone })`, shared by "Open in split" and a
    /// rail chat dropped on a pane: the centre takes the tab into `pane`, an edge splits it off
    /// that side. An open tab moves from the pane it is in (no duplicate); a target pane that
    /// is gone opens the chat in place. A chat of another project, or of none, does not open,
    /// and nothing is placed while the project's workspace record is still loading.
    pub(crate) fn open_chat_placed(
        &mut self,
        session_id: &str,
        pane: &str,
        position: Position,
        source: &str,
    ) {
        self.leave_ssh_workspace_if_open();
        let owner = self
            .chats
            .get(session_id)
            .and_then(|c| c.project().map(str::to_owned));
        let Some(owner) = owner else {
            log::info!("[rail] {source}: rejected placement of a chat with no project");
            self.toasts.push(
                self.now,
                ToastKind::Info,
                "A chat with no project cannot open in a pane.",
                None,
            );
            return;
        };
        self.leave_quick_view(source);
        // The open project's chat only. While a just-selected project's record loads, the tree
        // on screen is still the previous project's; that is the settled guard below, not a
        // foreign chat (once settled, the tree is the active project's).
        let active = self.active_project().map(|p| p.id.as_str());
        if active != Some(owner.as_str()) {
            log::info!("[rail] {source}: rejected placement of another project's chat");
            self.toasts.push(
                self.now,
                ToastKind::Info,
                "That chat belongs to another project.",
                None,
            );
            return;
        }
        // A tree still loading is a placeholder the loaded record replaces (`committedPaneProject`).
        if !self.workspace_settled() {
            log::info!("[rail] {source}: placement dropped: the workspace has not settled");
            return;
        }
        if model::workspace::find_leaf(self.workspace.root(), pane).is_none() {
            log::info!("[rail] {source}: target pane gone, opening in place");
            self.workspace
                .step(WorkspaceEvent::AddAgentChatTab(session_id.to_owned(), None));
            return;
        }
        // Creates the tab in the target pane, or just activates it where it already is.
        self.workspace.step(WorkspaceEvent::AddAgentChatTab(
            session_id.to_owned(),
            Some(pane.to_owned()),
        ));
        let tab = format!("chat-{session_id}");
        let Some((from, count)) =
            model::workspace::find_pane_containing_tab(self.workspace.root(), &tab)
                .map(|l| (l.id.clone(), l.tabs.len()))
        else {
            return;
        };
        if position == Position::Center {
            log::info!("[rail] {source}: chat placed in a pane");
            self.workspace
                .step(WorkspaceEvent::MoveTabToPane(tab, from, pane.to_owned()));
            return;
        }
        // The only tab of a pane cannot be split off that same pane.
        if from == pane && count < 2 {
            log::info!("[rail] {source}: the pane's only tab cannot split off it");
            return;
        }
        log::info!("[rail] {source}: chat placed in a split");
        self.workspace.step(WorkspaceEvent::MoveTabToNewSplit(
            tab,
            from,
            pane.to_owned(),
            position,
        ));
    }

    /// `onCopyPath`: the path on the clipboard, with a toast.
    pub(crate) fn copy_path(&mut self, path: &str, tx: &mut Tx) {
        tx.copy(path.to_owned());
        self.toasts
            .push(self.now, ToastKind::Success, "Path copied", Some(path));
    }

    /// `onOpenInFileExplorer`: the folder in the system file manager when the host is this
    /// machine (the desktop app on its own server); a browser, or a remote host whose folders
    /// are not here, copies the path instead (`WEB_UNSUPPORTED`).
    pub(crate) fn reveal_in_file_manager(&mut self, path: &str, tx: &mut Tx) {
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .first_run
            .config
            .as_ref()
            .is_some_and(|c| c.host_local.is_some())
        {
            if let Err(e) = open_in_file_manager(path) {
                log::warn!("[rail-chats] reveal in file manager failed: {e}");
                self.toast_error("Could not open the folder", path);
            }
            return;
        }
        self.copy_path(path, tx);
    }
}

/// Starts the system file manager on `path`.
#[cfg(not(target_arch = "wasm32"))]
fn open_in_file_manager(path: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(opener_arg(path))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{program}: {}", e.kind()))
}

/// `path` as the opener's one argument: a path that starts with `-` gets `./` in front so it
/// never reads as an option. (`xdg-open` refuses a `--` separator as an unknown option.)
#[cfg(not(target_arch = "wasm32"))]
fn opener_arg(path: &str) -> String {
    if path.starts_with('-') {
        format!("./{path}")
    } else {
        path.to_owned()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn a_dash_path_never_reads_as_an_option() {
    assert_eq!(opener_arg("/w/alpha"), "/w/alpha");
    assert_eq!(opener_arg("--help"), "./--help");
}
