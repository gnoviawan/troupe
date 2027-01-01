//! HTTP handlers for the minimal filesystem / git / shell ops the web/remote
//! project-creation flow needs (Story: Web/remote project creation).
//!
//! These routes mirror the existing `IpcResult<T>` contract (`{ success, data?
//! }` on success, `{ success: false, error, code }` on app failure) over HTTP,
//! returning HTTP 200 for both success AND app-level failures — matching how
//! the Tauri commands already wrap errors into `IpcResult` rather than using
//! HTTP status codes for app errors. Only transport/parse failures become
//! non-200 (the renderer client maps those to `code: "NETWORK_ERROR"`).
//!
//! Reuses existing Rust logic — no new fs/git/shell implementation:
//! - `std::fs::create_dir_all` / `write` / `read_dir` wrapped in
//!   `spawn_blocking` (matches `git_init`'s blocking-thread pattern).
//! - `GitTracker::run_git_command(&cwd, &["init"])` for git init.
//! - `crate::detect_shells` for shell detection.

use std::fs;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};

use axum::{
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};

mod entry;
mod group_file;
mod made_file;
mod media_raw;
mod precondition;
mod request_file;
pub use group_file::{group_file, GroupFileQuery};
pub use made_file::{made_file, MadeFileQuery};
pub use media_raw::{raw, RawQuery};
pub use request_file::{request_file, RequestFileQuery};
pub(crate) use precondition::Expected;
pub(crate) use precondition::{sha256_hex, write_checked, write_unchecked, CheckedWrite};

use crate::trackers::git_tracker::GitTracker;
use crate::web::capabilities::{names_a_proxy, WriteDecision, WriteFlags};
use crate::web::command_ledger::{fingerprint_of, no_entity, run_http, COMMAND_ID_HEADER};
use crate::web::ws::AppState;

/// HTTP response body mirroring the renderer-side `IpcResult<T>` shape
/// (`{ success: true, data }` | `{ success: false, error, code }`). Serialized
/// with `serde(rename_all = "camelCase")` so field names match the TS contract
/// exactly (`modifiedAt`, `displayName`). `Deserialize` is derived so the
/// route tests can round-trip the body.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcBody<T> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// `"in_progress"` on a same-`commandId` resend that arrived while the
    /// first run is still going: the command is neither done nor failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<String>,
}

impl<T> IpcBody<T> {
    pub(super) fn ok(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            code: None,
            receipt: None,
        }
    }

    pub(super) fn err(error: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
            receipt: None,
        }
    }
}

/// A directory entry returned by `/fs/ls` and `/fs/browse`. Mirrors the shared
/// TS `DirectoryEntry` interface (`src/shared/types/filesystem.types.ts`):
/// `{ name, path, type, extension, size, modifiedAt, ignored? }`.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryEntryDto {
    pub name: String,
    pub path: String,
    pub r#type: String,
    pub extension: Option<String>,
    pub size: u64,
    pub modified_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored: Option<bool>,
}

/// `POST /fs/mkdir` body: `{ "path": "C:/proj/foo" }`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MkdirRequest {
    pub path: String,
}

/// `POST /fs/write` body: `{ "path": ".../README.md", "content": "...",
/// "expected"?: { "sha256": "<hex>" } | "absent" }`. `expected` makes the
/// write conditional on the file still being what the caller read
/// (`PRECONDITION_FAILED` otherwise; see [`precondition`]).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(description = r#"`POST /fs/write` body. `expected` makes the write conditional on the file still being what the caller read: `{ "sha256": "<hex>" }` for its content hash, or `"absent"` when it must not exist yet. A mismatch is refused with `PRECONDITION_FAILED`."#)]
pub struct WriteRequest {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub expected: Option<Expected>,
}

/// `GET /fs/ls?path=...` and `GET /fs/browse?path=...` query.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PathQuery {
    pub path: String,
}

/// `POST /git/init` body: `{ "cwd": "..." }`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GitInitRequest {
    pub cwd: String,
}

/// Mirrors the renderer's `MAX_FILE_SIZE` (1 MiB). `/fs/read` refuses files
/// larger than this with `code: "FILE_TOO_LARGE"` BEFORE reading or
/// transferring the content, matching the desktop facade's size guard.
const MAX_FILE_SIZE: u64 = 1024 * 1024;

/// `GET /fs/read?path=...` response body (one item). Mirrors the shared TS
/// `FileContent` contract (`{ content, encoding, size, modifiedAt,
/// contentHash }`) used by the renderer's `filesystemApi.readFile` / editor
/// store. `contentHash` is the sha256 hex of the bytes read: the value a later
/// `/fs/write` names in `expected.sha256`.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileContentDto {
    pub content: String,
    pub encoding: String,
    pub size: u64,
    pub modified_at: u64,
    pub content_hash: String,
}

/// `GET /fs/info?path=...` response body. Mirrors the shared TS `FileInfo`
/// contract (`{ path, size, modifiedAt, type, isReadOnly, isBinary }`) used by
/// the renderer's `filesystemApi.getFileInfo`. `type` is `"file"` or
/// `"directory"` (serialized as-is, matching the `r#type` field name). The
/// desktop facade sets `isReadOnly: false` (Tauri plugin-fs does not expose
/// it); the web route reports the real `metadata.permissions().readonly()`.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileInfoDto {
    pub path: String,
    pub size: u64,
    pub modified_at: u64,
    pub r#type: String,
    pub is_read_only: bool,
    pub is_binary: bool,
}

/// `POST /fs/delete` body: `{ "path": "...", "recursive": true? }`.
/// `recursive` defaults to `false`; directories require it to be `true`
/// (mirrors `@tauri-apps/plugin-fs` `remove` semantics).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteRequest {
    pub path: String,
    pub recursive: Option<bool>,
}

/// `POST /fs/rename` body: `{ "from": "...", "to": "..." }`. Both endpoints
/// are resolved via `resolve_request_path` (rejects `..`, canonicalizes; no
/// `project_root` containment — intentional breadth per ADR-007).
/// Loopback-guarded (`check_local_only`, `FORBIDDEN`).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(description = r#"`POST /fs/rename` body. Both paths are resolved on the host and may not contain `..`; they need not lie inside a registered project. Accepted from loopback peers only, unless the server runs with `--allow-remote-writes`."#)]
pub struct RenameRequest {
    pub from: String,
    pub to: String,
}

/// `POST /fs/copy` body: `{ "from": "...", "to": "..." }`. Copies a single
/// file (matches the desktop `copyFile` which uses `@tauri-apps/plugin-fs`
/// `copyFile` — directories error with `COPY_ERROR`).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CopyRequest {
    pub from: String,
    pub to: String,
}

// Names commonly git-ignored; entries matching these are surfaced with
// `ignored: true` (shown dimmed in the tree, same as the Tauri path).
const ALWAYS_IGNORE: &[&str] = &[
    "node_modules",
    ".git",
    ".next",
    ".cache",
    ".turbo",
    "dist",
    "build",
    ".output",
    ".nuxt",
    ".svelte-kit",
    "__pycache__",
    ".pytest_cache",
    "venv",
    ".env",
    "coverage",
    ".nyc_output",
];

fn should_ignore(name: &str) -> bool {
    ALWAYS_IGNORE.contains(&name)
}

/// HTTP adapter over the shared write predicate
/// ([`crate::web::capabilities::write_decision`]) — the one guard every
/// host-state write route uses (fs, git, workspace, projects, MCP, OAuth,
/// search cancel, canvas, …). Returns `None` when the peer may write, or
/// `Some(IpcBody::err(...))` with `code: "FORBIDDEN"` when it may not (shared
/// -live deployment mode denies all writes; otherwise a non-loopback peer needs
/// `--allow-remote-writes`). Matches the 200+IpcResult convention (200 with the
/// IpcResult error) so the renderer maps it to a uniform failure body. The
/// same predicate is evaluated once per WebSocket connection at `authenticate`
/// to decide its capabilities.
///
/// Scope note (ADR-007): loopback peers keep the `/fs/*` breadth. They resolve
/// any absolute path (only `..` traversal is rejected), so the directory picker
/// and the editor can navigate outside the project. A non-loopback peer admitted
/// via `allow_remote_writes` is confined on the write routes (`mkdir`, `write`,
/// `delete`, `rename`, `copy`) to the registered project roots by
/// `ensure_remote_within_project_root`. The read and browse routes stay
/// unconfined for every peer.
pub(super) fn check_local_only<T>(
    peer: SocketAddr,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    route: &str,
) -> Option<IpcBody<T>> {
    check_local_only_with_policy(
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        crate::web::host_policy::current(),
        route,
    )
}

fn check_local_only_with_policy<T>(
    peer: SocketAddr,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
    route: &str,
) -> Option<IpcBody<T>> {
    check_local_only_with_policy_and_proof(
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        remote_policy,
        false,
        route,
    )
}

/// Whether this HTTP request proved the host-local credential by the same rule
/// the socket carriers use: the host is token-gated, the peer is a direct
/// loopback connection (no proxy headers), and shared-live writes are not
/// denied. The comparison itself is constant-time inside
/// `WebAuth::accepts_host_local`.
pub(crate) fn host_local_http_proof(
    peer: SocketAddr,
    headers: &HeaderMap,
    state: &AppState,
) -> bool {
    peer.ip().is_loopback()
        && !state.shared_live_writes_denied
        && !names_a_proxy(headers)
        && state.web_auth.as_ref().is_some_and(|gate| {
            headers
                .get(troupe_protocol::HOST_LOCAL_HEADER)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|presented| gate.accepts_host_local(presented))
        })
}

fn check_local_only_with_policy_and_headers<T>(
    peer: SocketAddr,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
    state: &AppState,
    headers: &HeaderMap,
    route: &str,
) -> Option<IpcBody<T>> {
    check_local_only_with_policy_and_proof(
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        remote_policy,
        host_local_http_proof(peer, headers, state),
        route,
    )
}

fn check_local_only_with_headers<T>(
    peer: SocketAddr,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    state: &AppState,
    headers: &HeaderMap,
    route: &str,
) -> Option<IpcBody<T>> {
    check_local_only_with_policy_and_headers(
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        crate::web::host_policy::current(),
        state,
        headers,
        route,
    )
}

pub(crate) fn check_local_only_with_policy_and_proof<T>(
    peer: SocketAddr,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
    host_local_proof: bool,
    route: &str,
) -> Option<IpcBody<T>> {
    let decision = crate::web::capabilities::write_decision_with_policy(
        peer,
        WriteFlags {
            allow_remote_writes,
            shared_live_writes_denied,
        },
        remote_policy,
        host_local_proof,
    );
    // Durable boundary log (AGENTS.md): refusals, and non-loopback peers
    // ADMITTED by the operator opt-in (the security-relevant event).
    // Loopback admissions are routine and not logged (high volume). No
    // request bodies or secrets are logged — only peer, route, decision.
    match decision {
        WriteDecision::Allowed => {}
        WriteDecision::AdmittedByOptIn => tracing::warn!(
            target: "termul::web::fs_api",
            route = route,
            peer = %peer,
            "remote-write guard ADMITTED (--allow-remote-writes)",
        ),
        WriteDecision::DeniedSharedLive
        | WriteDecision::DeniedRemotePeer
        | WriteDecision::DeniedAdminPolicy => tracing::warn!(
            target: "termul::web::fs_api",
            route = route,
            peer = %peer,
            reason = ?decision,
            "remote-write guard REFUSED",
        ),
    }
    decision
        .refusal_message(peer)
        .map(|message| IpcBody::<T>::err(message, "FORBIDDEN"))
}

/// Containment check for remote peers admitted via `--allow-remote-writes`.
/// Loopback callers keep the ADR-007 breadth (any path); a non-loopback peer
/// admitted by the opt-in is confined to the registered project roots
/// (inside ANY registered, non-archived project). Returns `Some(IpcBody::err(...))` with
/// `OUTSIDE_PROJECT_ROOT` when the remote peer targets a path outside the
/// boundary; `None` otherwise (loopback, or remote-within-boundary).
/// `resolved` must already be canonicalized by `resolve_request_path`.
pub(super) fn ensure_remote_within_project_root<T>(
    resolved: &Path,
    peer: SocketAddr,
    state: &AppState,
) -> Option<IpcBody<T>> {
    if peer.ip().is_loopback() {
        return None;
    }
    crate::web::git_api::ensure_within_project_boundary::<T>(resolved, &state.registry)
}

fn ensure_remote_within_project_or_scaffolding_root<T>(
    resolved: &Path,
    peer: SocketAddr,
    state: &AppState,
) -> Option<IpcBody<T>> {
    if peer.ip().is_loopback() {
        return None;
    }
    if crate::web::connect_api::is_within_linked_connect_scaffolding_workspace(state, resolved) {
        return None;
    }
    crate::web::git_api::ensure_within_project_boundary::<T>(resolved, &state.registry)
}

fn link_error(error: std::io::Error) -> (String, &'static str) {
    (format!("failed to resolve a link: {error}"), "READ_ERROR")
}

/// Where a write to `resolved` lands. `resolve_request_path` keeps a dangling
/// symlink leaf as is, but the write follows it (`precondition::resolve_symlink`),
/// so containment and credential checks must see the link's target.
///
/// The link target comes from the filesystem, not the request, so a `..` in
/// it is not request traversal: resolve it the way the kernel will, by
/// canonicalizing its deepest existing ancestor (which applies `..` after the
/// preceding components) and re-attaching the missing tail.
///
/// A destination that is a host credential (`web::host_secrets`) is refused
/// with `FORBIDDEN` for every peer, loopback included: a project link to an
/// absent credential file must not let a write create it.
pub(crate) fn resolve_write_destination(resolved: &Path) -> Result<PathBuf, (String, &'static str)> {
    let target = precondition::resolve_symlink(resolved).map_err(link_error)?;
    if target.as_path() == resolved {
        return Ok(target);
    }
    let destination = resolve_existing_ancestor(&target)?;
    if crate::web::host_secrets::snapshot().covers(&destination) {
        tracing::warn!("[Security] a file write through a link to a host credential was refused");
        return Err((
            "this path holds a host credential and is not served".to_string(),
            "FORBIDDEN",
        ));
    }
    Ok(destination)
}

/// Canonicalize the deepest existing ancestor of `path` and re-attach the
/// missing tail. `..` and `.` may appear in the existing part (the kernel
/// resolves them); the missing tail must be plain names, because the write
/// could not create a path through a missing `..` either.
fn resolve_existing_ancestor(path: &Path) -> Result<PathBuf, (String, &'static str)> {
    let mut existing = path.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        match existing.components().next_back() {
            Some(Component::Normal(name)) => {
                tail.push(name.to_os_string());
                existing.pop();
            }
            _ => {
                return Err((
                    format!("cannot resolve write destination '{}'", path.display()),
                    "PATH_TRAVERSAL",
                ));
            }
        }
    }
    let mut out = existing.canonicalize().map_err(|e| {
        (
            format!("failed to resolve path '{}': {e}", path.display()),
            "READ_ERROR",
        )
    })?;
    for name in tail.iter().rev() {
        out.push(name);
    }
    Ok(out)
}

/// Return the file extension (including the leading dot) or `None` for files
/// without one. Matches `getExtension` in `tauri-filesystem-api.ts` exactly:
/// for a leading-dot file like `.gitignore` the dot is at index 0, and the
/// desktop impl returns the whole name (`.gitignore`) — we mirror that here
/// (rather than returning `None` for `idx == 0`) so the two paths agree.
fn get_extension(name: &str) -> Option<String> {
    let idx = name.rfind('.')?;
    Some(name[idx..].to_string())
}

/// Resolve a request path to a canonicalized form suitable for the actual
/// filesystem call.
///
/// Rejects:
/// - Any path containing a `..` component (explicit traversal) with
///   `code: "PATH_TRAVERSAL"`.
///
/// On success, returns the resolved path that the caller must use for the
/// subsequent filesystem operation. The returned value is:
/// - The canonicalized path, when the requested path exists (so any
///   symlinks in its components are already resolved by the OS).
/// - `canonical_parent.join(leaf)`, when the requested path does not exist
///   yet (e.g. `mkdir`, `write`). The parent is canonicalized (symlinks
///   resolved); the leaf is appended verbatim so the path the caller
///   actually creates matches what it asked for.
///
/// The project-root prefix-containment check that previously lived here was
/// removed by explicit decision (spec-remove-web-fs-path-jail) so that any
/// absolute path the client requests is resolved and served. This is the
/// intentional `/fs/*` breadth policy (ADR-007): browse/read routes
/// (`ls`/`browse`/`read`) are deliberately broader than `project_root` for
/// desktop parity, the directory picker, and editor reads; the OPERATION
/// routes (`/git/*`, `/skills`, `/search/content`) are confined separately
/// via `git_api::ensure_within_project_boundary` (accepts the default
/// `project_root` or any registered, non-archived project root; rejects
/// with `OUTSIDE_PROJECT_ROOT`). `/fs/*` writes (`mkdir`/`write`/`delete`/
/// `rename`/`copy`) and `/fs/info` are loopback-guarded (`check_local_only`,
/// `FORBIDDEN`). The retained guards here are: `..`-component rejection
/// (defense-in-depth) and path canonicalization / ancestor-walking (symlink
/// resolution + non-existing tail re-attach for `mkdir`/`write`).
///
/// Notes:
/// - This is intentionally separate from the existing
///   `path_validation::validate_search_path` because that helper requires the
///   search path to exist (it short-circuits on `!exists()`); the fs_api
///   routes also create new paths (`mkdir`, `write`), which need a different
///   shape that tolerates non-existing targets.
pub(crate) fn resolve_request_path(path: &Path) -> Result<PathBuf, (String, &'static str)> {
    // 1) Reject explicit `..` traversal components. This is a fast, cheap
    //    pre-filter that catches the obvious attack without needing a real
    //    filesystem call. Any `Component::ParentDir` is rejected regardless
    //    of position — a path with a `..` anywhere is treated as an
    //    attempted traversal. A directory name like `foo..bar` (legitimate,
    //    see `path_validation::tests::test_accepts_directory_name_containing_double_dots`)
    //    is NOT a `Component::ParentDir` because it is a single path
    //    segment; it survives this check and is then caught or accepted by
    //    the canonicalize+`starts_with` check below.
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err((
            format!(
                "path traversal: '..' component in request path '{}'",
                path.display()
            ),
            "PATH_TRAVERSAL",
        ));
    }
    // Rebuild the path from its components into a fresh PathBuf. This
    // breaks the CodeQL taint flow from the raw user-provided `&Path`
    // parameter to the `exists()`/`canonicalize()` calls below: the
    // component iterator yields only `Normal`, `RootDir`, and `CurDir`
    // variants (ParentDir was rejected above), so the rebuilt path is
    // provably free of traversal components.
    let path: PathBuf = path.components().collect();
    // 2) Resolve the request path. We canonicalize the path when it exists
    //    (covers symlink resolution); when it does NOT exist (e.g. the
    //    renderer is asking us to create it), we canonicalize the nearest
    //    existing ancestor and re-attach the non-existing tail so the
    //    returned path matches what the caller will actually create. Both
    //    forms return a path the caller can pass straight into
    //    `fs::create_dir_all`, `fs::write`, or `list_dir` without
    //    re-deriving it from the raw client string.
    let safe_path = if path.exists() {
        path.canonicalize().map_err(|e| {
            (
                format!("failed to resolve path '{}': {e}", path.display()),
                "READ_ERROR",
            )
        })?
    } else {
        // Walk up until we find an existing ancestor. The path itself
        // cannot canonicalize because it does not exist yet. We track how
        // many `parent()` steps we took so we can re-attach the
        // non-existing tail to the canonicalized ancestor afterwards.
        let mut ancestor = path.to_path_buf();
        let mut depth_walked: usize = 0;
        let canonical_parent = loop {
            let Some(parent) = ancestor.parent() else {
                return Err((
                    format!("path '{}' has no existing ancestor", path.display()),
                    "READ_ERROR",
                ));
            };
            if parent.as_os_str().is_empty() {
                return Err((
                    format!("path '{}' has no existing ancestor", path.display()),
                    "READ_ERROR",
                ));
            }
            if parent.exists() {
                let canonical = parent.canonicalize().map_err(|e| {
                    (
                        format!("failed to resolve parent of '{}': {e}", path.display()),
                        "READ_ERROR",
                    )
                })?;
                break canonical;
            }
            ancestor = parent.to_path_buf();
            depth_walked += 1;
        };
        // Re-attach the non-existing tail. `path` had `depth_walked` more
        // parents than the canonicalized ancestor, so its last
        // `depth_walked + 1` components (ancestor is the parent of
        // something that had those N+1 components) form the tail. We
        // re-build the tail from the original `path` so the caller sees
        // exactly what it asked for (no canonicalization of the leaf
        // name, which is correct: leaf names cannot themselves
        // canonicalize to a different path on most filesystems).
        let tail: std::path::PathBuf = path
            .components()
            .rev()
            .take(depth_walked + 1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if tail.as_os_str().is_empty() {
            canonical_parent
        } else {
            canonical_parent.join(&tail)
        }
    };

    // 3) Host credentials (`web::host_secrets`) are never read, written,
    //    listed or moved through a file route.
    if crate::web::host_secrets::snapshot().covers(&safe_path) {
        tracing::warn!("[Security] a file route refused a host credential path");
        return Err((
            "this path holds a host credential and is not served".to_string(),
            "FORBIDDEN",
        ));
    }

    Ok(safe_path)
}

/// A Windows path as the user writes it: `canonicalize()` there returns the verbatim form
/// (`\\?\C:\work`, `\\?\UNC\server\share`), which pickers and project roots must not
/// show. Drops the prefix the way `dunce::simplified` does for drive and UNC paths; any other
/// path (every Unix path) comes back unchanged.
pub(crate) fn without_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return rest.to_owned();
        }
    }
    path.to_owned()
}

/// Build a `DirectoryEntryDto` from a directory entry path + optional
/// metadata. Falls back to conservative defaults (`size: 0`,
/// `modified_at: 0`, type inferred from `file_type()` when available else
/// `file`) when metadata cannot be read — the tree tolerates missing stats.
/// This mirrors the desktop path (`tauri-filesystem-api.ts:206-218`) which
/// stats per-entry with try/catch and keeps the entry with default stats when
/// `stat()` fails, so a single unreadable child does not fail the whole
/// listing.
fn entry_dto(parent: &Path, name: String, metadata: Option<&fs::Metadata>) -> DirectoryEntryDto {
    let full = parent.join(&name);
    let full_str = without_verbatim_prefix(&full.to_string_lossy());
    let (is_dir, size, modified_at) = match metadata {
        Some(m) => {
            let modified_at = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            (
                m.is_dir(),
                if m.is_dir() { 0 } else { m.len() },
                modified_at,
            )
        }
        None => {
            // Conservative defaults for an unreadable entry (dangling symlink,
            // ACL-denied entry). A symlink's `metadata()` follows the link and
            // fails on a dangling target; `file_type()` (which does NOT follow)
            // is still readable via `symlink_metadata`. We conservatively
            // report `file` when we cannot determine the type so the entry is
            // surfaced in the listing rather than dropping the whole directory.
            (false, 0, 0)
        }
    };
    DirectoryEntryDto {
        name: name.clone(),
        path: full_str.clone(),
        r#type: if is_dir {
            "directory".to_string()
        } else {
            "file".to_string()
        },
        // Desktop `getExtension` / `shouldIgnore` are called with the entry
        // NAME (not the full path). Passing `full_str` here made `should_ignore`
        // never match (`C:/proj/node_modules` != `"node_modules"`) and made
        // `get_extension` slice into the path (e.g. `.0/readme` for a dir named
        // `v2.0`'s child `readme`). Use the entry name so the web path matches
        // the desktop path byte-for-byte.
        extension: if is_dir { None } else { get_extension(&name) },
        size,
        modified_at,
        ignored: if should_ignore(&name) {
            Some(true)
        } else {
            None
        },
    }
}
/// `POST /fs/mkdir` — create a directory recursively (idempotent, like
/// `mkdir -p`). Returns `{ success: true }` on success or
/// `{ success: false, error, code: "MKDIR_ERROR" }` on failure.
///
/// **Localhost guard (Patch D):** the request is refused (200 + IpcResult
/// `code: "FORBIDDEN"`) unless the peer originates from `127.0.0.0/8` or
/// `::1`. This keeps the fs write surface safe even when the server is bound
/// to `0.0.0.0`; read routes (`/fs/ls`, `/fs/browse`) are intentionally left
/// open. The router MUST be built with `into_make_service_with_connect_info`
/// so `ConnectInfo<SocketAddr>` is available. A non-loopback peer admitted
/// via `--allow-remote-writes` is confined to `project_root` (remote-containment).
///
pub async fn mkdir(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<MkdirRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/mkdir",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let path = match resolve_request_path(Path::new(&req.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) =
        ensure_remote_within_project_or_scaffolding_root::<()>(&path, peer, &state)
    {
        return (StatusCode::OK, Json(outside));
    }
    let result = tokio::task::spawn_blocking(move || fs::create_dir_all(&path))
        .await
        .map_err(|e| format!("mkdir task failed: {e}"));
    let body = match result {
        Ok(Ok(())) => IpcBody::<()>::ok(()),
        Ok(Err(e)) => IpcBody::<()>::err(format!("{e}"), "MKDIR_ERROR"),
        Err(e) => IpcBody::<()>::err(format!("mkdir task failed: {e}"), "MKDIR_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// `POST /fs/write` — write text content to a file (creates parents? No —
/// matches `@tauri-apps/plugin-fs` `writeTextFile` which expects the parent
/// directory to exist). Returns `{ success: true }` or
/// `{ success: false, error, code: "WRITE_ERROR" }`.
///
/// **Localhost guard (Patch D):** same guard as `mkdir` — refused unless the
/// peer is loopback.
pub async fn write(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<WriteRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/write",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let path = match resolve_request_path(Path::new(&req.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    // Every peer gets the credential check on the file the write lands on (a
    // dangling link leaf's target, `..` in it resolved the way the kernel
    // will); only a remote peer is also confined to the project.
    let destination = match resolve_write_destination(&path) {
        Ok(destination) => destination,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) =
        ensure_remote_within_project_or_scaffolding_root::<()>(&destination, peer, &state)
    {
        return (StatusCode::OK, Json(outside));
    }
    let content = req.content;
    let expected = req.expected;
    let has_command_id = headers.contains_key(COMMAND_ID_HEADER);
    let body = run_http(
        state.relay.ledger(),
        &headers,
        "fs_write",
        fingerprint_of("fs_write", &[("path", &req.path)]),
        no_entity(),
        precondition::write_effect(destination, content, expected, has_command_id),
    )
    .await;
    (StatusCode::OK, Json(body))
}

/// `GET /fs/ls?path=...` — list one level of a directory. Returns
/// `{ success: true, data: DirectoryEntry[] }` or
/// `{ success: false, error, code: "READ_ERROR" }` (missing dir = failure;
/// the renderer's empty-check already treats missing as empty).
pub async fn ls(State(state): State<AppState>, Query(q): Query<PathQuery>) -> impl IntoResponse {
    let path = match resolve_request_path(Path::new(&q.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (
                StatusCode::OK,
                Json(IpcBody::<Vec<DirectoryEntryDto>>::err(msg, code)),
            );
        }
    };
    // Named by the path that was asked for: by the folder a link leads to, `loop -> .` would list
    // itself as its own child.
    let asked: PathBuf = Path::new(&q.path).components().collect();
    let shown = match state.registry.path_in_project(&asked) {
        Some(shown) => shown,
        None if asked.is_absolute() => asked,
        None => path.clone(),
    };
    let entries = tokio::task::spawn_blocking(move || list_dir(&path, &shown))
        .await
        .map_err(|e| format!("ls task failed: {e}"));
    let body = match entries {
        Ok(Ok(list)) => IpcBody::ok(list),
        Ok(Err(e)) => IpcBody::<Vec<DirectoryEntryDto>>::err(format!("{e}"), "READ_ERROR"),
        Err(e) => {
            IpcBody::<Vec<DirectoryEntryDto>>::err(format!("ls task failed: {e}"), "READ_ERROR")
        }
    };
    (StatusCode::OK, Json(body))
}

/// `GET /fs/browse?path=...` — list one level of children for the directory
/// picker (same shape as `/fs/ls`). The picker navigates by re-calling this.
/// Returns directories only is a renderer-side concern; the server returns all
/// entries and the picker filters as needed.
pub async fn browse(
    State(_state): State<AppState>,
    Query(q): Query<PathQuery>,
) -> impl IntoResponse {
    let path = match resolve_request_path(Path::new(&q.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (
                StatusCode::OK,
                Json(IpcBody::<Vec<DirectoryEntryDto>>::err(msg, code)),
            );
        }
    };
    let entries = tokio::task::spawn_blocking(move || list_dir(&path, &path))
        .await
        .map_err(|e| format!("browse task failed: {e}"));
    let body = match entries {
        Ok(Ok(list)) => IpcBody::ok(list),
        Ok(Err(e)) => IpcBody::<Vec<DirectoryEntryDto>>::err(format!("{e}"), "READ_ERROR"),
        Err(e) => {
            IpcBody::<Vec<DirectoryEntryDto>>::err(format!("browse task failed: {e}"), "READ_ERROR")
        }
    };
    (StatusCode::OK, Json(body))
}

/// `GET /fs/read?path=...` — read a text file's content. Returns
/// `{ success: true, data: FileContent }` or
/// `{ success: false, error, code }` where code is one of `PATH_TRAVERSAL`
/// (explicit `..` component, defense-in-depth — matches `ls`/`mkdir`),
/// `READ_ERROR` (missing/dir/io), `FILE_TOO_LARGE` (> 1 MiB, refused before
/// read), or `BINARY_FILE` (NUL/control bytes in the first 512 bytes —
/// mirrors the renderer's `isBinaryFile`). Paths outside the configured
/// `project_root` are allowed — this is the intentional `/fs/*` breadth
/// policy (ADR-007: the prefix-containment jail was removed by
/// spec-remove-web-fs-path-jail so the directory picker can navigate outside
/// the project and the editor can read cross-project files; browse/read are
/// deliberately broader than the operation routes, which remain confined
/// via `ensure_within_project_boundary`). A read route: intentionally NOT
/// loopback-guarded, so desktop-hosted LAN clients can open files in the
/// editor; mutations stay loopback-only (`delete`/`rename`/`copy`).
pub async fn read(State(_state): State<AppState>, Query(q): Query<PathQuery>) -> impl IntoResponse {
    let path = match resolve_request_path(Path::new(&q.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (
                StatusCode::OK,
                Json(IpcBody::<FileContentDto>::err(msg, code)),
            );
        }
    };
    let result =
        tokio::task::spawn_blocking(move || -> Result<FileContentDto, (String, &'static str)> {
            let metadata = fs::metadata(&path).map_err(|e| (format!("{e}"), "READ_ERROR"))?;
            if metadata.is_dir() {
                return Err((
                    "cannot read a directory as a file".to_string(),
                    "READ_ERROR",
                ));
            }
            let size = metadata.len();
            if size > MAX_FILE_SIZE {
                return Err((
                    format!("File too large ({size} bytes, max {MAX_FILE_SIZE})"),
                    "FILE_TOO_LARGE",
                ));
            }
            let modified_at = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let bytes = fs::read(&path).map_err(|e| (format!("{e}"), "READ_ERROR"))?;
            // Binary detection: control bytes (0x00-0x08) in the first 512
            // bytes — mirrors the renderer's `isBinaryFile` regex `/[\x00-\x08]/`
            // so the web path rejects binaries exactly like desktop.
            let sample_end = bytes.len().min(512);
            if bytes[..sample_end].iter().any(|&b| b <= 0x08) {
                return Err(("Binary file cannot be displayed".to_string(), "BINARY_FILE"));
            }
            // Reject non-UTF-8 text instead of lossy-decoding: `from_utf8_lossy`
            // would replace invalid bytes with U+FFFD and let the editor save the
            // corrupted content back over the original file. Desktop's
            // `readTextFile` fails on invalid UTF-8 (→ READ_ERROR); match that
            // contract so the web path never silently corrupts a file.
            let content_hash = sha256_hex(&bytes);
            let content = String::from_utf8(bytes)
                .map_err(|_| ("file is not valid UTF-8 text".to_string(), "READ_ERROR"))?;
            Ok(FileContentDto {
                content,
                encoding: "utf-8".to_string(),
                size,
                modified_at,
                content_hash,
            })
        })
        .await
        .map_err(|e| format!("read task failed: {e}"));
    let body = match result {
        Ok(Ok(fc)) => IpcBody::ok(fc),
        Ok(Err((msg, code))) => IpcBody::<FileContentDto>::err(msg, code),
        Err(e) => IpcBody::<FileContentDto>::err(format!("read task failed: {e}"), "READ_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// `GET /fs/info?path=...` — return filesystem metadata for a file or
/// directory (the web equivalent of the desktop `getFileInfo` facade). Returns
/// `{ success: true, data: FileInfo }` or `{ success: false, error, code }`
/// where code is `FORBIDDEN` (non-loopback peer), `PATH_TRAVERSAL` (explicit
/// `..` component), or `STAT_ERROR` (missing path / io). Loopback-only:
/// guarded by `check_local_only` so non-loopback peers are rejected before
/// any path resolution or filesystem access.
///
/// `isBinary` is determined from a 512-byte sample (control bytes
/// `0x00`-`0x08`) mirroring the renderer's `readBinarySample` +
/// `isBinaryFile` regex and the `/fs/read` sample scan — so the web path
/// agrees with desktop on which files the editor should refuse to open.
pub async fn info(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<PathQuery>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<FileInfoDto>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/info",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let requested_path = q.path.clone();
    let path = match resolve_request_path(Path::new(&q.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<FileInfoDto>::err(msg, code)));
        }
    };
    let result =
        tokio::task::spawn_blocking(move || -> Result<FileInfoDto, (String, &'static str)> {
            let metadata = fs::metadata(&path).map_err(|e| (format!("{e}"), "STAT_ERROR"))?;
            let modified_at = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let is_dir = metadata.is_dir();
            let size = metadata.len();
            let is_read_only = metadata.permissions().readonly();
            let is_binary = if is_dir {
                false
            } else {
                // Binary detection: control bytes (0x00-0x08) in the first 512
                // bytes — mirrors the renderer's `readBinarySample` +
                // `isBinaryFile` regex and the `/fs/read` handler's sample scan.
                // `take(512)` caps the read so large files are not fully loaded;
                // `read_to_end` fills the buffer completely (no partial-read gap).
                use std::io::Read;
                match std::fs::File::open(&path) {
                    Ok(file) => {
                        let mut buf = Vec::with_capacity(512);
                        file.take(512).read_to_end(&mut buf).is_ok()
                            && buf.iter().any(|&b| b <= 0x08)
                    }
                    Err(_) => false,
                }
            };
            Ok(FileInfoDto {
                path: requested_path,
                size,
                modified_at,
                r#type: if is_dir {
                    "directory".to_string()
                } else {
                    "file".to_string()
                },
                is_read_only,
                is_binary,
            })
        })
        .await
        .map_err(|e| format!("info task failed: {e}"));
    let body = match result {
        Ok(Ok(info)) => IpcBody::ok(info),
        Ok(Err((msg, code))) => IpcBody::<FileInfoDto>::err(msg, code),
        Err(e) => IpcBody::<FileInfoDto>::err(format!("info task failed: {e}"), "STAT_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// `POST /fs/delete` — delete a file or directory. `{ "path": "...",
/// "recursive": true? }`. A non-recursive delete of a non-empty directory
/// fails with `DELETE_ERROR` (mirrors `fs::remove_dir`). A link is removed
/// itself; what it leads to stays. Loopback-guarded
/// like `mkdir`/`write` — mutations stay localhost-only even when the server
/// is bound to `0.0.0.0`.
pub async fn delete(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<DeleteRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/delete",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let path = match entry::resolve_existing_entry(Path::new(&req.path)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) = ensure_remote_within_project_root::<()>(&path, peer, &state) {
        return (StatusCode::OK, Json(outside));
    }
    let recursive = req.recursive.unwrap_or(false);
    let result = tokio::task::spawn_blocking(move || entry::remove(&path, recursive))
        .await
        .map_err(|e| format!("delete task failed: {e}"));
    // Deleting an absent path is the outcome the caller asked for (AD-5), so a
    // resend after a lost reply and a first delete of nothing both answer ok.
    let body = match result {
        Ok(Ok(())) => IpcBody::<()>::ok(()),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => IpcBody::<()>::ok(()),
        Ok(Err(e)) => IpcBody::<()>::err(format!("{e}"), "DELETE_ERROR"),
        Err(e) => IpcBody::<()>::err(format!("delete task failed: {e}"), "DELETE_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// `POST /fs/rename` — rename/move a file or directory. `{ "from": "...",
/// "to": "..." }`. A link is moved itself, and an entry already at `to` is
/// never replaced (`ALREADY_EXISTS`). Both endpoints are resolved (explicit `..` components are rejected; paths outside `project_root` are
/// allowed, matching `ls`/`mkdir`). Loopback-guarded (mutation).
pub async fn rename(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<RenameRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/rename",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let from = match entry::resolve_existing_entry(Path::new(&req.from)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if crate::web::host_secrets::snapshot().exposes(&from) {
        tracing::warn!("[Security] /fs/rename refused to move a directory holding a host credential");
        return (
            StatusCode::OK,
            Json(IpcBody::<()>::err(
                "this directory holds a host credential and cannot be moved".to_string(),
                "FORBIDDEN",
            )),
        );
    }
    if let Some(outside) = ensure_remote_within_project_root::<()>(&from, peer, &state) {
        return (StatusCode::OK, Json(outside));
    }
    let to = match entry::resolve_entry_path(Path::new(&req.to)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) = ensure_remote_within_project_root::<()>(&to, peer, &state) {
        return (StatusCode::OK, Json(outside));
    }
    let body = run_http(
        state.relay.ledger(),
        &headers,
        "fs_rename",
        fingerprint_of("fs_rename", &[("from", &req.from), ("to", &req.to)]),
        no_entity(),
        async move {
            let result = tokio::task::spawn_blocking(move || entry::rename(&from, &to))
                .await
                .map_err(|e| format!("rename task failed: {e}"));
            match result {
                Ok(Ok(())) => IpcBody::<()>::ok(()),
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    IpcBody::<()>::err(format!("{e}"), "ALREADY_EXISTS")
                }
                Ok(Err(e)) => IpcBody::<()>::err(format!("{e}"), "RENAME_ERROR"),
                Err(e) => IpcBody::<()>::err(format!("rename task failed: {e}"), "RENAME_ERROR"),
            }
        },
    )
    .await;
    (StatusCode::OK, Json(body))
}

/// `POST /fs/copy` — copy a single file. `{ "from": "...", "to": "..." }`.
/// Copies one file (not a directory) — directories fail with `COPY_ERROR`,
/// matching the desktop `copyFile`. Both endpoints are resolved
/// via `resolve_request_path` (explicit `..` components are rejected; paths
/// outside `project_root` are allowed, matching `ls`/`mkdir`). Loopback-guarded
/// (mutation).
pub async fn copy(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<CopyRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/fs/copy",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let from = match resolve_request_path(Path::new(&req.from)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) = ensure_remote_within_project_root::<()>(&from, peer, &state) {
        return (StatusCode::OK, Json(outside));
    }
    // A dangling link leaf is followed, so both the containment and the
    // credential check are for the file it leads to, as in `write`.
    let to = match resolve_request_path(Path::new(&req.to))
        .and_then(|to| resolve_write_destination(&to))
    {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if let Some(outside) = ensure_remote_within_project_root::<()>(&to, peer, &state) {
        return (StatusCode::OK, Json(outside));
    }
    let body = run_http(
        state.relay.ledger(),
        &headers,
        "fs_copy",
        fingerprint_of("fs_copy", &[("from", &req.from), ("to", &req.to)]),
        no_entity(),
        async move {
            let result = tokio::task::spawn_blocking(move || precondition::copy_replacing(&from, &to))
                .await
                .map_err(|e| format!("copy task failed: {e}"));
            match result {
                Ok(Ok(())) => IpcBody::<()>::ok(()),
                Ok(Err(e)) => IpcBody::<()>::err(format!("{e}"), "COPY_ERROR"),
                Err(e) => IpcBody::<()>::err(format!("copy task failed: {e}"), "COPY_ERROR"),
            }
        },
    )
    .await;
    (StatusCode::OK, Json(body))
}

/// Where `git init` in `cwd` writes its metadata, when `cwd/.git` redirects
/// it: the target of a `.git` symlink, or the `gitdir:` of a `.git` file.
/// `Ok(None)` for an ordinary `.git` directory or no `.git` at all.
fn git_metadata_redirect(cwd: &Path) -> Result<Option<PathBuf>, (String, &'static str)> {
    let dot_git = cwd.join(".git");
    let Ok(meta) = fs::symlink_metadata(&dot_git) else {
        return Ok(None);
    };
    if meta.file_type().is_symlink() {
        let target = precondition::resolve_symlink(&dot_git).map_err(link_error)?;
        return resolve_existing_ancestor(&target).map(Some);
    }
    if !meta.is_file() {
        return Ok(None);
    }
    let content = fs::read_to_string(&dot_git).map_err(|e| {
        (
            format!("failed to read '{}': {e}", dot_git.display()),
            "READ_ERROR",
        )
    })?;
    let Some(gitdir) = content
        .lines()
        .find_map(|line| line.trim().strip_prefix("gitdir:"))
        .map(str::trim)
        .filter(|gitdir| !gitdir.is_empty())
    else {
        // Git refuses a `.git` file without a `gitdir:` line, so nothing is
        // written through it.
        return Ok(None);
    };
    resolve_existing_ancestor(&cwd.join(gitdir)).map(Some)
}

/// Refuse `git init` in a scaffolding `cwd` whose `.git` redirects metadata
/// outside the scaffolding workspace and every registered project root.
fn ensure_git_metadata_within_allowed_roots<T>(cwd: &Path, state: &AppState) -> Option<IpcBody<T>> {
    let destination = match git_metadata_redirect(cwd) {
        Ok(None) => return None,
        Ok(Some(destination)) => destination,
        Err((msg, code)) => return Some(IpcBody::err(msg, code)),
    };
    if crate::web::connect_api::is_within_linked_connect_scaffolding_workspace(state, &destination)
    {
        return None;
    }
    crate::web::git_api::ensure_within_project_boundary::<T>(&destination, &state.registry)
}

/// `POST /git/init` — initialize a git repository in `cwd`. Reuses
/// `GitTracker::run_git_command(&cwd, &["init"])` (same call the
/// `#[tauri::command] git_init` makes). Returns `{ success: true }` or
/// `{ success: false, error: <trimmed stderr>, code: "GIT_INIT_ERROR" }`.
///
/// **Guarded like every other `/git/*` write (F-002):** the route is a
/// mutation (it creates `.git/` — and `git init` creates the target
/// directory tree when missing), so it must run the shared
/// `git_api::resolve_cwd` pipeline — loopback/`--allow-remote-writes` guard
/// (`check_local_only`), `..` rejection (`resolve_request_path`), and
/// project-root containment (`ensure_within_project_boundary`) — instead of
/// executing on the raw request string. Previously a non-loopback peer
/// without the opt-in could `git init` ANY host path (including `..`
/// traversal), bypassing the entire write-guard surface.
pub async fn git_init(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<GitInitRequest>,
) -> impl IntoResponse {
    if let Some(forbidden) = check_local_only_with_headers::<()>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        &state,
        &headers,
        "/git/init",
    ) {
        return (StatusCode::OK, Json(forbidden));
    }
    let resolved = match resolve_request_path(Path::new(&req.cwd)) {
        Ok(safe) => safe,
        Err((msg, code)) => {
            return (StatusCode::OK, Json(IpcBody::<()>::err(msg, code)));
        }
    };
    if crate::web::connect_api::is_within_linked_connect_scaffolding_workspace(&state, &resolved) {
        // The scaffolding exemption covers `cwd`, but `git init` writes into
        // `cwd/.git`, which a symlink or a `gitdir:` file can redirect
        // elsewhere. Admit the redirect only when its destination is itself
        // inside an allowed root.
        if let Some(err) = ensure_git_metadata_within_allowed_roots::<()>(&resolved, &state) {
            tracing::warn!(
                target: "termul::web::fs_api",
                route = "/git/init",
                "git init refused: .git redirects outside the allowed roots",
            );
            return (StatusCode::OK, Json(err));
        }
    } else if let Some(err) =
        super::git_api::ensure_within_project_boundary::<()>(&resolved, &state.registry)
    {
        return (StatusCode::OK, Json(err));
    }
    let cwd = match resolved.to_str() {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => {
            return (
                StatusCode::OK,
                Json(IpcBody::<()>::err(
                    "cwd resolved to empty path".to_string(),
                    "INVALID_PATH_ENCODING",
                )),
            );
        }
    };
    let result = tokio::task::spawn_blocking(move || {
        let output = GitTracker::run_git_command(&cwd, &["init"]);
        output
            .ok_or_else(|| "Failed to run git init".to_string())
            .and_then(|o| {
                if o.status.success() {
                    Ok(())
                } else {
                    Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
                }
            })
    })
    .await
    .map_err(|e| format!("git init task failed: {e}"));
    let body = match result {
        Ok(Ok(())) => IpcBody::<()>::ok(()),
        Ok(Err(e)) => IpcBody::<()>::err(e, "GIT_INIT_ERROR"),
        Err(e) => IpcBody::<()>::err(format!("git init task failed: {e}"), "GIT_INIT_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// `GET /shells` — detect available shells. Reuses `crate::detect_shells_inner`
/// (the same logic the `#[tauri::command] detect_shells` calls). Returns
/// `{ success: true, data: DetectedShells }`.
pub async fn shells(State(_state): State<AppState>) -> impl IntoResponse {
    let body = match crate::detect_shells_inner() {
        Ok(data) => IpcBody::ok(data),
        Err(e) => IpcBody::<crate::DetectedShells>::err(e, "SHELL_DETECT_ERROR"),
    };
    (StatusCode::OK, Json(body))
}

/// List one level of `path`, whose entries are named under `shown`, sorting
/// directories-first then A-Z (matches the renderer's
/// `sortDirectoryEntries`). Returns an owned `Vec` so the
/// blocking thread can move it back to the async caller.
///
/// Per-entry resilient (Patch C): one unreadable child (dangling symlink,
/// ACL-denied entry) does NOT fail the whole listing. For each `read_dir`
/// entry, if the entry itself errors OR `entry.metadata()` fails, the entry is
/// still included with conservative defaults (`size: 0`, `modified_at: 0`),
/// matching the desktop path (`tauri-filesystem-api.ts:206-218`) which stats
/// per-entry with try/catch and keeps the entry on stat failure.
fn list_dir(path: &Path, shown: &Path) -> std::io::Result<Vec<DirectoryEntryDto>> {
    let read = fs::read_dir(path)?;
    let mut entries: Vec<DirectoryEntryDto> = Vec::new();
    for entry in read {
        // If the entry itself is unreadable (e.g. permission denied), skip it
        // rather than failing the whole listing — the other readable entries
        // are still surfaced.
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        // A link has the type of what it leads to, as in `/fs/info`: a linked
        // folder opens like one. `DirEntry::metadata` does not follow links,
        // `fs::metadata` does, and fails on a dangling link or an ACL-denied
        // target. Then the link itself still gives a type; if that also
        // fails, `entry_dto` records conservative defaults.
        let metadata = fs::metadata(entry.path())
            .or_else(|_| entry.metadata())
            .ok();
        entries.push(entry_dto(shown, name, metadata.as_ref()));
    }
    sort_directory_entries(&mut entries);
    Ok(entries)
}

/// Sort: directories first, then files; within each group non-ignored first
/// then ignored; within each subgroup, A-Z case-insensitive. Mirrors the
/// renderer's `sortDirectoryEntries` exactly.
fn sort_directory_entries(entries: &mut [DirectoryEntryDto]) {
    entries.sort_by(|a, b| {
        // Directories before files.
        let a_dir = a.r#type == "directory";
        let b_dir = b.r#type == "directory";
        match (a_dir, b_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        // Non-ignored before ignored.
        let a_ign = a.ignored.unwrap_or(false);
        let b_ign = b.ignored.unwrap_or(false);
        match (a_ign, b_ign) {
            (false, true) => return std::cmp::Ordering::Less,
            (true, false) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        // A-Z case-insensitive.
        a.name.to_lowercase().cmp(&b.name.to_lowercase())
    });
}

#[cfg(all(test, unix))]
mod containment_props_tests;
#[cfg(test)]
mod tests;
