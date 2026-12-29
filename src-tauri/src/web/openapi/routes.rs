//! One row per method and path [`crate::web::router::router`] registers. The
//! tests next to this module fail when a registered route has no row here, or
//! a row has no registered route.

use schemars::JsonSchema;
use serde::Serialize;

use super::{ApiRoute, Reply, Tag};
use crate::acp::browser_policy::{AppPolicyView, ProjectPolicyView};
use crate::acp::catalog::{AcpCatalog, SetCatalogOptInRequest};
use crate::acp::install::{InstallOutcome, InstallRequest};
use crate::acp::mcp_probe::{McpServerConfig, ProbeResult};
use crate::automation::agents::KnownAgent;
use crate::automation::model::{ApplyOpsResult, Automation, Run, Step};
use crate::automation::service::AutomationDetail;
use crate::automation::suggest::Suggestion;
use crate::canvas::persistence::{
    CloseOutcome, DirtyOutcome, DiskOutcome, DocumentBytes, PersistenceView, Remount,
    ResolveOutcome, WriteOutcome,
};
use crate::canvas::static_server::CanvasOpenInfo;
use crate::commands::automation::SchedulePreview;
use crate::commands::search::{
    FileSearchResponse, RgInfoResponse, SearchContentCancelRequest, SearchContentRequest,
};
use crate::diagnostics::{BugReportContext, BugReportSubmitRequest, BugReportSubmitResult};
use crate::github::*;
use crate::html_preview::PreviewOpenInfo;
use crate::mcp_catalog::{
    CancelRequest, CommitRequest, CommitResult, FormReply, FormRequest, McpCatalogPage,
    McpCatalogSearchRequest, McpCatalogStatus, PlanReply, PlanRequest,
};
use crate::link_preview::LinkPreview;
use crate::mcp_server_icon::{McpServerIconsReply, McpServerIconsRequest};
use crate::project_icon::ProjectIcon;
use crate::skills::files::SkillFileEntry;
use crate::skills::{AgentSkillContent, AgentSkillSummary};
use crate::trackers::git_tracker::{
    GitCommit, GitCommitContext, GitCommitDetail, GitCommitFileDiff, GitDiffStat, GitStatusDetail,
};
use crate::telemetry::chat_opens::ChatsOpenedReport;
use crate::telemetry::{ConsentChange, OnboardingStepReport, TelemetryView};
use crate::web::acp_api::{FactoryKeySave, FactoryKeyStatus};
use crate::web::agent_reaper::AgentIdleWindowStatus;
use crate::web::automation_api as automation;
use crate::web::browser_policy_api::{self as browser_policy, ApplyAppBody, ApplyProjectBody};
use crate::web::canvas_api::{CanvasCloseRequest, CanvasOpenRequest};
use crate::web::canvas_persistence_api as canvas;
use crate::web::catalog_api::CatalogQuery;
use crate::web::comu_api::{
    ComuApplyAppBody, ComuApplyProjectBody, ComuOsPermissionsView, ComuProjectQuery,
    ComuRequestPermissionBody, ComuStopBody,
};
use crate::comu::policy::{ComuAppPolicyView, ComuProjectPolicyView};
use crate::web::troupe_mcp::api::ForgetBody;
use crate::web::troupe_mcp::control::{McpStatus, SettingsChange};
use crate::web::fs_api::{
    CopyRequest, DeleteRequest, DirectoryEntryDto, FileContentDto, FileInfoDto, GitInitRequest,
    GroupFileQuery, MadeFileQuery, MkdirRequest, PathQuery, RawQuery, RenameRequest, RequestFileQuery,
    WriteRequest,
};
use crate::web::git_api::{
    GitBranchNameRequest, GitCheckoutBranchRequest, GitCommitRequest, GitCreateBranchRequest,
    GitCwdQuery, GitCwdRequest, GitDiffRequest, GitLogRequest, GitPathRequest,
    GitStashIndexRequest, GitStashInfoDto, GitStashSaveRequest,
};
use crate::web::git_history_api::{GitCommitDetailRequest, GitCommitFileDiffRequest};
use crate::web::git_hunk_api::GitHunkRequest;
use crate::web::html_preview_api::{
    HtmlPreviewAlone, HtmlPreviewAloneRequest, HtmlPreviewCloseRequest, HtmlPreviewOpenRequest,
    HtmlPreviewUpdateRequest,
};
use crate::web::log_api::FrontendErrorRequest;
use crate::web::mcp_call_api::{McpCallReply, McpCallRequest};
use crate::web::mcp_catalog_api::{SetMcpCatalogSyncRequest, WithClient};
use crate::web::mcp_oauth_api::{
    OAuthCallbackQuery, OAuthCompleteRequest, OAuthStartRequest, OAuthStartResponse,
    OAuthStatusRequest, OAuthStatusResponse,
};
use crate::web::link_preview_api::LinkPreviewRequest;
use crate::web::project_icon_api::ProjectIconRequest;
use crate::web::project_registry::{ProjectListPayload, ProjectSummary};
use crate::web::release_notes_api::ReleaseNotes;
use crate::web::projects_api::{
    RemoveProjectQuery, SetDefaultProjectRequest, UpdateProjectRequest, UpsertProjectRequest,
};
use crate::web::router::host_routes::{HealthBody, SetAgentIdleWindowRequest};
use crate::web::router::time_limits_routes::SetAcpTimeLimitRequest;
use crate::acp::manager::TimeLimitsStatus;
use crate::web::router::server_config::{
    ServerConfigFieldErrors, ServerConfigResponse, SetupApplyResponse,
};
use crate::web::search_api::{FileNameSearchResponse, SearchFileNamesQuery};
use crate::web::server_config_file::ServerSetupAnswers;
use crate::web::skills_api::SkillsQuery;
use crate::web::worktree_api::{
    WebWorktreeEntry, WorktreeCopyIncludeRequest, WorktreeCreateRequest, WorktreePathQuery,
    WorktreeProjectPathQuery, WorktreeProjectPathRequest, WorktreeRemoveRequest,
    WorktreeSymlinksRequest,
};
use crate::web::worktree_rename_api::WorktreeRenameBranchRequest;
use crate::worktree::{
    BaseBranchInfo, BranchEntry, DirtyStatus, GitWorktreeEntry, GitignoreDir, IncludeCopyResult,
    SymlinkResult,
};
use crate::DetectedShells;

/// `POST /mcp-catalog/install/cancel` answers `data: {}`.
#[derive(Serialize, JsonSchema)]
struct EmptyObject {}

/// `POST /server/config` answers the apply result, or `200` with the
/// per-field validation verdict.
#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
#[allow(dead_code)]
enum ServerConfigApply {
    Applied(SetupApplyResponse),
    Invalid(ServerConfigFieldErrors),
}

const IMAGES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml"];
/// The distinct content types of [`crate::media_bytes::MEDIA_TYPES`], the only
/// files `/fs/raw` serves.
/// Pictures `GET /chat/image` returns.
const CHAT_IMAGE: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/avif", "image/x-icon", "image/svg+xml"];

/// Pictures as such, everything else as bytes.
const GROUP_FILE: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/avif", "image/x-icon", "image/svg+xml", "application/octet-stream"];
/// Pictures and PDFs as such, everything else as bytes. The files of a folder as JSON.
const MADE_FILE: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/avif", "image/x-icon", "application/pdf", "application/octet-stream", "application/json"];

pub(super) const MEDIA: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/bmp",
    "image/avif",
    "image/x-icon",
    "image/svg+xml",
    "video/mp4",
    "video/webm",
    "video/quicktime",
    "video/ogg",
    "application/pdf",
];
const ANY_CONTENT: &[&str] = &["*/*"];

pub static ROUTES: &[ApiRoute] = &[
    // Host
    ApiRoute::post("/api/auth/session/challenge", Tag::Host, "Create a stateless HMAC-authenticated HTTP challenge (30 second lifetime; consumed after valid device signature)").bare::<crate::web::auth::session::ChallengeReply>().errors(&[("401", "Authentication unavailable"), ("403", "Remote policy Off"), ("405", "POST required")]),
    ApiRoute::post("/api/auth/session", Tag::Host, "Exchange signed device proof for a memory-only five-minute session; live approval is required").json::<crate::web::auth::session::SessionRequest>().bare::<crate::web::auth::session::SessionReply>().errors(&[("401", "Invalid, replayed or expired proof; device pending, rejected or revoked"), ("403", "Remote policy Off"), ("405", "POST required")]),
    ApiRoute::post("/api/push/answer", Tag::Host, "Answer a permission from a push action with its signed single-use token").json::<crate::web::push::answer_api::AnswerRequest>().bare::<crate::web::push::answer_api::AnswerResponse>().error_schema::<crate::web::push::answer_api::AnswerResponse>().errors(&[("400", "Malformed request, unsupported action, or an option outside the original request"), ("401", "Invalid, expired or replayed answer token"), ("403", "Device is not approved, is revoked, may not approve, or this host or its administrator policy forbids remote writes"), ("404", "No outstanding permission for the token"), ("409", "Permission already answered; returned as a non-error success body"), ("503", "Remote device management or the permission rendezvous is unavailable")]),
    ApiRoute::get("/health", Tag::Host, "Liveness and host capabilities").bare::<HealthBody>(),
    ApiRoute::get("/openapi.json", Tag::Host, "This OpenAPI description")
        .bare::<serde_json::Map<String, serde_json::Value>>()
        .describe("The OpenAPI 3.1 document for the host's version, as JSON."),
    ApiRoute::get("/host/agent-idle-window", Tag::Host, "Idle window before an agent chat is reaped")
        .ipc::<AgentIdleWindowStatus>(),
    ApiRoute::post("/host/agent-idle-window", Tag::Host, "Override the agent idle window")
        .json::<SetAgentIdleWindowRequest>()
        .ipc::<AgentIdleWindowStatus>()
        .describe("`secs: null` clears the override. `0` is refused with `INVALID_IDLE_WINDOW`."),
    ApiRoute::get("/host/acp-time-limits", Tag::Host, "ACP time limits in force")
        .ipc::<TimeLimitsStatus>()
        .describe("Each limit has `secs` (`null` for no limit) and a `source`: `env` (an operator environment variable), `setting` (a client's saved choice) or `default`."),
    ApiRoute::post("/host/acp-time-limits", Tag::Host, "Change one ACP time limit")
        .json::<SetAcpTimeLimitRequest>()
        .ipc::<TimeLimitsStatus>()
        .describe("`secs: null` clears the saved choice. `0` or more than 366 days is refused with `INVALID_TIME_LIMIT`. A limit set by its `TROUPE_ACP_*` environment variable keeps that value and reports `source: env`."),
    ApiRoute::get("/host/release-notes/{version}", Tag::Host, "GitHub release notes for one app version")
        .ipc::<Option<ReleaseNotes>>()
        .describe("Best-effort: `data` is null when the release is missing or GitHub cannot be reached."),
    ApiRoute::get("/api/telemetry", Tag::Host, "Telemetry consent of this host")
        .ipc::<TelemetryView>()
        .describe("`disabled_by` is `env` (`DO_NOT_TRACK` or `TROUPE_TELEMETRY=off`), `ci` (a CI environment) or `config` (`telemetry.enabled: false` in `server-config.json`) when an off switch overrides every choice."),
    ApiRoute::put("/api/telemetry", Tag::Host, "Change this host's telemetry consent")
        .json::<ConsentChange>()
        .ipc::<TelemetryView>()
        .describe("Absent fields stay as they are. `noticed: true` records the one-time notice; usage stats wait for it. `reset_install_id: true` replaces the install id with a new random one and deletes unsent events that carry the old one. Turning usage off sends one final `telemetry_opted_out` event. Send the `consent_count` of the view the user acted on with a grant: the host ignores a grant of a field that was refused after it and returns the current state. A refusal always applies. `heard_from` is sent once as `acquisition_answered` when usage stats are allowed after the change; the host then keeps only that it was sent."),
    ApiRoute::post("/api/telemetry/onboarding-step", Tag::Host, "Report leaving an onboarding step")
        .json::<OnboardingStepReport>()
        .describe("Records one `onboarding_step` usage event. It is dropped unless usage stats are allowed, so before the notice nothing leaves. Any device with the host token may report; it changes no host state."),
    ApiRoute::post("/api/telemetry/chats-opened", Tag::Host, "Report how long opened chats took to show")
        .json::<ChatsOpenedReport>()
        .describe("Adds at most 50 times to today's counts of this client and its version. The counts leave as one `chat_opens_daily` usage event after the day (UTC) ends. The times are dropped unless usage stats are allowed. Any device with the host token may report."),
    ApiRoute::get("/host/browser-policy/app", Tag::BrowserPolicy, "App-wide browser policy")
        .ipc::<AppPolicyView>(),
    ApiRoute::post("/host/browser-policy/app", Tag::BrowserPolicy, "Change the app-wide browser policy")
        .json::<ApplyAppBody>()
        .ipc::<AppPolicyView>()
        .describe("A stale `expectedRevision` is refused with `revision_conflict`."),
    ApiRoute::get("/host/browser-policy/project", Tag::BrowserPolicy, "A project's browser policy")
        .query::<browser_policy::ProjectQuery>()
        .ipc::<ProjectPolicyView>(),
    ApiRoute::post("/host/browser-policy/project", Tag::BrowserPolicy, "Change a project's browser policy")
        .json::<ApplyProjectBody>()
        .ipc::<ProjectPolicyView>()
        .describe("A stale `expectedRevision` is refused with `revision_conflict`."),
    ApiRoute::get("/host/troupe-mcp", Tag::Host, "Troupe MCP settings and connected AI apps")
        .ipc::<McpStatus>()
        .describe("Settings, the desktop's local listener, the AI apps that used Troupe MCP since the host started, and their recent tool calls."),
    ApiRoute::post("/host/troupe-mcp/settings", Tag::Host, "Change the Troupe MCP settings")
        .json::<SettingsChange>()
        .ipc::<McpStatus>()
        .describe("Fields left out stay as they are. A port outside 1024 to 65526 is refused with `INVALID_PORT`. Remote peers need `--allow-remote-writes`; shared-live refuses it."),
    ApiRoute::post("/host/troupe-mcp/clients/forget", Tag::Host, "Take an AI app off the connected list")
        .json::<ForgetBody>()
        .ipc::<McpStatus>()
        .describe("The app comes back on its next call; turning Troupe MCP off is what stops it."),
    ApiRoute::get("/host/comu/policy/app", Tag::Host, "App-wide Computer Use policy")
        .ipc::<ComuAppPolicyView>(),
    ApiRoute::post("/host/comu/policy/app", Tag::Host, "Change the app-wide Computer Use policy")
        .json::<ComuApplyAppBody>()
        .ipc::<ComuAppPolicyView>()
        .describe("A stale `expectedRevision` is refused with `revision_conflict`."),
    ApiRoute::get("/host/comu/policy/project", Tag::Host, "A project's Computer Use policy")
        .query::<ComuProjectQuery>()
        .ipc::<ComuProjectPolicyView>(),
    ApiRoute::post("/host/comu/policy/project", Tag::Host, "Change a project's Computer Use policy")
        .json::<ComuApplyProjectBody>()
        .ipc::<ComuProjectPolicyView>()
        .describe("A stale `expectedRevision` is refused with `revision_conflict`."),
    ApiRoute::get("/host/comu/permissions", Tag::Host, "OS-level Computer Use permission status")
        .ipc::<ComuOsPermissionsView>(),
    ApiRoute::post("/host/comu/permissions/request", Tag::Host, "Prompt for an OS-level Computer Use permission")
        .json::<ComuRequestPermissionBody>()
        .ipc::<ComuOsPermissionsView>(),
    ApiRoute::post("/host/comu/stop", Tag::Host, "Stop Computer Use in a chat session until the next user turn")
        .json::<ComuStopBody>()
        .ipc::<bool>(),
    // Realtime
    ApiRoute::get("/ws", Tag::Realtime, "Event and request WebSocket")
        .reply(Reply::Upgrade)
        .describe("Authenticates inside the protocol after the upgrade. The message protocol is out of scope for this spec."),
    ApiRoute::get("/terminal/ws", Tag::Realtime, "Terminal I/O WebSocket")
        .reply(Reply::Upgrade)
        .describe("Authenticates inside the protocol after the upgrade. The message protocol is out of scope for this spec."),
    // Projects
    ApiRoute::get("/projects", Tag::Projects, "List projects").ipc::<ProjectListPayload>(),
    ApiRoute::post("/projects", Tag::Projects, "Add a project")
        .json::<UpsertProjectRequest>()
        .ipc::<ProjectSummary>(),
    ApiRoute::post("/projects/default", Tag::Projects, "Set the host's default project")
        .json::<SetDefaultProjectRequest>(),
    ApiRoute::put("/projects/{projectId}", Tag::Projects, "Update, archive or restore a project")
        .json::<UpdateProjectRequest>()
        .describe("Refused with `PROJECT_BUSY` while sessions or terminals are bound, unless `cascade` is set."),
    ApiRoute::delete("/projects/{projectId}", Tag::Projects, "Remove a project")
        .query::<RemoveProjectQuery>()
        .describe("Refused with `PROJECT_BUSY` while sessions or terminals are bound, unless `cascade` is set."),
    ApiRoute::get("/host/project-secrets", Tag::Host, "Read one project environment secret")
        .query::<crate::web::project_secrets_api::ProjectSecretQuery>()
        .ipc::<String>()
        .describe("The raw value from the OS keychain. The record stores `[REDACTED]` instead. A view-only peer is refused."),
    ApiRoute::put("/host/project-secrets", Tag::Host, "Store one project environment secret")
        .json::<crate::web::project_secrets_api::ProjectSecretPut>()
        .describe("Writes the OS keychain and reads the value back. `KEYRING_ERROR` means the value could not be stored or verified. A failed verification may leave the new value in the keychain."),
    ApiRoute::delete("/host/project-secrets", Tag::Host, "Delete one project environment secret")
        .query::<crate::web::project_secrets_api::ProjectSecretQuery>()
        .describe("The names are query parameters. Deleting a missing entry succeeds."),
    ApiRoute::post("/project/icon", Tag::Projects, "Resolve a project's icon")
        .json::<ProjectIconRequest>()
        .ipc::<Option<ProjectIcon>>(),
    ApiRoute::post("/link/preview", Tag::Host, "Resolve a chat link's title and favicon")
        .json::<LinkPreviewRequest>()
        .ipc::<Option<LinkPreview>>()
        .describe("Fetches only public http(s) addresses. `null` means show the plain link."),
    ApiRoute::get("/chat/image", Tag::Host, "Fetch a public https chat image")
        .query::<crate::web::chat_image_api::ImageQuery>()
        .reply(Reply::Bytes(CHAT_IMAGE))
        .describe("The web client draws the bytes. Only public https addresses are fetched, so a picture shows when its host sends no CORS headers."),
    // Files
    ApiRoute::post("/fs/mkdir", Tag::Fs, "Create a directory").json::<MkdirRequest>(),
    ApiRoute::post("/fs/write", Tag::Fs, "Write a text file")
        .json::<WriteRequest>()
        .describe("`expected` refuses the write with `PRECONDITION_FAILED` when the file changed since it was read."),
    ApiRoute::get("/fs/ls", Tag::Fs, "List a directory")
        .query::<PathQuery>()
        .ipc::<Vec<DirectoryEntryDto>>(),
    ApiRoute::get("/fs/browse", Tag::Fs, "Browse directories for a folder picker")
        .query::<PathQuery>()
        .ipc::<Vec<DirectoryEntryDto>>(),
    ApiRoute::get("/fs/read", Tag::Fs, "Read a text file")
        .query::<PathQuery>()
        .ipc::<FileContentDto>(),
    ApiRoute::get("/fs/raw", Tag::Fs, "Read a media file's raw bytes")
        .query::<RawQuery>()
        .reply(Reply::ByteWindows(MEDIA)),
    ApiRoute::get("/fs/group-file", Tag::Fs, "Read a file somebody sent to a Crew group")
        .query::<GroupFileQuery>()
        .reply(Reply::ByteWindows(GROUP_FILE))
        .describe("Only a file that a message of the group has. A picture is served as one, anything else as `application/octet-stream` to be saved."),
    ApiRoute::get("/fs/made-file", Tag::Fs, "Read a file that stands under an answer of a Crew member")
        .query::<MadeFileQuery>()
        .reply(Reply::ByteWindows(MADE_FILE))
        .describe("Only the very bytes that `mark` stands for; `409` when something else is there by now. A picture and a PDF are served as such, anything else as `application/octet-stream` to be saved. For a row that stands for many files, without `item`, the list of them as JSON."),
    ApiRoute::get("/fs/request-file", Tag::Fs, "Read a picture or PDF that a waiting Crew request would send")
        .query::<RequestFileQuery>()
        .reply(Reply::ByteWindows(MEDIA))
        .describe("Only while the request waits. The bytes are the host's own copy, which it compares with the file when the request is allowed."),
    ApiRoute::get("/fs/info", Tag::Fs, "File metadata")
        .query::<PathQuery>()
        .ipc::<FileInfoDto>(),
    ApiRoute::post("/fs/delete", Tag::Fs, "Delete a file or directory").json::<DeleteRequest>(),
    ApiRoute::post("/fs/rename", Tag::Fs, "Rename or move a file").json::<RenameRequest>(),
    ApiRoute::post("/fs/copy", Tag::Fs, "Copy a file or directory").json::<CopyRequest>(),
    ApiRoute::get("/shells", Tag::Fs, "Shells available on the host").ipc::<DetectedShells>(),
    // Git
    ApiRoute::post("/git/init", Tag::Git, "Initialize a repository").json::<GitInitRequest>(),
    ApiRoute::post("/git/status", Tag::Git, "Working-tree status")
        .json::<GitCwdRequest>()
        .ipc::<Vec<GitStatusDetail>>(),
    ApiRoute::post("/git/diff", Tag::Git, "Diff of one file")
        .json::<GitDiffRequest>()
        .ipc::<String>(),
    ApiRoute::post("/git/stage", Tag::Git, "Stage a file").json::<GitPathRequest>(),
    ApiRoute::post("/git/unstage", Tag::Git, "Unstage a file").json::<GitPathRequest>(),
    ApiRoute::post("/git/stage-hunk", Tag::Git, "Stage one hunk").json::<GitHunkRequest>(),
    ApiRoute::post("/git/unstage-hunk", Tag::Git, "Unstage one hunk").json::<GitHunkRequest>(),
    ApiRoute::post("/git/discard", Tag::Git, "Discard a file's changes").json::<GitPathRequest>(),
    ApiRoute::post("/git/log", Tag::Git, "Commit history")
        .json::<GitLogRequest>()
        .ipc::<Vec<GitCommit>>(),
    ApiRoute::post("/git/commit-detail", Tag::Git, "One commit's metadata and files")
        .json::<GitCommitDetailRequest>()
        .ipc::<GitCommitDetail>(),
    ApiRoute::post("/git/commit-file-diff", Tag::Git, "Diff of one file in a commit")
        .json::<GitCommitFileDiffRequest>()
        .ipc::<GitCommitFileDiff>(),
    ApiRoute::post("/git/commit", Tag::Git, "Commit staged changes")
        .json::<GitCommitRequest>()
        .describe("`expectedHead` refuses the commit with `PRECONDITION_FAILED` when `HEAD` moved."),
    ApiRoute::post("/git/push", Tag::Git, "Push the current branch").json::<GitCwdRequest>(),
    ApiRoute::post("/git/commit-context", Tag::Git, "Context for drafting a commit message")
        .json::<GitCwdRequest>()
        .ipc::<GitCommitContext>(),
    ApiRoute::post("/git/checkout-branch", Tag::Git, "Check out a branch")
        .json::<GitCheckoutBranchRequest>(),
    ApiRoute::post("/git/create-branch", Tag::Git, "Create and check out a branch")
        .json::<GitCreateBranchRequest>(),
    ApiRoute::post("/git/stash-save", Tag::Git, "Stash changes").json::<GitStashSaveRequest>(),
    ApiRoute::get("/git/stash-list", Tag::Git, "List stashes")
        .query::<GitCwdQuery>()
        .ipc::<Vec<GitStashInfoDto>>(),
    ApiRoute::post("/git/stash-apply", Tag::Git, "Apply a stash").json::<GitStashIndexRequest>(),
    ApiRoute::post("/git/stash-pop", Tag::Git, "Apply and drop a stash").json::<GitStashIndexRequest>(),
    ApiRoute::post("/git/stash-drop", Tag::Git, "Drop a stash").json::<GitStashIndexRequest>(),
    ApiRoute::get("/git/branch-list", Tag::Git, "List local branches")
        .query::<GitCwdQuery>()
        .ipc::<Vec<String>>(),
    ApiRoute::post("/git/branch-switch", Tag::Git, "Switch branch").json::<GitBranchNameRequest>(),
    ApiRoute::post("/git/diff-stat", Tag::Git, "Added and removed line counts")
        .json::<GitCwdRequest>()
        .ipc::<GitDiffStat>(),
    // GitHub
    ApiRoute::post("/github/context", Tag::Github, "Repository and `gh` CLI state")
        .json::<GithubContextRequest>()
        .ipc::<GithubContext>(),
    ApiRoute::post("/github/items", Tag::Github, "List issues or pull requests")
        .json::<GithubListRequest>()
        .ipc::<GithubListResult>(),
    ApiRoute::post("/github/item", Tag::Github, "One issue or pull request")
        .json::<GithubItemRequest>()
        .ipc::<GithubItemDetail>(),
    ApiRoute::post("/github/checks", Tag::Github, "A pull request's checks")
        .json::<GithubChecksRequest>()
        .ipc::<GithubChecksResult>(),
    ApiRoute::post("/github/check-log", Tag::Github, "One check's log")
        .json::<GithubCheckLogRequest>()
        .ipc::<GithubCheckLog>(),
    ApiRoute::post("/github/merge", Tag::Github, "Merge a pull request")
        .json::<GithubMergeRequest>()
        .ipc::<GithubMergeResult>(),
    ApiRoute::post("/github/comment", Tag::Github, "Comment on an issue or pull request")
        .json::<GithubCommentRequest>()
        .ipc::<GithubCommentResult>(),
    ApiRoute::post("/github/checkout-pr", Tag::Github, "Check out a pull request locally")
        .json::<GithubCheckoutPrRequest>()
        .ipc::<GithubCheckoutPrResult>(),
    ApiRoute::post("/github/repo-meta", Tag::Github, "A repository's labels and assignable users")
        .json::<GithubRepoMetaRequest>()
        .ipc::<GithubRepoMeta>(),
    ApiRoute::post("/github/create-label", Tag::Github, "Create a label")
        .json::<GithubCreateLabelRequest>()
        .ipc::<GithubCreateLabelResult>(),
    ApiRoute::post("/github/edit-item", Tag::Github, "Add or remove labels and assignees")
        .json::<GithubEditItemRequest>()
        .ipc::<GithubEditItemResult>(),
    ApiRoute::post("/github/item-state", Tag::Github, "Close or reopen an issue or pull request")
        .json::<GithubSetItemStateRequest>()
        .ipc::<GithubSetItemStateResult>(),
    // Worktrees
    ApiRoute::post("/worktree/list", Tag::Worktrees, "List a project's worktrees")
        .json::<WorktreeProjectPathRequest>()
        .ipc::<Vec<WebWorktreeEntry>>(),
    ApiRoute::post("/worktree/create", Tag::Worktrees, "Create a worktree")
        .json::<WorktreeCreateRequest>()
        .ipc::<GitWorktreeEntry>()
        .describe("With `streamProgress: true` the reply is `application/x-ndjson` instead: a `{\"type\":\"preparing\",\"progressId\"}` line, one `{\"type\":\"progress\",\"progressId\",\"line\"}` line per git output line, and last `{\"type\":\"result\",\"result\":<envelope>}`."),
    ApiRoute::post("/worktree/remove", Tag::Worktrees, "Remove a worktree").json::<WorktreeRemoveRequest>(),
    ApiRoute::get("/worktree/branches", Tag::Worktrees, "Branches to base a worktree on")
        .query::<WorktreeProjectPathQuery>()
        .ipc::<Vec<BranchEntry>>(),
    ApiRoute::get("/worktree/check-dirty", Tag::Worktrees, "Uncommitted changes in a worktree")
        .query::<WorktreePathQuery>()
        .ipc::<DirtyStatus>(),
    ApiRoute::post("/worktree/resolve-base-branch", Tag::Worktrees, "The project's base branch")
        .json::<WorktreeProjectPathRequest>()
        .ipc::<BaseBranchInfo>(),
    ApiRoute::post("/worktree/copy-include-files", Tag::Worktrees, "Copy `.worktree-include` files into a worktree")
        .json::<WorktreeCopyIncludeRequest>()
        .ipc::<IncludeCopyResult>(),
    ApiRoute::post("/worktree/rename-branch", Tag::Worktrees, "Rename a worktree's branch")
        .json::<WorktreeRenameBranchRequest>(),
    ApiRoute::post("/worktree/parse-gitignore", Tag::Worktrees, "Ignored directories worth symlinking")
        .json::<WorktreeProjectPathRequest>()
        .ipc::<Vec<GitignoreDir>>(),
    ApiRoute::post("/worktree/create-symlinks", Tag::Worktrees, "Symlink directories into a worktree")
        .json::<WorktreeSymlinksRequest>()
        .ipc::<Vec<SymlinkResult>>(),
    ApiRoute::post("/worktree/ensure-symlinks", Tag::Worktrees, "Recreate missing symlinks in a worktree")
        .json::<WorktreeSymlinksRequest>()
        .ipc::<Vec<SymlinkResult>>(),
    // Search
    ApiRoute::get("/search/rg-info", Tag::Search, "The host's ripgrep").ipc::<RgInfoResponse>(),
    ApiRoute::post("/search/content", Tag::Search, "Search file contents")
        .json::<SearchContentRequest>()
        .ipc::<FileSearchResponse>(),
    ApiRoute::get("/search/file-names", Tag::Search, "Search file names")
        .query::<SearchFileNamesQuery>()
        .ipc::<FileNameSearchResponse>(),
    ApiRoute::post("/search/cancel", Tag::Search, "Cancel a content search")
        .json::<SearchContentCancelRequest>(),
    // Skills
    ApiRoute::get("/skills", Tag::Skills, "List skills")
        .query::<SkillsQuery>()
        .ipc::<Vec<AgentSkillSummary>>(),
    ApiRoute::get("/skills/{name}", Tag::Skills, "Read one skill")
        .query::<SkillsQuery>()
        .ipc::<AgentSkillContent>(),
    ApiRoute::get("/skills-index", Tag::Skills, "Paths of every SKILL.md")
        .query::<SkillsQuery>()
        .ipc::<Vec<SkillFileEntry>>(),
    // Agents
    ApiRoute::get("/acp/catalog", Tag::Acp, "The agent catalog")
        .query::<CatalogQuery>()
        .ipc::<AcpCatalog>(),
    ApiRoute::post("/acp/catalog/opt-in", Tag::Acp, "Opt in to the remote agent catalog")
        .json::<SetCatalogOptInRequest>(),
    ApiRoute::post("/acp/install", Tag::Acp, "Install an agent from the catalog")
        .json::<InstallRequest>()
        .ipc::<InstallOutcome>(),
    ApiRoute::get("/acp/factory-key", Tag::Acp, "Whether a Factory API key is stored")
        .bare::<FactoryKeyStatus>()
        .errors(&[("403", "The host has no auth token configured.")])
        .describe("Needs a verified bearer token even on loopback."),
    ApiRoute::post("/acp/factory-key", Tag::Acp, "Store the Factory API key")
        .json::<FactoryKeySave>()
        .bare::<FactoryKeyStatus>()
        .errors(&[
            ("400", "The body is not a valid request, or the key failed validation."),
            ("403", "The host has no auth token configured, or the peer may not write (`code` says why)."),
        ])
        .describe("Needs a verified bearer token even on loopback."),
    // MCP servers
    ApiRoute::post("/mcp-servers/probe", Tag::McpServers, "Connect to an MCP server and list its tools")
        .json::<McpServerConfig>()
        .ipc::<ProbeResult>(),
    ApiRoute::post("/mcp-servers/call", Tag::McpServers, "Call one tool of a project's MCP server for a chat card")
        .json::<McpCallRequest>()
        .ipc::<McpCallReply>()
        .describe("A tool its server marks as read-only runs at once. Any other answers `NEEDS_APPROVAL` and does not run until the request comes again with `approved: true`, which a device that may not approve cannot send."),
    ApiRoute::post("/mcp-servers/icons", Tag::McpServers, "Resolve icons for MCP servers")
        .json::<McpServerIconsRequest>()
        .ipc::<McpServerIconsReply>()
        .describe("Takes each server's type, URL, catalog name and probed `serverInfo`; never its headers or env. Fetches only public https addresses, without credentials. Icons are `data:` URIs; `null` means none was found."),
    ApiRoute::post("/mcp-servers/oauth/start", Tag::McpServers, "Start an MCP OAuth flow")
        .json::<OAuthStartRequest>()
        .ipc::<OAuthStartResponse>(),
    ApiRoute::post("/mcp-servers/oauth/status", Tag::McpServers, "MCP OAuth connection status")
        .json::<OAuthStatusRequest>()
        .ipc::<OAuthStatusResponse>(),
    ApiRoute::post("/mcp-servers/oauth/disconnect", Tag::McpServers, "Forget an MCP OAuth token")
        .json::<OAuthStatusRequest>(),
    ApiRoute::post("/mcp-servers/oauth/complete", Tag::McpServers, "Finish an MCP OAuth flow from a pasted redirect address")
        .json::<OAuthCompleteRequest>()
        .describe("`callbackUrl` is the address the browser landed on after sign-in; it is never fetched. Failures answer 400 with `OAUTH_BAD_REDIRECT` (flow kept), `OAUTH_UNKNOWN_STATE` or `OAUTH_DENIED`, or 502 with `OAUTH_EXCHANGE_FAILED`."),
    ApiRoute::get("/oauth/callback", Tag::McpServers, "OAuth redirect target")
        .query::<OAuthCallbackQuery>()
        .reply(Reply::Redirect)
        .describe("The authorization server redirects the browser here; clients do not call it."),
    // MCP catalog
    ApiRoute::get("/mcp-catalog/search", Tag::McpCatalog, "Search the MCP registry")
        .query::<McpCatalogSearchRequest>()
        .ipc::<McpCatalogPage>(),
    ApiRoute::post("/mcp-catalog/install/form", Tag::McpCatalog, "The install form for a catalog server")
        .json::<FormRequest>()
        .ipc::<FormReply>(),
    ApiRoute::post("/mcp-catalog/install/plan", Tag::McpCatalog, "Plan an install from the filled form")
        .json::<WithClient<PlanRequest>>()
        .ipc::<PlanReply>(),
    ApiRoute::post("/mcp-catalog/install/commit", Tag::McpCatalog, "Commit a planned install")
        .json::<WithClient<CommitRequest>>()
        .ipc::<CommitResult>(),
    ApiRoute::post("/mcp-catalog/install/cancel", Tag::McpCatalog, "Cancel a planned install")
        .json::<WithClient<CancelRequest>>()
        .ipc::<EmptyObject>(),
    ApiRoute::get("/mcp-catalog/status", Tag::McpCatalog, "Registry sync status").ipc::<McpCatalogStatus>(),
    ApiRoute::post("/mcp-catalog/sync", Tag::McpCatalog, "Turn registry sync on or off")
        .json::<SetMcpCatalogSyncRequest>()
        .ipc::<McpCatalogStatus>(),
    ApiRoute::get("/mcp-catalog/icon/{*name}", Tag::McpCatalog, "A catalog server's cached icon")
        .reply(Reply::Bytes(IMAGES)),
    // Automations
    ApiRoute::get("/api/automations", Tag::Automations, "List a project's automations")
        .query::<automation::ProjectQuery>()
        .ipc::<Vec<Automation>>(),
    ApiRoute::post("/api/automations", Tag::Automations, "Create an automation")
        .json::<automation::CreateBody>()
        .ipc::<Automation>(),
    ApiRoute::post("/api/automations/preview-schedule", Tag::Automations, "Preview a schedule's next runs")
        .json::<automation::PreviewBody>()
        .ipc::<SchedulePreview>(),
    ApiRoute::get("/api/automations/{id}", Tag::Automations, "One automation with its graph")
        .ipc::<AutomationDetail>(),
    ApiRoute::delete("/api/automations/{id}", Tag::Automations, "Delete an automation"),
    ApiRoute::post("/api/automations/{id}/ops", Tag::Automations, "Edit an automation's graph")
        .json::<automation::OpsBody>()
        .ipc::<ApplyOpsResult>()
        .describe("A stale `base_revision` is refused with `revision_conflict` (409) and `current_revision`."),
    ApiRoute::post("/api/automations/{id}/ops/preview", Tag::Automations, "Dry-run an edit of an automation's graph")
        .json::<automation::OpsBody>()
        .ipc::<AutomationDetail>()
        .describe("Runs the checks of an edit and returns the would-be graph, issues and policy at the revision it was based on. Saves and announces nothing. A stale `base_revision` is refused with `revision_conflict` (409) and `current_revision`."),
    ApiRoute::post("/api/automations/{id}/layout", Tag::Automations, "Save canvas node positions")
        .json::<automation::LayoutBody>()
        .ipc::<Automation>()
        .describe("Keys are node ids and `trigger`; others are dropped. Does not change the revision or the approval."),
    ApiRoute::post("/api/automations/{id}/enabled", Tag::Automations, "Enable or disable an automation")
        .json::<automation::EnabledBody>()
        .ipc::<Automation>(),
    ApiRoute::post("/api/automations/{id}/approve", Tag::Automations, "Approve a revision to run")
        .json::<automation::ApproveBody>()
        .ipc::<Automation>(),
    ApiRoute::post("/api/automations/{id}/run", Tag::Automations, "Run an automation now")
        .ipc::<Run>()
        .describe("Runs the approved revision. An unapproved current revision is refused with `not_approved` (409)."),
    ApiRoute::get("/api/automations/{id}/runs", Tag::Automations, "An automation's recent runs")
        .query::<automation::RunsQuery>()
        .ipc::<Vec<Run>>(),
    ApiRoute::post("/api/automations/{id}/seen", Tag::Automations, "Mark an automation's runs seen"),
    ApiRoute::post("/api/automation-runs/{run_id}/cancel", Tag::Automations, "Cancel a run")
        .ipc::<bool>(),
    ApiRoute::get("/api/automation-runs/{run_id}/steps", Tag::Automations, "A run's steps")
        .ipc::<Vec<Step>>(),
    ApiRoute::post("/api/automation-runs/{run_id}/approval", Tag::Automations, "Approve or reject a parked approval")
        .json::<automation::ApprovalBody>()
        .ipc::<bool>(),
    ApiRoute::get("/api/automation-agents", Tag::Automations, "Agents an automation can use")
        .ipc::<Vec<KnownAgent>>(),
    ApiRoute::get("/api/automation-secrets", Tag::Automations, "Names of a project's automation secrets")
        .query::<automation::ProjectQuery>()
        .ipc::<Vec<String>>(),
    ApiRoute::put("/api/automation-secrets", Tag::Automations, "Store an automation secret")
        .json::<automation::SecretBody>(),
    ApiRoute::delete("/api/automation-secrets", Tag::Automations, "Delete an automation secret")
        .query::<automation::SecretQuery>(),
    ApiRoute::get("/api/automation-suggestions", Tag::Automations, "Suggested automations for a project")
        .query::<automation::SuggestionsQuery>()
        .ipc::<Vec<Suggestion>>(),
    ApiRoute::post("/api/automation-suggestions/match", Tag::Automations, "Match free text to a suggestion")
        .json::<automation::MatchBody>()
        .ipc::<Option<Suggestion>>(),
    ApiRoute::post("/api/automation-suggestions/dismiss", Tag::Automations, "Dismiss a suggestion")
        .json::<automation::SuggestionBody>(),
    ApiRoute::post("/api/automation-suggestions/accept", Tag::Automations, "Accept a suggestion")
        .json::<automation::SuggestionBody>(),
    // Canvas
    ApiRoute::post("/canvas/open", Tag::Canvas, "Open a canvas document")
        .json::<CanvasOpenRequest>()
        .ipc::<CanvasOpenInfo>(),
    ApiRoute::post("/canvas/close", Tag::Canvas, "Close a canvas")
        .json::<CanvasCloseRequest>()
        .ipc::<CloseOutcome>(),
    ApiRoute::post("/canvas/read-document", Tag::Canvas, "Read the document a canvas mounts")
        .json::<canvas::MountRequest>()
        .ipc::<DocumentBytes>(),
    ApiRoute::post("/canvas/document-loaded", Tag::Canvas, "Report that the editor loaded the document")
        .json::<canvas::LoadedRequest>()
        .ipc::<PersistenceView>(),
    ApiRoute::post("/canvas/dirty-changed", Tag::Canvas, "Report unsaved-changes state")
        .json::<canvas::DirtyRequest>()
        .ipc::<DirtyOutcome>(),
    ApiRoute::post("/canvas/set-visible", Tag::Canvas, "Report canvas visibility")
        .json::<canvas::VisibleRequest>(),
    ApiRoute::post("/canvas/write-snapshot", Tag::Canvas, "Save a document snapshot")
        .json::<canvas::SnapshotRequest>()
        .ipc::<WriteOutcome>(),
    ApiRoute::post("/canvas/disk-changed", Tag::Canvas, "Report that the file changed on disk")
        .json::<canvas::DiskRequest>()
        .ipc::<DiskOutcome>(),
    ApiRoute::post("/canvas/resolve-conflict", Tag::Canvas, "Resolve a disk/editor conflict")
        .json::<canvas::ResolveRequest>()
        .ipc::<ResolveOutcome>(),
    ApiRoute::post("/canvas/crashed", Tag::Canvas, "Report an editor crash and remount")
        .json::<canvas::CrashedRequest>()
        .ipc::<Remount>(),
    ApiRoute::get("/canvas/{id}", Tag::Canvas, "Canvas bundle without a token")
        .reply(Reply::Refused)
        .describe("Always answers 401: the bundle lives under `/canvas/{id}/{token}/`."),
    ApiRoute::get("/canvas/{id}/", Tag::Canvas, "Canvas bundle without a token")
        .reply(Reply::Refused)
        .describe("Always answers 401: the bundle lives under `/canvas/{id}/{token}/`."),
    ApiRoute::get("/canvas/{id}/{*rest}", Tag::Canvas, "The canvas editor bundle")
        .reply(Reply::Bytes(ANY_CONTENT))
        .describe("`rest` starts with the canvas session token from `POST /canvas/open`, which authorizes the request instead of the bearer token: a missing or wrong token answers 401, and the bare token without a trailing `/` answers 308 to the slashed form. Only `GET` and `HEAD` are served."),
    // HTML preview
    ApiRoute::post("/html-preview/open", Tag::Fs, "Open a live preview of an HTML file")
        .json::<HtmlPreviewOpenRequest>()
        .ipc::<PreviewOpenInfo>()
        .describe("Load the page from `{baseUrl}/preview/{token}/{entry}`."),
    ApiRoute::post("/html-preview/update", Tag::Fs, "Serve unsaved text as a preview's page")
        .json::<HtmlPreviewUpdateRequest>()
        .describe("The text replaces the file's contents in the preview until the session closes. At most 5 MiB."),
    ApiRoute::post("/html-preview/close", Tag::Fs, "Close an HTML preview")
        .json::<HtmlPreviewCloseRequest>(),
    ApiRoute::post("/html-preview/alone", Tag::Fs, "Get a link that opens one web page of a crew member in a browser")
        .json::<HtmlPreviewAloneRequest>()
        .ipc::<HtmlPreviewAlone>()
        .describe("Only for a row of the kind `page`, of at most 10 MiB. The link is good for ten minutes and for the first browser that opens it."),
    ApiRoute::get("/preview/{token}/", Tag::Fs, "An HTML preview's page")
        .reply(Reply::Bytes(ANY_CONTENT))
        .describe("Redirects to the page. The session token in the path authorizes the request instead of the bearer token; an unknown token answers 404."),
    ApiRoute::get("/preview/alone/{token}/", Tag::Fs, "The frame around one web page of a crew member")
        .reply(Reply::Bytes(ANY_CONTENT))
        .describe("The token of the link authorizes the request instead of the bearer token. The first browser gets a cookie; another one is answered 403, and a link that is over 404."),
    ApiRoute::get("/preview/alone/{token}/{claim}", Tag::Fs, "One web page of a crew member, alone")
        .reply(Reply::Bytes(ANY_CONTENT))
        .describe("Only for the frame that names it. The page runs its own scripts and loads nothing. 409 when the file is another one by now."),
    ApiRoute::get("/preview/{token}/{*rest}", Tag::Fs, "An HTML preview's page and the files beside it")
        .reply(Reply::Bytes(ANY_CONTENT))
        .describe("The session token in the path authorizes the request instead of the bearer token; an unknown token answers 404. Only files in the page's folder are served, of web page types, each under a sandbox `Content-Security-Policy`. Only `GET` and `HEAD` are served."),
    // Diagnostics
    ApiRoute::post("/log/frontend-error", Tag::Diagnostics, "Forward a frontend error to the host log")
        .json::<FrontendErrorRequest>()
        .describe("Also sent as an error report when the source is an uncaught error, an error boundary or a panic, and error reports are on. A panic needs `reportId` and `ageMs`: the host drops one that is older than the grant or that it already took."),
    ApiRoute::post("/log/diagnostics", Tag::Diagnostics, "Collect bug-report context")
        .ipc::<BugReportContext>(),
    ApiRoute::post("/log/report-bug", Tag::Diagnostics, "File a bug report through the host's `gh`")
        .json::<BugReportSubmitRequest>()
        .ipc::<BugReportSubmitResult>(),
    // Server admin
    ApiRoute::get("/server/devices", Tag::ServerAdmin, "List paired remote devices")
        .ipc::<Vec<troupe_protocol::ws::DevicePublic>>()
        .host_local_challenge_or_proof()
        .describe("Standalone only, direct loopback without proxy headers. Sending only `x-troupe-control-client-nonce` (without `x-troupe-control-client-proof`) issues a single-use challenge `{ serverNonce, serverProof }`; sending `x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, and `x-troupe-control-client-proof` returns the device list. The raw host-local credential is never transmitted and the bearer token alone is refused."),
    ApiRoute::post("/server/devices/approve", Tag::ServerAdmin, "Approve a pending remote device")
        .json::<crate::server_devices_control::ServerDeviceApproveBody>()
        .ipc::<troupe_protocol::ws::DevicePublic>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. No pairing approval code is needed on this owner-only control route; omitted access keeps the access requested while pairing."),
    ApiRoute::post("/server/devices/reject", Tag::ServerAdmin, "Reject a pending remote device")
        .json::<crate::server_devices_control::ServerDeviceIdBody>()
        .ipc::<crate::server_devices_control::ServerDeviceRejectedReply>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted."),
    ApiRoute::post("/server/devices/revoke", Tag::ServerAdmin, "Revoke a remote device")
        .json::<crate::server_devices_control::ServerDeviceIdBody>()
        .ipc::<crate::server_devices_control::ServerDeviceRevokedReply>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. Live sockets of the device are closed after the registry mutation commits."),
    ApiRoute::post("/server/devices/access", Tag::ServerAdmin, "Change an approved remote device's access")
        .json::<crate::server_devices_control::ServerDeviceAccessBody>()
        .ipc::<troupe_protocol::ws::DevicePublic>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. Only approved, non-revoked devices change; full control is refused while administrator policy caps remote access at view-only. Live sockets of the device reconnect with the new access."),
    ApiRoute::post("/server/devices/can-approve", Tag::ServerAdmin, "Change whether a remote device may approve agent actions")
        .json::<crate::server_devices_control::ServerDeviceCanApproveBody>()
        .ipc::<troupe_protocol::ws::DevicePublic>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. Only approved, non-revoked devices change; the setting takes effect only with full control."),
    ApiRoute::post("/server/devices/approve-code", Tag::ServerAdmin, "Approve the waiting device that shows a code")
        .json::<crate::server_devices_control::ServerDeviceApproveCodeBody>()
        .ipc::<troupe_protocol::ws::DevicePublic>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. Approves the one pending device, or the one device asking to make changes, whose open six-digit code matches, checked like `devices.approve`. No match answers `DEVICE_APPROVAL_CODE_INVALID`; two matches answer `DEVICE_APPROVAL_CODE_AMBIGUOUS`."),
    ApiRoute::get("/server/devices/approval", Tag::ServerAdmin, "Read Require approval for new devices")
        .ipc::<crate::server_devices_control::ServerDeviceApprovalSetting>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted."),
    ApiRoute::post("/server/devices/approval", Tag::ServerAdmin, "Change Require approval for new devices")
        .json::<crate::server_devices_control::ServerDeviceApprovalSetting>()
        .ipc::<crate::server_devices_control::ServerDeviceApprovalSetting>()
        .host_local()
        .describe("Standalone only; requires direct-loopback mutual HMAC challenge-response headers (`x-troupe-control-client-nonce`, `x-troupe-control-server-nonce`, `x-troupe-control-client-proof`). The raw host-local credential is never transmitted. Off: a device signed in to the owner's Troupe Connect account gets full access at once. On: new devices wait for approval."),
    ApiRoute::post("/server/tunnel", Tag::ServerAdmin, "Save and start the public tunnel")
        .json::<crate::remote::TunnelMode>()
        .ipc::<crate::web::listeners_api::ListenersStatus>()
        .describe("Standalone only. TunnelMode is tagged by mode: quick, named (tunnelId, credentialsFile, hostname), external (url), or managed (no fields: the host resolves the Troupe Connect address and clears any saved override). Requires the host-local credential from a direct loopback connection; administrator policy can refuse the change."),
    ApiRoute::post("/server/tunnel/share", Tag::ServerAdmin, "Read the privileged tunnel share URL")
        .ipc::<crate::web::listeners_api::ListenersStatus>()
        .describe("Standalone only. Returns the auxiliary listener share URL including its bearer fragment. Requires direct loopback host-local proof and unrestricted administrator policy, exactly like tunnel administration."),
    ApiRoute::post("/server/remote-writes", Tag::ServerAdmin, "Change the host-wide Allow full control setting")
        .json::<crate::web::router::server_config::RemoteWritesBody>()
        .ipc::<crate::web::router::server_config::TunnelStatusRead>()
        .describe("Standalone only. Sets whether remote and Troupe Connect devices may make changes, live and saved for the next start. Requires the host-local credential from a direct loopback connection, like tunnel administration; administrator policy can refuse the change. Answers the non-secret tunnel status with the new `remoteWrites`."),
    ApiRoute::post("/server/device-approval", Tag::ServerAdmin, "Change Require approval for new devices")
        .json::<crate::web::router::server_config::DeviceApprovalSetting>()
        .ipc::<crate::web::router::server_config::DeviceApprovalSetting>()
        .describe("Standalone only. Off: a device signed in to the owner's Troupe Connect account gets full access at once. On: new devices wait for approval. Live and saved. Requires the host-local credential from a direct loopback connection, like `POST /server/remote-writes`; administrator policy can refuse the change."),
    ApiRoute::post("/server/tunnel/status", Tag::ServerAdmin, "Read the public tunnel state")
        .ipc::<crate::web::router::server_config::TunnelStatusRead>()
        .describe("Standalone only. Returns the selected mode, the bare public URL without any bearer-token fragment, and whether the tunnel is running. Any read-authorized client may poll it."),
    ApiRoute::get("/server/config", Tag::ServerAdmin, "The running server's configuration")
        .ipc::<ServerConfigResponse>()
        .describe("Standalone `troupe-server` only."),
    ApiRoute::post("/server/config", Tag::ServerAdmin, "Reconfigure and restart the server")
        .json::<ServerSetupAnswers>()
        .ipc::<ServerConfigApply>()
        .describe("Standalone `troupe-server` only. Invalid answers come back as `ok: false` with `fieldErrors`. On success the server restarts: reconnect to `host:port` with `webAuthToken`. A host without a token needs a loopback `Origin` header (`403 SERVER_CONFIG_LOCAL_ORIGIN_REQUIRED`). A second apply while a restart is pending answers `409 SERVER_CONFIG_APPLY_IN_PROGRESS`."),
    // Troupe Connect
    ApiRoute::get("/connect/status", Tag::Host, "Read the host's Troupe Connect link status")
        .ipc::<troupe_protocol::ws::ConnectLinkStatus>(),
    ApiRoute::post("/connect/link", Tag::Host, "Link this host to a Troupe Connect account")
        .json::<crate::web::connect_api::ConnectLinkHttpRequest>()
        .ipc::<troupe_protocol::ws::ConnectLinkStatus>(),
    ApiRoute::post("/connect/settings", Tag::Host, "Update Troupe Connect settings for this host")
        .json::<crate::remote::connect_service::UpdateConnectSettingsInput>()
        .ipc::<troupe_protocol::ws::ConnectLinkStatus>(),
    ApiRoute::post("/connect/unlink", Tag::Host, "Unlink this host from Troupe Connect")
        .ipc::<troupe_protocol::ws::ConnectLinkStatus>(),
    ApiRoute::post("/github/repos", Tag::Github, "List GitHub repositories accessible on this host")
        .ipc::<troupe_protocol::ws::GithubReposReply>(),
    ApiRoute::post("/projects/ensure-repo", Tag::Projects, "Clone or attach a GitHub repository into the workspace")
        .json::<troupe_protocol::ws::EnsureGithubRepoRequest>()
        .ipc::<troupe_protocol::ws::EnsureGithubRepoReply>(),
];

