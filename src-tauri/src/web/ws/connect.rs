//! `/ws` handlers for Troupe Connect host administration and E2EE-safe remote
//! GitHub repository provisioning (`#2386`).
//!
//! Because these run inside the `/ws` frame stream, `projects.ensure_repo`
//! (including its `ephemeralCloneToken`) rides inside the AES-256-GCM E2EE
//! channel when connected through the blind relay, so `connect.usetroupe.dev`
//! never sees repository clone credentials on the host wire.

use std::path::Path;

use troupe_protocol::ws::EnsureGithubRepoRequest;

use crate::github::clone::{default_git_base_url, ensure_github_repo, list_accessible_repos};
use crate::remote::connect_service::{
    current_status, link_host, unlink_host, update_settings, LinkHostInput,
    UpdateConnectSettingsInput,
};
use crate::web::auth::{
    connect_grant::{default_workspace_root, validate_workspace_root, ConnectConfigFile},
    devices::{
        ensure_manager, DEVICE_MANAGEMENT_FORBIDDEN_CODE, DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
    },
};
use crate::web::connect_api::ConnectLinkHttpRequest;
use crate::web::project_registry::ProjectHost;

use super::*;

fn ensure_connect_manager(id: &str, env: &HandlerEnv) -> Result<std::path::PathBuf, Box<WsReply>> {
    let Some(auth) = env.remote_auth() else {
        return Err(Box::new(WsReply::err_with_code(
            id,
            "CONNECT_UNAVAILABLE",
            "this host has no remote device identity directory",
        )));
    };
    let Some(principal) = env.principal.get() else {
        return Err(Box::new(WsReply::err_with_code(
            id,
            DEVICE_MANAGEMENT_FORBIDDEN_CODE,
            DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
        )));
    };
    if let Err(err) = ensure_manager(principal, &auth) {
        return Err(Box::new(WsReply::err_with_code(id, err.code, err.message)));
    }
    Ok(auth.storage_dir.clone())
}

pub(super) async fn handle_connect_status(id: String, env: &HandlerEnv) -> WsReply {
    let Some(auth) = env.remote_auth() else {
        return WsReply::err_with_code(
            id,
            "CONNECT_UNAVAILABLE",
            "this host has no remote device identity directory",
        );
    };
    ok_with_payload(id, &current_status(&auth.storage_dir))
}

pub(super) async fn handle_connect_link(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let dir = match ensure_connect_manager(&id, env) {
        Ok(dir) => dir,
        Err(reply) => return *reply,
    };
    // Linking to another account lets that account's devices in, and they
    // may approve.
    if let Some(reply) = super::dispatch::approve_capability_refusal(&id, env) {
        return reply;
    }
    let Ok(req) = serde_json::from_value::<ConnectLinkHttpRequest>(payload.clone()) else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "malformed connect.link payload",
        );
    };
    match link_host(
        &dir,
        Some(&env.registry),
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
        Ok(status) => ok_with_payload(id, &status),
        Err((code, msg)) => WsReply::err_with_code(id, code, msg),
    }
}

pub(super) async fn handle_connect_unlink(id: String, env: &HandlerEnv) -> WsReply {
    let dir = match ensure_connect_manager(&id, env) {
        Ok(dir) => dir,
        Err(reply) => return *reply,
    };
    match unlink_host(&dir).await {
        Ok(status) => ok_with_payload(id, &status),
        Err((code, msg)) => WsReply::err_with_code(id, code, msg),
    }
}

pub(super) async fn handle_connect_settings(
    id: String,
    payload: &Value,
    env: &HandlerEnv,
) -> WsReply {
    let dir = match ensure_connect_manager(&id, env) {
        Ok(dir) => dir,
        Err(reply) => return *reply,
    };
    let Ok(req) = serde_json::from_value::<UpdateConnectSettingsInput>(payload.clone()) else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "malformed connect.settings payload",
        );
    };
    match update_settings(&dir, Some(&env.registry), req).await {
        Ok(status) => ok_with_payload(id, &status),
        Err((code, msg)) => WsReply::err_with_code(id, code, msg),
    }
}

pub(super) async fn handle_connect_github_repos(id: String, env: &HandlerEnv) -> WsReply {
    let linked_login = if env.web_auth.is_none() && env.principal.get().is_none() {
        env.remote_auth()
            .and_then(|auth| ConnectConfigFile::load_or_default(&auth.storage_dir).github_login)
    } else {
        let dir = match ensure_connect_manager(&id, env) {
            Ok(dir) => dir,
            Err(reply) => return *reply,
        };
        ConnectConfigFile::load_or_default(&dir).github_login
    };
    let reply = list_accessible_repos(&env.registry, linked_login).await;
    ok_with_payload(id, &reply)
}

pub(super) async fn handle_ensure_github_repo(
    id: String,
    payload: &Value,
    env: &HandlerEnv,
) -> WsReply {
    let Ok(req) = serde_json::from_value::<EnsureGithubRepoRequest>(payload.clone()) else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "malformed projects.ensure_repo payload",
        );
    };
    let workspace_root = match env.remote_auth() {
        Some(auth) => {
            let raw = ConnectConfigFile::load_or_default(&auth.storage_dir).workspace_root;
            match validate_workspace_root(&raw, &auth.storage_dir) {
                Ok(valid) => valid,
                Err((code, msg)) => {
                    log::warn!("projects.ensure_repo rejected: stored workspace root failed validation");
                    return WsReply::err_with_code(id, code, msg);
                }
            }
        }
        None => default_workspace_root(),
    };
    let host = ProjectHost {
        registry: &env.registry,
        acp: &env.acp,
        pty: &env.pty,
        relay: &env.relay,
    };
    match ensure_github_repo(req, Path::new(&workspace_root), &default_git_base_url(), host).await {
        Ok(reply) => ok_with_payload(id, &reply),
        Err((code, msg)) => WsReply::err_with_code(id, code, msg),
    }
}
