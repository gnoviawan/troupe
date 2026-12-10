//! On-demand GitHub repository listing and transient-credential cloning for
//! Troupe Connect (`#2386`).
//!
//! Ephemeral 1-hour single-repo clone tokens arrive in memory only and ride
//! `GIT_CONFIG_COUNT=1` / `GIT_CONFIG_KEY_0=http.extraHeader` /
//! `GIT_CONFIG_VALUE_0=Authorization: Basic <b64>` with
//! `GIT_TERMINAL_PROMPT=0`. Neither `git` argv, `.git/config`, nor logs ever
//! contain token bytes.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64_STD, Engine};
use parking_lot::Mutex;
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use troupe_protocol::ws::{
    EnsureGithubRepoReply, EnsureGithubRepoRequest, GithubAccessibleRepo, GithubReposReply,
};

use crate::web::project_registry::{AddProject, ProjectHost, ProjectRegistry, ProjectSummary};
use crate::worktree::WorktreeManager;

const PROJECT_COLORS: &[&str] = &["blue", "cyan", "green", "amber", "purple", "rose"];
const CLONE_TIMEOUT: Duration = Duration::from_secs(180);
const VERIFY_CHECKOUT_TIMEOUT: Duration = Duration::from_secs(5);
const GH_LIST_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoIdentity {
    pub host: String,
    pub slug: String,
}

impl RepoIdentity {
    pub fn matches(&self, other: &Self) -> bool {
        self.host == other.host && self.slug.eq_ignore_ascii_case(&other.slug)
    }
}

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
        && !part.eq_ignore_ascii_case(".git")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn validate_repo_slug(raw: &str) -> Result<(String, String), (String, String)> {
    let trimmed = raw.trim();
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

pub(crate) fn validate_clone_base_url(raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
        (
            "INVALID_CLONE_URL".to_string(),
            "Invalid Git clone base URL.".to_string(),
        )
    })?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err((
            "INVALID_CLONE_URL".to_string(),
            "Clone base URL must not contain credentials, query parameters, or fragments."
                .to_string(),
        ));
    }
    #[cfg(test)]
    if parsed.scheme() == "file" {
        return Ok(trimmed.to_string());
    }
    match (parsed.scheme(), parsed.host_str()) {
        ("https", Some(h)) if !h.is_empty() => Ok(trimmed.to_string()),
        ("http", Some("127.0.0.1" | "localhost" | "[::1]")) => Ok(trimmed.to_string()),
        _ => Err((
            "INVALID_CLONE_URL".to_string(),
            "Clone base URL must use HTTPS (or loopback HTTP for local development).".to_string(),
        )),
    }
}

/// Extract normalized `(host, owner/repo)` from Git remote URLs, stripping at
/// most one trailing `.git` transport suffix so repositories named `foo.git`
/// retain their `.git` suffix.
pub fn extract_repo_identity_from_remote_url(remote_url: &str) -> Option<RepoIdentity> {
    let trimmed = remote_url.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);

    if let Some(after_at) = without_git.strip_prefix("git@") {
        if !after_at.contains("://") {
            let (raw_host, path) = after_at.split_once(':')?;
            let host = raw_host.trim().trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty() || host.contains(['/', '@', ' ', '[', ']']) {
                return None;
            }
            let clean_path = path.trim_start_matches('/');
            let (owner, repo) = validate_repo_slug(clean_path).ok()?;
            return Some(RepoIdentity {
                host,
                slug: format!("{owner}/{repo}"),
            });
        }
    }

    let parsed = reqwest::Url::parse(without_git).ok()?;
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    let segments: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() < 2 {
        return None;
    }
    let owner = segments[segments.len() - 2];
    let repo = segments[segments.len() - 1];
    if !valid_slug_part(owner) || !valid_slug_part(repo) {
        return None;
    }

    let host = match parsed.scheme() {
        "https" | "http" | "ssh" => {
            let raw_host = parsed.host_str()?.trim_end_matches('.').to_ascii_lowercase();
            if raw_host.is_empty() {
                return None;
            }
            match parsed
                .port()
                .filter(|&p| !(parsed.scheme() == "ssh" && p == 22))
            {
                Some(port) => format!("{raw_host}:{port}"),
                None => raw_host,
            }
        }
        #[cfg(test)]
        "file" => {
            let parent_segments = &segments[..segments.len() - 2];
            format!("file:/{}", parent_segments.join("/"))
        }
        _ => return None,
    };

    Some(RepoIdentity {
        host,
        slug: format!("{owner}/{repo}"),
    })
}

pub fn extract_slug_from_remote_url(remote_url: &str) -> Option<String> {
    extract_repo_identity_from_remote_url(remote_url).map(|id| id.slug)
}

fn expected_repo_identity(
    resolved_base_url: &str,
    owner: &str,
    repo: &str,
) -> Result<RepoIdentity, (String, String)> {
    let candidate = format!("{}/{owner}/{repo}.git", resolved_base_url.trim_end_matches('/'));
    extract_repo_identity_from_remote_url(&candidate).ok_or_else(|| {
        (
            "INVALID_CLONE_URL".to_string(),
            "Cannot derive repository identity from clone base URL.".to_string(),
        )
    })
}

fn resolve_git_dir(project_dir: &Path) -> Option<PathBuf> {
    let dot_git = project_dir.join(".git");
    if dot_git.is_dir() {
        Some(dot_git)
    } else if dot_git.is_file() {
        let pointer = std::fs::read_to_string(&dot_git).ok()?;
        let rel = pointer.trim().strip_prefix("gitdir:")?.trim();
        let resolved = if Path::new(rel).is_absolute() {
            PathBuf::from(rel)
        } else {
            project_dir.join(rel)
        };
        resolved.is_dir().then_some(resolved)
    } else {
        None
    }
}

fn read_origin_url_from_git_dir(project_dir: &Path) -> Option<String> {
    let resolved = resolve_git_dir(project_dir)?;
    let config_path = if resolved.join("config").is_file() {
        resolved.join("config")
    } else {
        resolved.parent()?.parent()?.join("config")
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

async fn run_git_probe(dir: &Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = Command::new("git");
    cmd.kill_on_drop(true);
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0");
    crate::process_util::background_command_hygiene(&mut cmd);
    tokio::time::timeout(VERIFY_CHECKOUT_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()
}

pub(crate) async fn verify_usable_checkout(dir: &Path, expected: &RepoIdentity) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let Some(git_dir) = resolve_git_dir(dir) else {
        return false;
    };
    if git_dir.join("index.lock").exists() || git_dir.join("shallow.lock").exists() {
        return false;
    }
    let Some(origin_url) = read_origin_url_from_git_dir(dir) else {
        return false;
    };
    let Some(actual) = extract_repo_identity_from_remote_url(&origin_url) else {
        return false;
    };
    if !actual.matches(expected) {
        return false;
    }
    let Some(inside) = run_git_probe(dir, &["rev-parse", "--is-inside-work-tree"]).await else {
        return false;
    };
    if !inside.status.success() || String::from_utf8_lossy(&inside.stdout).trim() != "true" {
        return false;
    }
    let head_ok = run_git_probe(dir, &["rev-parse", "--verify", "HEAD"])
        .await
        .is_some_and(|o| o.status.success());
    if head_ok {
        return true;
    }
    run_git_probe(dir, &["symbolic-ref", "-q", "HEAD"])
        .await
        .is_some_and(|o| o.status.success())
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
struct GhOwner { login: String, #[serde(rename = "type", default)] kind: String }

#[derive(Deserialize)]
struct GhBranchRef { name: String }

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
    #[allow(dead_code)]
    updated_at: Option<String>,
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

async fn run_gh_stdout(args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("gh");
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .env("GH_PROMPT_DISABLED", "1");
    crate::process_util::background_command_hygiene(&mut cmd);
    let out = tokio::time::timeout(GH_LIST_TIMEOUT, cmd.output()).await.ok()?.ok()?;
    out.status.success().then_some(out.stdout)
}

async fn try_list_via_gh() -> Option<Vec<ListedGhRepo>> {
    if let Some(bytes) = run_gh_stdout(&[
        "api",
        "user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
    ]).await {
        if let Some(repos) = parse_gh_api_repos(&bytes) {
            return Some(repos);
        }
    }
    let bytes = run_gh_stdout(&[
        "repo", "list", "--json", "nameWithOwner,name,owner,defaultBranchRef,isPrivate,description", "--limit", "100",
    ]).await?;
    parse_gh_list_repos(&bytes)
}

pub async fn list_accessible_repos(
    registry: &ProjectRegistry,
    linked_login: Option<String>,
) -> GithubReposReply {
    let registered = registered_repo_projects(registry);
    let gh_items = try_list_via_gh().await.unwrap_or_default();
    let mut seen = BTreeMap::new();
    let mut repos = Vec::with_capacity(gh_items.len() + registered.len());
    let first_owner = gh_items
        .iter()
        .find(|i| i.user_owned)
        .or_else(|| gh_items.first())
        .map(|i| i.owner.clone());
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
    GithubReposReply {
        repos,
        login: linked_login.or(first_owner),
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
        Ok(_) => Err(("GIT_NOT_INSTALLED".into(), "Git is not working on this computer yet. Reinstall Git and try again.".into())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(("GIT_NOT_INSTALLED".into(), "Git is not installed on this computer yet. Install Git and try again.".into()))
        }
        Err(err) => Err(("GIT_NOT_INSTALLED".into(), format!("Unable to run Git on this computer: {err}"))),
    }
}

pub async fn ensure_github_repo(
    req: EnsureGithubRepoRequest,
    workspace_root: &Path,
    fallback_git_base_url: &str,
    host: ProjectHost<'_>,
) -> Result<EnsureGithubRepoReply, (String, String)> {
    ensure_github_repo_with_timeout(req, workspace_root, fallback_git_base_url, host, CLONE_TIMEOUT)
        .await
}

pub(crate) async fn ensure_github_repo_with_timeout(
    req: EnsureGithubRepoRequest,
    workspace_root: &Path,
    fallback_git_base_url: &str,
    host: ProjectHost<'_>,
    clone_timeout: Duration,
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
    let expected = expected_repo_identity(&resolved_base_url, &owner, &repo)?;

    let slug = format!("{owner}/{repo}");
    let slug_lower = slug.to_ascii_lowercase();
    let lock = inflight_lock(&slug_lower);
    let _guard = lock.lock().await;

    let target_dir = workspace_root.join(&owner).join(&repo);
    let mut existing_match = None;
    for candidate in host.registry.snapshot().projects {
        if candidate.is_archived {
            continue;
        }
        let Some(path) = candidate.path.as_deref() else {
            continue;
        };
        if verify_usable_checkout(Path::new(path), &expected).await {
            existing_match = Some(candidate);
            break;
        }
    }

    let (project, cloned) = if let Some(found) = existing_match {
        (found, false)
    } else {
        ensure_git_installed().await?;
        let target_exists = std::fs::symlink_metadata(&target_dir).is_ok();
        let already_on_disk = if target_exists {
            if verify_usable_checkout(&target_dir, &expected).await {
                true
            } else {
                let is_empty_dir = target_dir.is_dir()
                    && std::fs::read_dir(&target_dir)
                        .ok()
                        .is_some_and(|mut it| it.next().is_none());
                let canonical_target = std::fs::canonicalize(&target_dir).ok();
                let claimed_by_other = host.registry.snapshot().projects.into_iter().any(|p| {
                    !p.is_archived
                        && p.path
                            .as_deref()
                            .and_then(|s| std::fs::canonicalize(s).ok())
                            .is_some_and(|cp| Some(cp) == canonical_target)
                });
                if is_empty_dir && !claimed_by_other {
                    let _ = std::fs::remove_dir(&target_dir);
                    false
                } else {
                    return Err((
                        "CLONE_TARGET_CONFLICT".to_string(),
                        format!(
                            "Target folder {} already exists and is not a usable checkout of {slug}.",
                            target_dir.display()
                        ),
                    ));
                }
            }
        } else {
            false
        };

        if !already_on_disk {
            let parent = target_dir.parent().ok_or_else(|| {
                (
                    "CLONE_IO_ERROR".to_string(),
                    format!("Invalid target folder {}", target_dir.display()),
                )
            })?;
            std::fs::create_dir_all(parent).map_err(|e| {
                (
                    "CLONE_IO_ERROR".to_string(),
                    format!("Cannot create workspace folder {}: {e}", parent.display()),
                )
            })?;
            let staging_dir =
                parent.join(format!(".{repo}.cloning-{}", uuid::Uuid::new_v4().simple()));
            let remote_url = format!("{resolved_base_url}/{owner}/{repo}.git");
            let token_str = req
                .ephemeral_clone_token
                .as_ref()
                .map(|t| t.token.trim())
                .filter(|s| !s.is_empty());

            let mut cmd = Command::new("git");
            cmd.kill_on_drop(true);
            if let Some(tok) = token_str {
                let auth_b64 = B64_STD.encode(format!("x-access-token:{tok}"));
                cmd.env("GIT_CONFIG_COUNT", "1")
                    .env("GIT_CONFIG_KEY_0", "http.extraHeader")
                    .env("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {auth_b64}"));
            }
            cmd.arg("clone");
            if let Some(branch) = req.base_branch.as_deref() {
                cmd.arg("--branch").arg(branch);
            }
            cmd.arg("--")
                .arg(&remote_url)
                .arg(&staging_dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GCM_INTERACTIVE", "never");
            crate::process_util::background_command_hygiene(&mut cmd);

            let mut child = cmd.spawn().map_err(|e| {
                let _ = std::fs::remove_dir_all(&staging_dir);
                (
                    "CLONE_FAILED".to_string(),
                    format!("Failed to start Git clone for {slug}: {e}"),
                )
            })?;
            let mut stderr_pipe = child.stderr.take();
            let mut stderr_buf = Vec::new();
            let wait_outcome = tokio::time::timeout(clone_timeout, async {
                let drain = async {
                    if let Some(pipe) = stderr_pipe.as_mut() {
                        let _ = pipe.take(16_384).read_to_end(&mut stderr_buf).await;
                    }
                };
                let (_, status) = tokio::join!(drain, child.wait());
                status
            })
            .await;

            let status = match wait_outcome {
                Ok(Ok(status)) => status,
                Ok(Err(e)) => {
                    let _ = std::fs::remove_dir_all(&staging_dir);
                    return Err((
                        "CLONE_FAILED".to_string(),
                        format!("Failed waiting for Git clone of {slug}: {e}"),
                    ));
                }
                Err(_) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = std::fs::remove_dir_all(&staging_dir);
                    return Err((
                        "CLONE_TIMEOUT".to_string(),
                        format!("Downloading {slug} timed out after 3 minutes."),
                    ));
                }
            };

            if !status.success() {
                let _ = std::fs::remove_dir_all(&staging_dir);
                let stderr = String::from_utf8_lossy(&stderr_buf);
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
            std::fs::rename(&staging_dir, &target_dir).map_err(|e| {
                let _ = std::fs::remove_dir_all(&staging_dir);
                (
                    "CLONE_IO_ERROR".to_string(),
                    format!("Cannot finalize cloned folder {}: {e}", target_dir.display()),
                )
            })?;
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
