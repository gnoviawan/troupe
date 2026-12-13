//! The half of the app state that belongs to one computer: its links, its
//! projects and chats, and the caches and views built from them. `State` holds
//! one today; a window that shows several computers holds one per computer.

use super::*;

pub struct HostSession {
    pub(crate) host: Option<Host>,
    pub(crate) device_id: String,
    pub(crate) server: String,
    pub status: Status,
    /// The tool strip's connection lamp: both sockets, and the offline probe.
    pub(crate) connection: connection::Book,
    pub(crate) remote_host: Option<model::remote::SavedHost>,
    pub(crate) remote_epoch: model::remote::ConnectivityEpoch,
    pub(crate) sync: sync::Sync,
    pub projects: projects::Model,
    pub chats: Chats,
    /// The last chat-list read failed, and no list is loaded. A thread window offers Try again.
    pub(crate) chats_list_error: bool,
    /// The visible project's panes and tabs.
    pub workspace: Workspace,
    /// The terminals: their link, sessions and cells.
    pub terms: terminal::TerminalUi,
    /// The chats the workspace shows: their transcripts and the transcript's own UI state.
    pub chat: chat::ChatUi,
    /// The composers' drafts and what their menus list.
    pub composer: composer::ComposerUi,
    /// The chat's agent-control strips and automation suggestion cards.
    pub(crate) strips: chat_strips::StripsUi,
    /// The web client's `#/c/<id>` chat route.
    pub(crate) chat_route: chat_route::ChatRouteUi,
    /// The open text files and their editor tabs.
    pub editors: ui::editor::Editors,
    pub viewers: ui::viewers::Viewers,
    pub(crate) editor_host: editor_host::EditorHost,
    pub explorer: ui::explorer::Explorer,
    pub(crate) explorer_host: explorer_host::ExplorerHost,
    pub(crate) fs_watch: fs_watch::FsWatch,
    /// Pictures for the Markdown editor preview's images.
    pub(crate) editor_images: Option<std::rc::Rc<editor_images::EditorImages>>,
    /// The HTML files' preview sessions.
    pub(crate) html_previews: html_preview_host::HtmlPreviews,
    /// The design canvases (FigCraft): per-project sessions, persistence and gateway.
    pub canvases: ui::canvas::Canvases,
    pub(crate) canvas_host: canvas_host::CanvasHost,
    /// The git cache and the Changes panel's own state.
    pub git: git::GitUi,
    /// The git history reads and the History tab's own state.
    pub history: git_history::HistoryUi,
    /// The GitHub cache and the area's own state.
    pub github: github::GithubUi,
    /// The Automations tab's reads, selection and canvases.
    pub automations: automations::AutomationsUi,
    /// The New Worktree dialog and the worktree progress ops.
    pub worktrees: worktrees::WorktreesUi,
    /// Busy refusals waiting for the user (`ProjectBusyDialog`).
    pub busy: project_busy::BusyUi,
    /// Keychain calls for project environment secrets.
    pub(crate) secrets: project_secrets::Gate,
    /// The project settings window's draft and its own fields.
    pub project_ui: project_settings::ProjectSettingsUi,
    /// The snapshots page, its dialogs and `model::snapshots`.
    pub snapshots: snapshots::SnapshotsUi,
}

/// Lets call sites reach a moved field as `state.field` while they are
/// rewritten to `state.session.field` in reviewable batches. Removed once no
/// call site needs it.
impl std::ops::Deref for State {
    type Target = HostSession;

    fn deref(&self) -> &HostSession {
        &self.session
    }
}

impl std::ops::DerefMut for State {
    fn deref_mut(&mut self) -> &mut HostSession {
        &mut self.session
    }
}
