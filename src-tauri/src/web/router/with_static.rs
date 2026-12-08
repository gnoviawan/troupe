//! Test/dev router constructor with an injectable static root (`router_with_static`).

use std::path::Path;
use std::sync::Arc;

use axum::{
    middleware,
    routing::{get, post},
    Router,
};

use crate::acp::AcpManager;
use crate::pty::PtyManager;
use crate::web::acp_api;
use crate::web::assets;
use crate::web::auth::WebAuth;
use crate::web::catalog_api;
use crate::web::connection_runtime::ConnectionRuntime;
use crate::web::diagnostics_api;
use crate::web::fs_api;
use crate::web::git_api;
use crate::web::git_diff_stat_api;
use crate::web::git_history_api;
use crate::web::git_hunk_api;
use crate::web::github_api;
use crate::web::host_allow::{self, HostAllowList};
use crate::web::install_api;
use crate::web::link_preview_api;
use crate::web::log_api;
use crate::web::mcp_catalog_api;
use crate::web::mcp_probe_api;
use crate::web::origin::{self, OriginPolicy};
use crate::web::project_icon_api;
use crate::web::project_registry::ProjectRegistry;
use crate::web::projects_api;
use crate::web::release_notes_api::release_notes;
use crate::web::route_deadline;
use crate::web::search_api;
use crate::web::server_config_file::ServerAdminContext;
use crate::web::sink::WsRelaySink;
use crate::web::skills_api;
use crate::web::terminal_ws::terminal_ws_upgrade;
use crate::web::worktree_api;
use crate::web::worktree_rename_api;
use crate::web::ws::{ws_upgrade, AppState, HistoryMode};

use super::gate::maybe_gate_api;
use super::host_routes::{agent_idle_window, health_check, set_agent_idle_window};
use super::server_config::{
    server_config_get, server_config_post, server_tunnel_post, server_tunnel_share,
    server_tunnel_status,
};

/// Same as [`super::router`], but with an injectable static-root for unit tests.
/// `server_admin` mirrors [`super::router`]'s last parameter: `Some` registers the
/// `/server/config` reconfigure routes (standalone), `None` keeps them absent
/// (desktop-style state).
#[allow(clippy::too_many_arguments)]
pub fn router_with_static(
    acp: Arc<AcpManager>,
    pty: Arc<PtyManager>,
    ws_relay: Arc<WsRelaySink>,
    registry: Arc<ProjectRegistry>,
    static_dir: &Path,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    web_auth: Option<Arc<WebAuth>>,
    allowed_origins: OriginPolicy,
    server_admin: Option<ServerAdminContext>,
) -> Router {
    let r = Router::new()
        .route("/api/auth/session/challenge", post(|| async { axum::http::StatusCode::UNAUTHORIZED }))
        .route("/api/auth/session", post(|| async { axum::http::StatusCode::UNAUTHORIZED }))
        .route("/health", get(health_check))
        .route(
            "/host/agent-idle-window",
            get(agent_idle_window).post(set_agent_idle_window),
        )
        .route("/host/release-notes/{version}", get(release_notes))
        .route("/ws", get(ws_upgrade))
        .route("/terminal/ws", get(terminal_ws_upgrade))
        .route("/projects", get(projects_api::list))
        .route("/projects/default", post(projects_api::set_default_project))
        .route("/mcp-servers/probe", post(mcp_probe_api::probe))
        .route("/fs/mkdir", post(fs_api::mkdir))
        .route("/fs/write", post(fs_api::write))
        .route("/fs/ls", get(fs_api::ls))
        .route("/fs/browse", get(fs_api::browse))
        .route("/fs/read", get(fs_api::read))
        .route("/fs/raw", get(fs_api::raw))
        .route("/fs/info", get(fs_api::info))
        .route("/fs/delete", post(fs_api::delete))
        .route("/fs/rename", post(fs_api::rename))
        .route("/fs/copy", post(fs_api::copy))
        .route("/git/init", post(fs_api::git_init))
        .route("/git/status", post(git_api::get_status))
        .route("/git/diff", post(git_api::get_diff))
        .route("/git/stage", post(git_api::stage))
        .route("/git/unstage", post(git_api::unstage))
        .route("/git/stage-hunk", post(git_hunk_api::stage_hunk))
        .route("/git/unstage-hunk", post(git_hunk_api::unstage_hunk))
        .route("/git/discard", post(git_api::discard))
        .route("/git/log", post(git_api::get_log))
        .route(
            "/git/commit-detail",
            post(git_history_api::get_commit_detail),
        )
        .route(
            "/git/commit-file-diff",
            post(git_history_api::get_commit_file_diff),
        )
        .route("/git/commit", post(git_api::commit))
        .route("/git/push", post(git_api::push))
        .route("/git/commit-context", post(git_api::get_commit_context))
        .route("/git/checkout-branch", post(git_api::checkout_branch))
        .route("/git/create-branch", post(git_api::create_branch))
        .route("/git/stash-save", post(git_api::stash_save))
        .route("/git/stash-list", get(git_api::stash_list))
        .route("/git/stash-apply", post(git_api::stash_apply))
        .route("/git/stash-pop", post(git_api::stash_pop))
        .route("/git/stash-drop", post(git_api::stash_drop))
        .route("/git/branch-list", get(git_api::branch_list))
        .route("/git/branch-switch", post(git_api::branch_switch))
        .route("/git/diff-stat", post(git_diff_stat_api::get_diff_stat))
        // GitHub issues & PRs (spec-github-integration); twins of the
        // desktop `github_*` commands over the shared `GithubService`.
        .route("/github/context", post(github_api::context))
        .route("/github/items", post(github_api::list_items))
        .route("/github/item", post(github_api::get_item))
        .route("/github/checks", post(github_api::get_checks))
        .route("/github/check-log", post(github_api::get_check_log))
        .route("/github/merge", post(github_api::merge))
        .route("/github/comment", post(github_api::comment))
        .route("/github/checkout-pr", post(github_api::checkout_pr))
        .route("/github/repo-meta", post(github_api::repo_meta))
        .route("/github/create-label", post(github_api::create_label))
        .route("/github/edit-item", post(github_api::edit_item))
        .route("/github/item-state", post(github_api::set_item_state))
        .route("/project/icon", post(project_icon_api::resolve_icon))
        .route("/link/preview", post(link_preview_api::resolve_preview))
        .route("/search/rg-info", get(search_api::rg_info))
        .route("/search/content", post(search_api::content))
        .route("/search/file-names", get(search_api::file_names))
        .route("/search/cancel", post(search_api::cancel))
        .route("/skills", get(skills_api::list))
        .route("/skills/{name}", get(skills_api::read))
        .route("/skills-index", get(skills_api::files))
        .route("/log/frontend-error", log_api::route())
        .route("/log/diagnostics", diagnostics_api::diagnostics_route())
        .route("/log/report-bug", diagnostics_api::report_bug_route())
        .route("/shells", get(fs_api::shells))
        .route("/acp/catalog", get(catalog_api::list))
        .route("/acp/catalog/opt-in", post(catalog_api::set_opt_in))
        .route("/mcp-catalog/search", get(mcp_catalog_api::search))
        .route("/mcp-catalog/install/form", mcp_catalog_api::install_route(mcp_catalog_api::describe_install))
        .route("/mcp-catalog/install/plan", mcp_catalog_api::install_route(mcp_catalog_api::plan_install))
        .route("/mcp-catalog/install/commit", mcp_catalog_api::install_route(mcp_catalog_api::commit_install))
        .route("/mcp-catalog/install/cancel", mcp_catalog_api::install_route(mcp_catalog_api::cancel_install))
        .route("/mcp-catalog/status", get(mcp_catalog_api::status))
        .route("/mcp-catalog/sync", post(mcp_catalog_api::set_sync))
        .route("/mcp-catalog/icon/{*name}", get(mcp_catalog_api::icon))
        .route("/acp/install", post(install_api::install))
        .route("/worktree/list", post(worktree_api::list))
        .route("/worktree/create", post(worktree_api::create))
        .route("/worktree/remove", post(worktree_api::remove))
        .route("/worktree/branches", get(worktree_api::branches))
        .route("/worktree/check-dirty", get(worktree_api::check_dirty))
        .route(
            "/worktree/resolve-base-branch",
            post(worktree_api::resolve_base_branch),
        )
        .route(
            "/worktree/copy-include-files",
            post(worktree_api::copy_include_files),
        )
        .route(
            "/worktree/rename-branch",
            post(worktree_rename_api::rename_branch),
        )
        .route(
            "/acp/factory-key",
            get(acp_api::factory_key_status).post(acp_api::factory_key_save),
        );
    // Canvas routes parity (test/dev variant): the boundary is wired so
    // open's doc-path validation behavior matches production.
    let mut r = r
        .merge(crate::web::connect_api::connect_router())
        .merge(crate::web::html_preview_api::html_preview_router())
        .merge(crate::web::troupe_mcp::router(
            web_auth.clone(),
            crate::web::troupe_mcp::Exposure::Shared(crate::web::capabilities::WriteFlags {
                allow_remote_writes,
                shared_live_writes_denied,
            }),
        ))
        .merge(crate::web::troupe_mcp::api::troupe_mcp_settings_router(
            crate::web::troupe_mcp::api::McpRouteState {
                token_gated: web_auth.is_some(),
                web_auth: web_auth.clone(),
                write_flags: crate::web::capabilities::WriteFlags {
                    allow_remote_writes,
                    shared_live_writes_denied,
                },
            },
        ))
        .merge(crate::web::browser_policy_api::browser_policy_router(
            crate::web::browser_policy_api::PolicyRouteState {
                service: crate::acp::browser_policy::installed(),
                token_gated: web_auth.is_some(),
                write_flags: crate::web::capabilities::WriteFlags {
                    allow_remote_writes,
                    shared_live_writes_denied,
                },
            },
        ))
        .merge(crate::web::comu_api::comu_router(
            crate::web::comu_api::ComuRouteState {
                service: crate::comu::policy::installed(),
                token_gated: web_auth.is_some(),
                write_flags: crate::web::capabilities::WriteFlags {
                    allow_remote_writes,
                    shared_live_writes_denied,
                },
            },
        ))
        .merge(crate::web::automation_api::automation_router(
            crate::web::automation_api::AutomationRouteState {
                service: crate::automation::service::installed(),
                token_gated: web_auth.is_some(),
                write_flags: crate::web::capabilities::WriteFlags {
                    allow_remote_writes,
                    shared_live_writes_denied,
                },
            },
        ))
        .merge(crate::web::canvas_api::canvas_router(
            crate::web::canvas_api::CanvasState {
                boundary: Some(crate::web::canvas_api::CanvasProjectBoundary {
                    registry: registry.clone(),
                }),
                write_flags: crate::web::capabilities::WriteFlags {
                    allow_remote_writes,
                    shared_live_writes_denied,
                },
            },
        ));
    // Parity with `router`: the standalone `/server/config` reconfigure routes
    // register only when a `ServerAdminContext` is present (gh-1105).
    if server_admin.is_some() {
        r = r.route("/server/config", get(server_config_get).post(server_config_post));
        r = r.route("/server/devices", get(crate::server_devices::control_devices_list));
        r = r.route("/server/devices/approve", post(crate::server_devices::control_devices_approve));
        r = r.route("/server/devices/reject", post(crate::server_devices::control_devices_reject));
        r = r.route("/server/devices/revoke", post(crate::server_devices::control_devices_revoke));
        r = r.route("/server/tunnel", post(server_tunnel_post));
        r = r.route("/server/tunnel/status", post(server_tunnel_status));
        r = r.route("/server/tunnel/share", post(server_tunnel_share));
    }
    let r = r.fallback_service(assets::static_service_from(static_dir));
    // PWA parity with `router`: mark the unversioned shell/PWA files no-cache
    // so the disk-served bundle doesn't stall SW updates (same layer).
    let r = r.layer(middleware::from_fn(assets::shell_no_cache_headers));
    let r = r.layer(middleware::from_fn(route_deadline::bound));
    // #857 parity with `router`: gzip + immutable hashed-asset caching on the
    // disk-served static bundle.
    let r = r
        .layer(middleware::from_fn(assets::immutable_asset_cache_headers))
        .layer(assets::static_compression_layer());
    let host_allow = HostAllowList::from_origins(&allowed_origins);
    host_allow::layer(
        origin::layer(maybe_gate_api(web_auth.clone(), None, crate::web::capabilities::WriteFlags { allow_remote_writes, shared_live_writes_denied }, r), allowed_origins),
        host_allow,
    )
    .with_state({
        AppState {
            acp,
            terminal_events: pty.terminal_events(),
            cwd_tracker: pty.cwd_tracker(),
            git_tracker: pty.git_tracker(),
            exit_code_tracker: pty.exit_code_tracker(),
            pty,
            relay: ws_relay,
            registry,
            history_mode: HistoryMode::LiveOnly,
            acp_catalog: None,
            acp_install: None,
            store: None,
            allow_remote_writes,
            shared_live_writes_denied,
            pending_oauth_flows: std::sync::Arc::new(parking_lot::RwLock::new(
                std::collections::HashMap::new(),
            )),
            oauth_base_url: "http://127.0.0.1".to_string(),
            web_auth,
            server_admin,
            connections: ConnectionRuntime::default(),
        }
    })
}
