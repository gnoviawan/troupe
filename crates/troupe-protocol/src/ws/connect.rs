//! Troupe Connect account enrollment, host status, and remote GitHub repository
//! provisioning contracts shared across `src-tauri`, React, Rune, and `infra/connect`.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Signed claims inside a compact `<base64url(claims)>.<base64url(sig)>`
/// `connectGrant` presented during `/ws` or `/terminal/ws` v2 challenge auth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountEnrollmentGrantClaims {
    pub version: u32,
    pub issuer_url: String,
    pub github_user_id: u64,
    pub github_login: String,
    pub host_id: String,
    pub device_public_spki: String,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Short-lived single-repository GitHub App installation token forwarded in
/// memory for automatic repository download without `gh auth login`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EphemeralGithubCloneToken {
    pub token: String,
    pub expires_at_ms: u64,
}

impl fmt::Debug for EphemeralGithubCloneToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EphemeralGithubCloneToken")
            .field("token", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// `POST /projects/ensure-repo` request body: ensure `owner/repo` is cloned
/// under the host workspace folder, registered in `ProjectRegistry`, and
/// optionally prepared with an isolated worktree.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnsureGithubRepoRequest {
    pub repo_full_name: String,
    #[serde(default)]
    pub create_worktree: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ephemeral_clone_token: Option<EphemeralGithubCloneToken>,
    /// Optional git host override for self-hosted GitHub Enterprise or local test fixtures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clone_base_url: Option<String>,
}

impl fmt::Debug for EnsureGithubRepoRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnsureGithubRepoRequest")
            .field("repo_full_name", &self.repo_full_name)
            .field("create_worktree", &self.create_worktree)
            .field("base_branch", &self.base_branch)
            .field("ephemeral_clone_token", &self.ephemeral_clone_token)
            .field("clone_base_url", &self.clone_base_url)
            .finish()
    }
}

/// `POST /projects/ensure-repo` response payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnsureGithubRepoReply {
    pub project_id: String,
    pub project_name: String,
    pub project_path: String,
    pub cloned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
}

/// One GitHub repository accessible to the user or already cloned on a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GithubAccessibleRepo {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    pub is_private: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// `POST /github/repos` response payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GithubReposReply {
    pub repos: Vec<GithubAccessibleRepo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
}

/// Host-side Troupe Connect link status (`GET /connect/status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectLinkStatus {
    pub linked: bool,
    pub connect_url: String,
    pub host_id: String,
    pub display_name: String,
    pub e2ee_only: bool,
    pub workspace_root: String,
    pub relay_connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_user_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_login: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_hosts: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_hosts: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Troupe Connect answered `HOST_NOT_LINKED`: it has no record of this
    /// linked host. Linking again restores it.
    #[serde(default)]
    pub link_lost: bool,
}
