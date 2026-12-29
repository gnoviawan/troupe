//! What each HTTP read on the host link is for (split from `host`).

/// What an HTTP read is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetch {
    /// `/skills` for a project folder.
    Skills(String),
    /// `/skills-index` for a project root (the chat bubble's skill chips).
    SkillIndex(String),
    /// `GET /acp/factory-key`: whether the host stores a Factory API key.
    FactoryKey,
    /// `POST /link/preview` for one bare chat URL.
    LinkPreview(String),
    /// `/fs/ls` of a folder the mention menu's Explorer shows, under a project root.
    Listing { dir: String, root: String },
    /// A mention menu's debounced `/search/file-names`, by composer and generation.
    MentionSearch {
        host: crate::composer::Host,
        id: u64,
        root: String,
    },
    /// `/host/release-notes/{version}` for the desktop What's New modal.
    ReleaseNotes,
    /// `/fs/read` of a file an editor tab opened.
    FileRead(String),
    /// `/fs/read` of a clean editor file the filesystem watch saw change.
    FileRefresh(String),
    /// `/fs/info` or `/fs/read` of a chat file link's candidate, by request.
    FileLink(u64),
    /// `/fs/write` of an editor's buffer.
    FileWrite { path: String, content: String },
    /// `/fs/read` after a write whose reply was lost: does the file hold `content`?
    FileReadBack { path: String, content: String },
    /// `/fs/ls` of a folder the explorer opened.
    ExplorerList(String),
    /// An explorer change (`/fs/write`, `/fs/mkdir`, `/fs/rename`, `/fs/delete`).
    ExplorerOp(model::explorer::Op),
    /// The explorer search's `/search/content` or `/search/file-names`.
    ExplorerSearch(model::explorer::search::Request),
    /// A `gitApi` call of a `model::git` task.
    Git(model::git::TaskId),
    /// A history read (`/git/log`, `/git/commit-detail`, `/git/commit-file-diff`).
    History(crate::git_history::HistoryFetch),
    /// A `githubApi` call of a `model::github` task.
    Github(model::github::TaskId),
    /// A GitHub hand-off's PR checkout or check-log read, before its agent starts.
    GithubHandoff(crate::github_handoff_pr::HandoffFetch),
    /// A settings route (`/host/agent-idle-window`).
    Settings(crate::settings::IdleFetch),
    /// A browser or Computer Use policy read or edit.
    Policy(crate::settings_policy::PolicyFetch),
    /// The Computer Use OS permissions check or request.
    ComuPermissions(crate::settings_comu::PermissionsFetch),
    /// A chat strip's call: Computer Use Stop or an automation suggestion route.
    Strip(crate::chat_strips::StripFetch),
    /// A Settings → Troupe Connect or Composer auto-clone call.
    TroupeConnect(crate::settings_troupe_connect::ConnectFetch),
    /// A Settings → Troupe MCP read or change.
    TroupeMcp(crate::settings_troupe_mcp::McpFetch),
    /// The host's telemetry consent, or the report of an onboarding step (`/api/telemetry`).
    Privacy(crate::privacy::PrivacyFetch),
    /// A crash or chat open times for the host's telemetry.
    ClientReport(crate::client_reports::ClientReport),
    /// `/shells`: the shells the host found.
    Shells,
    /// `/fs/read` of a project's `.env` for the project settings import, with what makes it stale.
    ProjectEnv {
        request: u64,
        project: String,
        root: String,
    },
    /// `/host/project-secrets`: store, delete, or load one project env secret.
    ProjectSecret(crate::project_secrets::SecretCall),
    /// `/worktree/parse-gitignore` for a project's worktree symlinks.
    Gitignore {
        project: String,
        why: crate::project_settings::GitignoreRead,
    },
    /// An MCP effect of the acp model on its `/mcp-servers/*` route.
    Mcp(Box<model::acp::Effect>),
    /// A web sign-in's token poll (`/mcp-servers/oauth/status`), by server URL.
    McpPoll(String),
    /// A Report a Bug collect or submit (`/log/*`).
    BugReport(crate::bug_report::Step),
    /// `POST /acp/factory-key` for the composer's inline Factory key form.
    /// Distinct from `FactoryKey`, which is the status read on `dev`.
    FactoryKeySave {
        host: crate::composer::Host,
        config_id: String,
    },
    /// A Settings → About read or save (`/server/config`, the log row's `/log/diagnostics`).
    About(crate::settings_server::AboutFetch),
    /// About's `GET /server/config`, by request generation so a superseded reply is ignored.
    AboutServerConfig(u64),
    /// A catalog read on the MCP servers page.
    Catalog(crate::mcp_catalog::CatalogFetch),
    /// An `/api/automations` route.
    Automation(crate::automations::AutoFetch),
    /// A `/canvas/*` route or `/fs/ls` for opening a project's canvas.
    Canvas(crate::canvas_host::CanvasFetch),
    /// A `/worktree/*` route of a worktree create.
    Worktree(crate::worktrees::WorktreeFetch),
    /// `/fs/browse` of the folder picker's listing, tagged with its session.
    Browse { session: u64, path: String },
    /// `/fs/ls` of a crew member's own folder, for their About page.
    CrewFolder(String),
    /// `/fs/made-file` of a folder or a list that a crew member made, by its id: the files it has.
    CrewMade(String),
    /// What Crew's viewer asks about the file it shows, by the number of the opening.
    CrewViewer(u64, crate::crew::viewer::Ask),
    /// `/fs/ls` of the new project's folder: is it empty?
    FolderEmpty(String),
    /// A step of a new project's creation run.
    NewProject(u64),
    /// An `/html-preview/*` call of an HTML file's preview.
    HtmlPreview(crate::html_preview_host::HtmlFetch),
    /// `POST /project/icon` for a project's logo, with the path it was asked for.
    ProjectIcon { project: String, path: String },
    /// `GET /health` while a socket is host-offline.
    HostHealth,
    /// `GET /health` asking a relay whether it forwards plaintext HTTP. Answered inside
    /// [`Host::fetched`]; the app never sees it.
    RelayPlaintextProbe(u64),
    /// `POST /mcp-servers/call` for a chat card, and the chat it is in.
    CardCall { session: Option<String>, call: Box<ui::markdown::CardCall> },
    /// `POST /mcp-servers/icons`, tagged with the server-list fingerprint it was asked for.
    McpIcons(String),
}
