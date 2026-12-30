//! Repository listing for Troupe Connect (`connect.github_repos`): the host's
//! `gh` login supplies the repositories, merged with registered checkouts.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;
use troupe_protocol::ws::{GithubAccessibleRepo, GithubReposReply};

use super::clone::{registered_repo_projects, validate_repo_slug};
use crate::web::project_registry::{ProjectRegistry, ProjectSummary};

const GH_LIST_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Deserialize)]
struct GhOwner {
    login: String,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize)]
struct GhBranchRef {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhRepoItem {
    name_with_owner: String,
    name: String,
    owner: GhOwner,
    default_branch_ref: Option<GhBranchRef>,
    is_private: bool,
    description: Option<String>,
}

#[derive(Deserialize)]
struct GhApiRepoItem {
    full_name: String,
    owner: Option<GhOwner>,
    default_branch: Option<String>,
    #[serde(default)]
    private: bool,
    description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListedGhRepo {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    pub is_private: bool,
    pub description: Option<String>,
    pub user_owned: bool,
}

pub(crate) fn parse_gh_api_repos(bytes: &[u8]) -> Option<Vec<ListedGhRepo>> {
    let raw = serde_json::from_slice::<Vec<GhApiRepoItem>>(bytes).ok()?;
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let Ok((slug_owner, name)) = validate_repo_slug(&item.full_name) else { continue };
        let user_owned = item.owner.as_ref().is_some_and(|o| o.kind.eq_ignore_ascii_case("User"));
        let owner = item.owner.map(|o| o.login).unwrap_or(slug_owner);
        out.push(ListedGhRepo {
            full_name: item.full_name,
            owner,
            name,
            default_branch: item.default_branch.filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "main".into()),
            is_private: item.private,
            description: item.description.filter(|d| !d.trim().is_empty()),
            user_owned,
        });
    }
    Some(out)
}

pub(crate) fn parse_gh_list_repos(bytes: &[u8]) -> Option<Vec<ListedGhRepo>> {
    let raw = serde_json::from_slice::<Vec<GhRepoItem>>(bytes).ok()?;
    Some(raw.into_iter().map(|item| ListedGhRepo {
        full_name: item.name_with_owner,
        owner: item.owner.login,
        name: item.name,
        default_branch: item.default_branch_ref.map(|b| b.name).filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "main".into()),
        is_private: item.is_private,
        description: item.description.filter(|d| !d.trim().is_empty()),
        user_owned: true,
    }).collect())
}

/// `gh <args>` stdout on success. `label` names the strategy in logs; neither
/// argv values nor gh output are logged.
async fn run_gh_stdout(label: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("gh");
    cmd.kill_on_drop(true);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .env("GH_PROMPT_DISABLED", "1");
    crate::process_util::background_command_hygiene(&mut cmd);
    match tokio::time::timeout(GH_LIST_TIMEOUT, cmd.output()).await {
        Err(_) => {
            log::warn!("[connect-repos] {label} timed out after {GH_LIST_TIMEOUT:?}");
            None
        }
        Ok(Err(err)) => {
            log::warn!("[connect-repos] {label} could not start gh: {:?}", err.kind());
            None
        }
        Ok(Ok(out)) if !out.status.success() => {
            log::warn!("[connect-repos] {label} exited with {:?}", out.status.code());
            None
        }
        Ok(Ok(out)) => Some(out.stdout),
    }
}

async fn try_list_via_gh() -> Option<Vec<ListedGhRepo>> {
    if let Some(bytes) = run_gh_stdout(
        "gh api user/repos",
        &[
            "api",
            "user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
        ],
    )
    .await
    {
        match parse_gh_api_repos(&bytes) {
            Some(repos) => return Some(repos),
            None => log::warn!("[connect-repos] gh api user/repos returned unparseable JSON"),
        }
    }
    let bytes = run_gh_stdout(
        "gh repo list",
        &["repo", "list", "--json", "nameWithOwner,name,owner,defaultBranchRef,isPrivate,description", "--limit", "100"],
    )
    .await?;
    let parsed = parse_gh_list_repos(&bytes);
    if parsed.is_none() {
        log::warn!("[connect-repos] gh repo list returned unparseable JSON");
    }
    parsed
}

/// The login of the account `gh` is authenticated as: the account that
/// supplies the listed repositories.
async fn gh_authenticated_login() -> Option<String> {
    let bytes = run_gh_stdout("gh api user", &["api", "user", "--jq", ".login"]).await?;
    let login = String::from_utf8_lossy(&bytes).trim().to_string();
    (!login.is_empty()).then_some(login)
}

pub async fn list_accessible_repos(
    registry: &ProjectRegistry,
    linked_login: Option<String>,
) -> GithubReposReply {
    let registered = registered_repo_projects(registry);
    let gh_items = match try_list_via_gh().await {
        Some(items) => {
            log::info!("[connect-repos] gh listed {} repositories", items.len());
            items
        }
        None => {
            log::warn!(
                "[connect-repos] both gh listing strategies failed; returning {} registered checkouts only",
                registered.len()
            );
            Vec::new()
        }
    };
    let gh_login = gh_authenticated_login().await;
    if let (Some(gh), Some(linked)) = (gh_login.as_deref(), linked_login.as_deref()) {
        if !gh.eq_ignore_ascii_case(linked.trim_start_matches('@')) {
            log::warn!(
                "[connect-repos] gh is signed in as a different GitHub account than the one linked to Troupe Connect"
            );
        }
    }
    build_repos_reply(&registered, gh_items, gh_login)
}

/// `login` is the authenticated `gh` account that supplies `gh_items`, never a
/// repository owner: org and collaborator repos are owned by other accounts.
/// The linked Connect account is reported by `connect.status`.
pub(crate) fn build_repos_reply(
    registered: &BTreeMap<String, (String, ProjectSummary)>,
    gh_items: Vec<ListedGhRepo>,
    gh_login: Option<String>,
) -> GithubReposReply {
    let mut seen = BTreeMap::new();
    let mut repos = Vec::with_capacity(gh_items.len() + registered.len());
    for item in gh_items {
        let key = item.full_name.to_ascii_lowercase();
        let existing = registered.get(&key);
        seen.insert(key, ());
        repos.push(GithubAccessibleRepo {
            full_name: item.full_name,
            owner: item.owner,
            name: item.name,
            default_branch: item.default_branch,
            is_private: item.is_private,
            description: item.description,
            local_project_id: existing.map(|(_, p)| p.id.clone()),
            local_path: existing.and_then(|(_, p)| p.path.clone()),
        });
    }
    for (key, (slug, project)) in registered {
        if seen.contains_key(key) {
            continue;
        }
        if let Ok((owner, name)) = validate_repo_slug(slug) {
            repos.push(GithubAccessibleRepo {
                full_name: slug.clone(),
                owner,
                name,
                default_branch: "main".to_string(),
                is_private: false,
                description: None,
                local_project_id: Some(project.id.clone()),
                local_path: project.path.clone(),
            });
        }
    }
    GithubReposReply {
        repos,
        login: gh_login,
    }
}
