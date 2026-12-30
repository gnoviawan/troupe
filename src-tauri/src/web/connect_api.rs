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
    http::HeaderMap,
    routing::{get, post},
    Extension, Json, Router,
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
use crate::web::auth::{
    approving_off::{approving_off_body, ApprovingOff},
    connect_grant::{
        default_workspace_root, resolve_workspace_root_canonical, validate_workspace_root,
        ConnectConfigFile,
    },
    devices::{
        ensure_manager, DEVICE_MANAGEMENT_FORBIDDEN_CODE, DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
        DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
    },
    principal::{DevicePrincipal, RemoteAuth},
};
use crate::web::capabilities::names_a_proxy;
use crate::web::command_ledger::{no_entity, run_http, Fingerprint};
use crate::web::fs_api::{
    check_local_only_with_policy_and_proof, host_local_http_proof, IpcBody,
};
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

#[allow(dead_code)]
pub(crate) fn is_within_linked_connect_scaffolding_workspace(
    state: &AppState,
    resolved: &Path,
) -> bool {
    let Some(dir) = state_dir_from_app(state) else {
        return false;
    };
    let Ok(Some(cfg)) = ConnectConfigFile::load(&dir) else {
        return false;
    };
    if !cfg.linked {
        return false;
    }
    let Ok(canon_ws) = resolve_workspace_root_canonical(&cfg.workspace_root, &dir) else {
        return false;
    };
    if resolved == canon_ws || !resolved.starts_with(&canon_ws) {
        return false;
    }
    for project in state.registry.snapshot().projects {
        if !project.is_archived {
            continue;
        }
        let Some(raw_path) = project.path.as_deref() else {
            continue;
        };
        if let Ok(canon_proj) = std::fs::canonicalize(raw_path) {
            if resolved.starts_with(&canon_proj) {
                return false;
            }
        } else if resolved.starts_with(Path::new(raw_path)) {
            return false;
        }
    }
    true
}

fn ensure_http_connect_manager<T>(
    state: &AppState,
    peer: SocketAddr,
    headers: &HeaderMap,
    principal: Option<&DevicePrincipal>,
    route: &str,
) -> Result<PathBuf, Json<IpcBody<T>>> {
    let host_local = host_local_http_proof(peer, headers, state);
    if let Some(refused) = check_local_only_with_policy_and_proof::<T>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        crate::web::host_policy::current(),
        host_local,
        route,
    ) {
        return Err(Json(refused));
    }
    let Some(dir) = state_dir_from_app(state) else {
        return Err(Json(IpcBody::err(
            "Host remote identity directory unavailable.",
            "CONNECT_UNAVAILABLE",
        )));
    };
    if host_local {
        return Ok(dir);
    }
    if let Some(principal) = principal {
        let remote_auth = RemoteAuth::shared(dir.clone()).map_err(|_| {
            Json(IpcBody::err(
                DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
                DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            ))
        })?;
        ensure_manager(principal, &remote_auth)
            .map_err(|err| Json(IpcBody::err(err.message, err.code)))?;
        return Ok(dir);
    }
    if state.web_auth.is_none()
        && peer.ip().is_loopback()
        && !state.shared_live_writes_denied
        && !names_a_proxy(headers)
    {
        return Ok(dir);
    }
    Err(Json(IpcBody::err(
        DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
        DEVICE_MANAGEMENT_FORBIDDEN_CODE,
    )))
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
    headers: HeaderMap,
    principal: Option<Extension<DevicePrincipal>>,
    approving_off: Option<Extension<ApprovingOff>>,
    Json(req): Json<ConnectLinkHttpRequest>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    let dir = match ensure_http_connect_manager(
        &state,
        peer,
        &headers,
        principal.as_ref().map(|Extension(p)| p),
        "/connect/link",
    ) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    // See `connect.link`: the new account's devices may approve.
    if approving_off.is_some() {
        return Json(approving_off_body());
    }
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
    headers: HeaderMap,
    principal: Option<Extension<DevicePrincipal>>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    let dir = match ensure_http_connect_manager(
        &state,
        peer,
        &headers,
        principal.as_ref().map(|Extension(p)| p),
        "/connect/unlink",
    ) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    match unlink_host(&dir).await {
        Ok(status) => Json(IpcBody::ok(status)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_settings(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    principal: Option<Extension<DevicePrincipal>>,
    Json(req): Json<UpdateConnectSettingsInput>,
) -> Json<IpcBody<ConnectLinkStatus>> {
    let dir = match ensure_http_connect_manager(
        &state,
        peer,
        &headers,
        principal.as_ref().map(|Extension(p)| p),
        "/connect/settings",
    ) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    match update_settings(&dir, Some(&state.registry), req).await {
        Ok(status) => Json(IpcBody::ok(status)),
        Err((code, msg)) => Json(IpcBody::err(msg, code)),
    }
}

pub async fn post_ensure_repo(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<EnsureGithubRepoRequest>,
) -> Json<IpcBody<EnsureGithubRepoReply>> {
    let host_local = host_local_http_proof(peer, &headers, &state);
    if let Some(refused) = check_local_only_with_policy_and_proof::<EnsureGithubRepoReply>(
        peer,
        state.allow_remote_writes,
        state.shared_live_writes_denied,
        crate::web::host_policy::current(),
        host_local,
        "/projects/ensure-repo",
    ) {
        return Json(refused);
    }
    let fp = Fingerprint::of(
        "projects.ensure_repo",
        &serde_json::to_value(&req).unwrap_or_default(),
    );
    let state_for_run = state.clone();
    let body = run_http(
        state.relay.ledger(),
        &headers,
        "projects.ensure_repo",
        fp,
        no_entity(),
        async move {
            let workspace_root = match state_dir_from_app(&state_for_run) {
                Some(dir) => {
                    let raw = ConnectConfigFile::load_or_default(&dir).workspace_root;
                    match validate_workspace_root(&raw, &dir) {
                        Ok(valid) => valid,
                        Err((code, msg)) => return IpcBody::err(msg, code),
                    }
                }
                None => default_workspace_root(),
            };
            let host = ProjectHost {
                registry: &state_for_run.registry,
                acp: &state_for_run.acp,
                pty: &state_for_run.pty,
                relay: &state_for_run.relay,
            };
            match ensure_github_repo(
                req,
                Path::new(&workspace_root),
                &default_git_base_url(),
                host,
            )
            .await
            {
                Ok(reply) => IpcBody::ok(reply),
                Err((code, msg)) => IpcBody::err(msg, code),
            }
        },
    )
    .await;
    Json(body)
}

pub async fn post_github_repos(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    principal: Option<Extension<DevicePrincipal>>,
) -> Json<IpcBody<GithubReposReply>> {
    let linked_login = if state.web_auth.is_none() && state_dir_from_app(&state).is_none() {
        let host_local = host_local_http_proof(peer, &headers, &state);
        if let Some(refused) = check_local_only_with_policy_and_proof::<GithubReposReply>(
            peer,
            state.allow_remote_writes,
            state.shared_live_writes_denied,
            crate::web::host_policy::current(),
            host_local,
            "/github/repos",
        ) {
            return Json(refused);
        }
        None
    } else {
        let dir = match ensure_http_connect_manager(
            &state,
            peer,
            &headers,
            principal.as_ref().map(|Extension(p)| p),
            "/github/repos",
        ) {
            Ok(dir) => dir,
            Err(refused) => return refused,
        };
        ConnectConfigFile::load_or_default(&dir).github_login
    };
    let reply = list_accessible_repos(&state.registry, linked_login).await;
    Json(IpcBody::ok(reply))
}
