//! On-demand GitHub repository listing and transient-credential cloning for
//! Troupe Connect (`#2386`).
//!
//! Ephemeral 1-hour single-repo clone tokens arrive in memory only and ride
//! `git -c http.extraHeader=Authorization: Basic <b64>` with
//! `GIT_TERMINAL_PROMPT=0`. Neither `.git/config` nor logs ever contain token
//! bytes.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64_STD, Engine};
use parking_lot::Mutex;
use serde::Deserialize;
use tokio::process::Command;
use troupe_protocol::ws::{
    EnsureGithubRepoReply, EnsureGithubRepoRequest, GithubAccessibleRepo, GithubReposReply,
};

use crate::web::project_registry::{AddProject, ProjectHost, ProjectRegistry, ProjectSummary};
use crate::worktree::WorktreeManager;

const PROJECT_COLORS: &[&str] = &["blue", "cyan", "green", "amber", "purple", "rose"];
const CLONE_TIMEOUT: Duration = Duration::from_secs(180);
const GH_LIST_TIMEOUT: Duration = Duration::from_secs(4);

static INFLIGHT_CLONES: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

fn inflight_lock(slug_lower: &str) -> Arc<tokio::sync::Mutex<()>> {
    let map = INFLIGHT_CLONES.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock()
        .entry(slug_lower.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn valid_slug_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 100
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn validate_repo_slug(raw: &str) -> Result<(String, String), (String, String)> {
    let trimmed = raw.trim().trim_end_matches(".git");
    let mut parts = trimmed.split('/');
    let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err((
            "INVALID_REPO_SLUG".to_string(),
            "Repository must be formatted as owner/repo.".to_string(),
        ));
    };
    if !valid_slug_part(owner) || !valid_slug_part(repo) {
        return Err((
            "INVALID_REPO_SLUG".to_string(),
            "Repository owner or name contains unsupported characters.".to_string(),
        ));
    }
    Ok((owner.to_string(), repo.to_string()))
}

fn valid_branch_ref(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 128
        && !branch.starts_with('-')
        && !branch.contains("..")
        && !branch
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
}

fn validate_clone_base_url(raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.starts_with("https://") {
        let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
            (
                "INVALID_CLONE_URL".to_string(),
                "Invalid HTTPS Git base URL.".to_string(),
            )
        })?;
        if parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
            return Err((
                "INVALID_CLONE_URL".to_string(),
                "Clone base URL must not contain credentials.".to_string(),
            ));
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("http://127.0.0.1") || trimmed.starts_with("http://localhost") {
        return Ok(trimmed.to_string());
    }
    #[cfg(test)]
    if trimmed.starts_with("file://") {
        return Ok(trimmed.to_string());
    }
    Err((
        "INVALID_CLONE_URL".to_string(),
        "Clone base URL must use HTTPS (or loopback HTTP for local development).".to_string(),
    ))
}

/// Extract `owner/repo` from common Git remote URLs (`https://github.com/o/r.git`,
/// `git@github.com:o/r.git`, `ssh://git@github.com/o/r`, or local HTTP remotes
/// ending in `/<owner>/<repo>(.git)`).
pub fn extract_slug_from_remote_url(remote_url: &str) -> Option<String> {
    let trimmed = remote_url.trim().trim_end_matches('/').trim_end_matches(".git");
    if let Some(rest) = trimmed
        .strip_prefix("git@")
        .and_then(|s| s.split_once(':'))
        .map(|(_, path)| path)
    {
        let (owner, repo) = validate_repo_slug(rest).ok()?;
        return Some(format!("{owner}/{repo}"));
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("ssh://")
        || trimmed.starts_with("file://")
    {
        let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() >= 3 {
            let owner = segments[segments.len() - 2];
            let repo = segments[segments.len() - 1];
            if valid_slug_part(owner) && valid_slug_part(repo) {
                return Some(format!("{owner}/{repo}"));
            }
        }
    }
    None
}

fn read_origin_url_from_git_dir(project_dir: &Path) -> Option<String> {
    let dot_git = project_dir.join(".git");
    let config_path = if dot_git.is_dir() {
        dot_git.join("config")
    } else if dot_git.is_file() {
        let pointer = std::fs::read_to_string(&dot_git).ok()?;
        let rel = pointer.trim().strip_prefix("gitdir:")?.trim();
        let resolved = if Path::new(rel).is_absolute() {
            PathBuf::from(rel)
        } else {
            project_dir.join(rel)
        };
        if resolved.join("config").is_file() {
            resolved.join("config")
        } else {
            resolved.parent()?.parent()?.join("config")
        }
    } else {
        return None;
    };
    let text = std::fs::read_to_string(config_path).ok()?;
    let mut in_origin = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_origin = t == "[remote \"origin\"]";
            continue;
        }
        if in_origin {
            if let Some(rest) = t.strip_prefix("url") {
                let rest = rest.trim_start();
                if let Some(val) = rest.strip_prefix('=') {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

/// Map `owner/repo` (lowercased) -> `(slug_cased, ProjectSummary)` for every
/// usable non-archived project in `registry`.
pub fn registered_repo_projects(
    registry: &ProjectRegistry,
) -> BTreeMap<String, (String, ProjectSummary)> {
    let mut out = BTreeMap::new();
    for project in registry.snapshot().projects {
        if project.is_archived {
            continue;
        }
        let Some(path) = project.path.as_deref() else {
            continue;
        };
        if let Some(url) = read_origin_url_from_git_dir(Path::new(path)) {
            if let Some(slug) = extract_slug_from_remote_url(&url) {
                out.entry(slug.to_ascii_lowercase())
                    .or_insert((slug, project));
            }
        }
    }
    out
}

pub fn registered_repo_slugs(registry: &ProjectRegistry) -> Vec<String> {
    registered_repo_projects(registry)
        .into_values()
        .map(|(slug, _)| slug)
        .collect()
}

#[derive(Deserialize)]
struct GhOwner {
    login: String,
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

async fn try_list_via_gh() -> Option<Vec<GhRepoItem>> {
    let mut cmd = Command::new("gh");
    cmd.args([
        "repo",
        "list",
        "--json",
        "nameWithOwner,name,owner,defaultBranchRef,isPrivate,description",
        "--limit",
        "100",
    ])
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .env("GH_PROMPT_DISABLED", "1");
    crate::process_util::background_command_hygiene(&mut cmd);
    let output = tokio::time::timeout(GH_LIST_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice::<Vec<GhRepoItem>>(&output.stdout).ok()
}

pub async fn list_accessible_repos(
    registry: &ProjectRegistry,
    linked_login: Option<String>,
) -> GithubReposReply {
    let registered = registered_repo_projects(registry);
    if let Some(gh_items) = try_list_via_gh().await {
        let mut seen = BTreeMap::new();
        let mut repos = Vec::with_capacity(gh_items.len() + registered.len());
        let first_owner = gh_items.first().map(|i| i.owner.login.clone());
        for item in gh_items {
            let key = item.name_with_owner.to_ascii_lowercase();
            let existing = registered.get(&key);
            seen.insert(key, ());
            repos.push(GithubAccessibleRepo {
                full_name: item.name_with_owner,
                owner: item.owner.login,
                name: item.name,
                default_branch: item
                    .default_branch_ref
                    .map(|b| b.name)
                    .unwrap_or_else(|| "main".to_string()),
                is_private: item.is_private,
                description: item.description.filter(|d| !d.trim().is_empty()),
                local_project_id: existing.map(|(_, p)| p.id.clone()),
                local_path: existing.and_then(|(_, p)| p.path.clone()),
            });
        }
        for (key, (slug, project)) in &registered {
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
        return GithubReposReply {
            repos,
            login: linked_login.or(first_owner),
        };
    }

    let repos = registered
        .into_values()
        .filter_map(|(slug, project)| {
            let (owner, name) = validate_repo_slug(&slug).ok()?;
            Some(GithubAccessibleRepo {
                full_name: slug,
                owner,
                name,
                default_branch: "main".to_string(),
                is_private: false,
                description: None,
                local_project_id: Some(project.id),
                local_path: project.path,
            })
        })
        .collect();
    GithubReposReply {
        repos,
        login: linked_login,
    }
}

pub fn default_git_base_url() -> String {
    std::env::var("TROUPE_CONNECT_GIT_BASE_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://github.com".to_string())
}

fn color_for_slug(slug: &str) -> &'static str {
    let sum = slug.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
    PROJECT_COLORS[sum % PROJECT_COLORS.len()]
}

fn scrub_secret(text: &str, token: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(tok) = token.filter(|t| !t.is_empty()) {
        out = out.replace(tok, "<redacted>");
        let b64 = B64_STD.encode(format!("x-access-token:{tok}"));
        out = out.replace(&b64, "<redacted>");
    }
    out
}

async fn ensure_git_installed() -> Result<(), (String, String)> {
    let mut cmd = Command::new("git");
    cmd.arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::process_util::background_command_hygiene(&mut cmd);
    match cmd.status().await {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err((
            "GIT_NOT_INSTALLED".to_string(),
            "Git is not working on this computer yet. Reinstall Git and try again.".to_string(),
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err((
            "GIT_NOT_INSTALLED".to_string(),
            "Git is not installed on this computer yet. Install Git and try again.".to_string(),
        )),
        Err(err) => Err((
            "GIT_NOT_INSTALLED".to_string(),
            format!("Unable to run Git on this computer: {err}"),
        )),
    }
}

pub async fn ensure_github_repo(
    req: EnsureGithubRepoRequest,
    workspace_root: &Path,
    fallback_git_base_url: &str,
    host: ProjectHost<'_>,
) -> Result<EnsureGithubRepoReply, (String, String)> {
    let (owner, repo) = validate_repo_slug(&req.repo_full_name)?;
    if let Some(branch) = req.base_branch.as_deref() {
        if !valid_branch_ref(branch) {
            return Err((
                "INVALID_BRANCH".to_string(),
                "Branch name contains unsupported characters.".to_string(),
            ));
        }
    }
    let resolved_base_url = match req.clone_base_url.as_deref() {
        Some(custom) if !custom.trim().is_empty() => validate_clone_base_url(custom)?,
        _ => validate_clone_base_url(fallback_git_base_url)?,
    };

    let slug = format!("{owner}/{repo}");
    let slug_lower = slug.to_ascii_lowercase();
    let lock = inflight_lock(&slug_lower);
    let _guard = lock.lock().await;

    let target_dir = workspace_root.join(&owner).join(&repo);
    let existing_by_slug = registered_repo_projects(host.registry)
        .remove(&slug_lower)
        .map(|(_, summary)| summary);

    let existing_by_path = if existing_by_slug.is_none() && target_dir.exists() {
        let canonical_target = std::fs::canonicalize(&target_dir).ok();
        host.registry
            .snapshot()
            .projects
            .into_iter()
            .find(|p| {
                !p.is_archived
                    && p.path
                        .as_deref()
                        .and_then(|s| std::fs::canonicalize(s).ok())
                        .is_some_and(|cp| Some(cp) == canonical_target)
            })
    } else {
        None
    };

    let (project, cloned) = if let Some(found) = existing_by_slug.or(existing_by_path) {
        (found, false)
    } else {
        ensure_git_installed().await?;
        let already_on_disk = target_dir.join(".git").exists();
        if !already_on_disk {
            if let Some(parent) = target_dir.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    (
                        "CLONE_IO_ERROR".to_string(),
                        format!("Cannot create workspace folder {}: {e}", parent.display()),
                    )
                })?;
            }
            let remote_url = format!("{resolved_base_url}/{owner}/{repo}.git");
            let token_str = req
                .ephemeral_clone_token
                .as_ref()
                .map(|t| t.token.trim())
                .filter(|s| !s.is_empty());

            let mut cmd = Command::new("git");
            if let Some(tok) = token_str {
                let auth_b64 = B64_STD.encode(format!("x-access-token:{tok}"));
                cmd.arg("-c")
                    .arg(format!("http.extraHeader=Authorization: Basic {auth_b64}"));
            }
            cmd.arg("clone");
            if let Some(branch) = req.base_branch.as_deref() {
                cmd.arg("--branch").arg(branch);
            }
            cmd.arg(&remote_url)
                .arg(&target_dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GCM_INTERACTIVE", "never");
            crate::process_util::background_command_hygiene(&mut cmd);

            let output = tokio::time::timeout(CLONE_TIMEOUT, cmd.output())
                .await
                .map_err(|_| {
                    (
                        "CLONE_TIMEOUT".to_string(),
                        format!("Downloading {slug} timed out after 3 minutes."),
                    )
                })?
                .map_err(|e| {
                    (
                        "CLONE_FAILED".to_string(),
                        format!("Failed to start Git clone for {slug}: {e}"),
                    )
                })?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let safe_err = scrub_secret(stderr.trim(), token_str);
                log::warn!("Troupe Connect repo clone failed for {slug}");
                return Err((
                    "CLONE_FAILED".to_string(),
                    if safe_err.is_empty() {
                        format!("Could not download {slug}. Check repository access and try again.")
                    } else {
                        format!("Could not download {slug}: {safe_err}")
                    },
                ));
            }
            log::info!("Troupe Connect cloned repository {slug}");
        }

        let target_str = target_dir.to_string_lossy().into_owned();
        let added = host
            .add(AddProject {
                id: uuid::Uuid::new_v4().to_string(),
                name: repo.clone(),
                path: target_str,
                color: color_for_slug(&slug).to_string(),
                is_archived: false,
            })
            .await
            .map_err(|err| (err.http_code().to_string(), err.message()))?;
        (added, !already_on_disk)
    };

    let project_path = project.path.clone().ok_or_else(|| {
        (
            "PROJECT_PATH_MISSING".to_string(),
            "Registered project has no local folder path.".to_string(),
        )
    })?;

    let (worktree_id, worktree_path, worktree_branch) = if req.create_worktree {
        let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let wt_name = format!("wt-{short_id}");
        let wt_branch = format!("troupe/{short_id}");
        let base_ref = req.base_branch.clone();
        let root_for_wt = project_path.clone();
        let wt_name_ret = wt_name.clone();
        let entry = tokio::task::spawn_blocking(move || {
            WorktreeManager::create(
                &root_for_wt,
                &wt_name,
                &wt_branch,
                true,
                base_ref.as_deref(),
                None,
                None,
            )
        })
        .await
        .map_err(|e| {
            (
                "WORKTREE_CREATE_ERROR".to_string(),
                format!("Worktree task failed: {e}"),
            )
        })?
        .map_err(|e| (e.error_code().to_string(), e.to_string()))?;
        (Some(wt_name_ret), Some(entry.path), Some(entry.branch))
    } else {
        (None, None, None)
    };

    Ok(EnsureGithubRepoReply {
        project_id: project.id,
        project_name: project.name,
        project_path,
        cloned,
        default_branch: req.base_branch,
        worktree_id,
        worktree_path,
        worktree_branch,
    })
}

#[cfg(test)]
#[path = "clone_tests.rs"]
mod tests;
