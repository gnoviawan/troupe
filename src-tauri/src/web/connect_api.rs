//! HTTP routes for Troupe Connect host administration and remote GitHub
//! repository provisioning (`#2386`):
//!
//! - `GET /connect/status`
//! - `POST /connect/link`
//! - `POST /connect/unlink`
//! - `POST /connect/settings`
//! - `POST /projects/ensure-repo`
//! - `POST /github/repos`

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::{
    extract::{ConnectInfo, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use troupe_protocol::ws::{
    ConnectLinkStatus, EnsureGithubRepoReply, EnsureGithubRepoRequest, GithubReposReply,
};

use crate::github::clone::{default_git_base_url, ensure_github_repo, list_accessible_repos};
use crate::remote::connect_service::{
    current_status, link_host, unlink_host, update_settings, LinkHostInput,
    UpdateConnectSettingsInput,
};
use crate::web::auth::connect_grant::{default_workspace_root, ConnectConfigFile};
use crate::web::fs_api::{check_local_only, IpcBody};
use crate::web::project_registry::ProjectHost;
use crate::web::ws::AppState;

pub fn connect_router() -> Router<AppState> {
    Router::new()
        .route("/connect/status", get(get_status))
        .route("/connect/link", post(post_link))
        .route("/connect/unlink", post(post_unlink))
        .route("/connect/settings", post(post_settings))
        .route("/projects/ensure-repo", post(post_ensure_repo))
        .route("/github/repos", post(post_github_repos))
}

pub(crate) fn state_dir_from_app(state: &AppState) -> Option<PathBuf> {
    state
        .connections
        .remote_auth_dir()
        .cloned()
        .or_else(|| {
            state
                .web_auth
                .as_ref()
                .and_then(|a| a.challenge_dir.get().cloned())
        })
        .or_else(|| state.server_admin.as_ref().map(|a| a.state_dir.clone()))
        .filter(|p| !p.as_os_str().is_empty())
}

pub(crate) fn is_within_linked_connect_workspace(state: &AppState, resolved: &Path) -> bool {
    let Some(dir) = state_dir_from_app(state) else {
        return false;
    };
    let cfg = ConnectConfigFile::load_or_default(&dir);
    if !cfg.linked {
        return false;
    }
    let root = cfg.workspace_root.trim();
    if root.is_empty() {
        return false;
    }
    let _ = std::fs::create_dir_all(root);
    let Ok(canon_root) = std::fs::canonicalize(root) else {
        return false;
    };
    resolved.starts_with(&canon_root)
}

fn write_guard<T>(state: &AppState, peer: SocketAddr, route: &str) -> Option<Json<IpcBody<T>>> {
    check_local_only::<T>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        route,
    )
    .map(Json)
}

pub async fn get_status(State(state): State<AppState>) -> Json<IpcBody<ConnectLinkStatus>> {
    let Some(dir) = state_dir_from_app(&state) else {
        return Json(IpcBody::err(
            "Host remote identity directory unavailable.",
            "CONNECT_UNAVAILABLE",
        ));
    };
    Json(IpcBody::ok(current_status(&dir)))
}

#[derive(serde::Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectLinkHttpRequest {
    pub session_token: String,
    pub connect_url: Option<String>,
    pub display_name: Option<String>,
    pub e2ee_only: Option<bool>,
    pub workspace_root: Option<String>,
}

pub async fn post_link(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(req): Json<ConnectLinkHttpRequest>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    if let Some(refused) = write_guard(&state, peer, "/connect/link") {
        return refused;
    }
    let Some(dir) = state_dir_from_app(&state) else {
        return Json(IpcBody::err(
            "Host remote identity directory unavailable.",
            "CONNECT_UNAVAILABLE",
        ));
    };
    match link_host(
        &dir,
        Some(&state.registry),
        LinkHostInput {
            session_token: req.session_token,
            connect_url: req.connect_url,
            display_name: req.display_name,
            e2ee_only: req.e2ee_only,
            workspace_root: req.workspace_root,
        },
    )
    .await
    {
        Ok(status) => Json(IpcBody::ok(status)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_unlink(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    if let Some(refused) = write_guard(&state, peer, "/connect/unlink") {
        return refused;
    }
    let Some(dir) = state_dir_from_app(&state) else {
        return Json(IpcBody::err(
            "Host remote identity directory unavailable.",
            "CONNECT_UNAVAILABLE",
        ));
    };
    match unlink_host(&dir).await {
        Ok(status) => Json(IpcBody::ok(status)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_settings(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(req): Json<UpdateConnectSettingsInput>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    if let Some(refused) = write_guard(&state, peer, "/connect/settings") {
        return refused;
    }
    let Some(dir) = state_dir_from_app(&state) else {
        return Json(IpcBody::err(
            "Host remote identity directory unavailable.",
            "CONNECT_UNAVAILABLE",
        ));
    };
    match update_settings(&dir, Some(&state.registry), req).await {
        Ok(status) => Json(IpcBody::ok(status)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_ensure_repo(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(req): Json<EnsureGithubRepoRequest>,
) -> Json<IpcBody<EnsureGithubRepoReply>> {
    if let Some(refused) = write_guard(&state, peer, "/projects/ensure-repo") {
        return refused;
    }
    let workspace_root = state_dir_from_app(&state)
        .map(|dir| ConnectConfigFile::load_or_default(&dir).workspace_root)
        .unwrap_or_else(default_workspace_root);
    let host = ProjectHost {
        registry: &state.registry,
        acp: &state.acp,
        pty: &state.pty,
        relay: &state.relay,
    };
    match ensure_github_repo(req, Path::new(&workspace_root), &default_git_base_url(), host).await {
        Ok(reply) => Json(IpcBody::ok(reply)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_github_repos(State(state): State<AppState>) -> Json<IpcBody<GithubReposReply>> {
    let linked_login = state_dir_from_app(&state)
        .and_then(|dir| ConnectConfigFile::load_or_default(&dir).github_login);
    let reply = list_accessible_repos(&state.registry, linked_login).await;
    Json(IpcBody::ok(reply))
}
