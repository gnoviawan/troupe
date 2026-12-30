use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command as StdCommand;
use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;
use troupe_protocol::ws::{EnsureGithubRepoRequest, EphemeralGithubCloneToken};

use crate::acp::AcpManager;
use crate::web::project_registry::{ProjectHost, ProjectRegistry};
use crate::web::sink::WsRelaySink;

use super::clone::*;
use super::repo_list::{build_repos_reply, parse_gh_api_repos, parse_gh_list_repos, ListedGhRepo};

/// Fixture git with the host's inherited repository-location variables
/// cleared, like the production commands.
fn git() -> StdCommand {
    let mut cmd = StdCommand::new("git");
    for key in crate::worktree::git::REPOSITORY_LOCATION_ENV {
        cmd.env_remove(key);
    }
    cmd
}

fn init_bare_repo_with_commit(dir: &Path) {
    let seed = dir.join("seed-src");
    let bare = dir.join("octocat").join("hello-world.git");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::create_dir_all(bare.parent().unwrap()).unwrap();

    assert!(git()
        .args(["init", "-b", "main"])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    std::fs::write(seed.join("README.md"), "# Hello Troupe Connect\n").unwrap();
    assert!(git()
        .args(["add", "README.md"])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    assert!(git()
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@usetroupe.dev",
            "commit",
            "-m",
            "init"
        ])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    assert!(git()
        .args(["clone", "--bare", seed.to_str().unwrap(), bare.to_str().unwrap()])
        .status()
        .unwrap()
        .success());
}

#[test]
fn slug_validation_preserves_dot_git_repo_names_and_rejects_traversal() {
    assert_eq!(
        validate_repo_slug("gnoviawan/troupe").unwrap(),
        ("gnoviawan".to_string(), "troupe".to_string())
    );
    assert_eq!(
        validate_repo_slug("acme/widget.git").unwrap(),
        ("acme".to_string(), "widget.git".to_string())
    );
    for bad in [
        "",
        "onlyowner",
        "../etc",
        "owner/..",
        "owner/.git",
        "a/b/c",
        "owner/re po",
    ] {
        assert!(validate_repo_slug(bad).is_err(), "should reject {bad:?}");
    }
}

#[test]
fn validate_clone_base_url_enforces_exact_loopback_hosts_and_https() {
    assert!(validate_clone_base_url("https://github.com/").is_ok());
    assert!(validate_clone_base_url("http://127.0.0.1:8787/git").is_ok());
    assert!(validate_clone_base_url("http://localhost:8787").is_ok());
    assert!(validate_clone_base_url("http://[::1]:8787").is_ok());
    for bad in [
        "http://localhost.evil.com",
        "http://127.0.0.1.evil.com",
        "http://evil.example.com",
        "https://user:pass@github.com",
        "https://github.com?foo=bar",
        "https://github.com#frag",
    ] {
        assert!(
            validate_clone_base_url(bad).is_err(),
            "should reject non-HTTPS/non-loopback URL {bad:?}"
        );
    }
}

#[test]
fn remote_url_identity_extraction_strips_single_git_suffix_and_normalizes_host() {
    assert_eq!(
        extract_repo_identity_from_remote_url("https://GitHub.com/gnoviawan/troupe.git"),
        Some(RepoIdentity {
            host: "github.com".into(),
            slug: "gnoviawan/troupe".into(),
        })
    );
    assert_eq!(
        extract_repo_identity_from_remote_url("https://github.com/acme/widget.git.git"),
        Some(RepoIdentity {
            host: "github.com".into(),
            slug: "acme/widget.git".into(),
        })
    );
    assert_eq!(
        extract_repo_identity_from_remote_url("git@github.com:acme/widget.git.git"),
        Some(RepoIdentity {
            host: "github.com".into(),
            slug: "acme/widget.git".into(),
        })
    );
    assert_eq!(
        extract_repo_identity_from_remote_url("git@ghe.corp.example:pingdotgg/t3code.git"),
        Some(RepoIdentity {
            host: "ghe.corp.example".into(),
            slug: "pingdotgg/t3code".into(),
        })
    );
    assert_eq!(
        extract_repo_identity_from_remote_url("http://127.0.0.1:8787/git/octocat/hello-world.git"),
        Some(RepoIdentity {
            host: "127.0.0.1:8787".into(),
            slug: "octocat/hello-world".into(),
        })
    );
}

#[tokio::test]
async fn ensure_repo_clones_registers_creates_worktree_and_never_persists_token() {
    let tmp = TempDir::new().unwrap();
    let remotes = tmp.path().join("remotes");
    let workspace = tmp.path().join("workspace");
    init_bare_repo_with_commit(&remotes);

    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());

    let secret_token = "ghs_super_secret_ephemeral_token_991122";
    let base_url = format!("file://{}", remotes.display());
    let reply = ensure_github_repo(
        EnsureGithubRepoRequest {
            repo_full_name: "octocat/hello-world".into(),
            base_branch: Some("main".into()),
            create_worktree: true,
            ephemeral_clone_token: Some(EphemeralGithubCloneToken {
                token: secret_token.into(),
                expires_at_ms: 9_999_999_999_999,
            }),
            clone_base_url: None,
        },
        &workspace,
        &base_url,
        ProjectHost {
            registry: &registry,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
    )
    .await
    .expect("clone + register + worktree should succeed");

    assert!(reply.cloned);
    assert_eq!(reply.project_name, "hello-world");
    assert!(reply.worktree_path.is_some());
    assert!(reply
        .worktree_branch
        .as_deref()
        .is_some_and(|b| b.starts_with("troupe/")));

    let git_config =
        std::fs::read_to_string(Path::new(&reply.project_path).join(".git/config")).unwrap();
    assert!(
        !git_config.contains(secret_token),
        ".git/config must never contain ephemeral clone token"
    );
    assert!(
        !git_config.contains("extraHeader"),
        ".git/config must never persist extraHeader"
    );

    // Second call for the same slug is idempotent (`cloned == false`) and reuses project_id.
    let second = ensure_github_repo(
        EnsureGithubRepoRequest {
            repo_full_name: "Octocat/Hello-World".into(),
            base_branch: None,
            create_worktree: false,
            ephemeral_clone_token: None,
            clone_base_url: None,
        },
        &workspace,
        &base_url,
        ProjectHost {
            registry: &registry,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
    )
    .await
    .expect("idempotent ensure_repo");
    assert!(!second.cloned);
    assert_eq!(second.project_id, reply.project_id);
    assert_eq!(
        registered_repo_slugs(&registry),
        vec!["octocat/hello-world".to_string()]
    );
}

#[tokio::test]
async fn ensure_repo_isolates_distinct_git_hosts_and_rejects_corrupt_target_dirs() {
    let tmp = TempDir::new().unwrap();
    let remotes_a = tmp.path().join("remotes-a");
    let remotes_b = tmp.path().join("remotes-b");
    let workspace_a = tmp.path().join("workspace-a");
    let workspace_b = tmp.path().join("workspace-b");
    init_bare_repo_with_commit(&remotes_a);
    init_bare_repo_with_commit(&remotes_b);

    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());

    let base_a = format!("file://{}", remotes_a.display());
    let base_b = format!("file://{}", remotes_b.display());

    // Clone from host A into workspace_a
    let first = ensure_github_repo(
        EnsureGithubRepoRequest {
            repo_full_name: "octocat/hello-world".into(),
            base_branch: Some("main".into()),
            create_worktree: false,
            ephemeral_clone_token: None,
            clone_base_url: None,
        },
        &workspace_a,
        &base_a,
        ProjectHost {
            registry: &registry,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
    )
    .await
    .expect("clone from host A");
    assert!(first.cloned);

    // Ensuring the same owner/repo from host B must NOT adopt host A's checkout
    let second = ensure_github_repo(
        EnsureGithubRepoRequest {
            repo_full_name: "octocat/hello-world".into(),
            base_branch: Some("main".into()),
            create_worktree: false,
            ephemeral_clone_token: None,
            clone_base_url: None,
        },
        &workspace_b,
        &base_b,
        ProjectHost {
            registry: &registry,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
    )
    .await
    .expect("clone from host B");
    assert!(second.cloned);
    assert_ne!(second.project_id, first.project_id);

    // A non-empty corrupt/conflicting target directory must fail with CLONE_TARGET_CONFLICT
    let workspace_corrupt = tmp.path().join("workspace-corrupt");
    let conflict_dir = workspace_corrupt.join("octocat").join("hello-world");
    std::fs::create_dir_all(conflict_dir.join(".git")).unwrap();
    std::fs::write(conflict_dir.join("unrelated.txt"), "not a valid repo").unwrap();
    let registry_fresh = Arc::new(ProjectRegistry::new());
    let (code, _) = ensure_github_repo(
        EnsureGithubRepoRequest {
            repo_full_name: "octocat/hello-world".into(),
            base_branch: Some("main".into()),
            create_worktree: false,
            ephemeral_clone_token: None,
            clone_base_url: None,
        },
        &workspace_corrupt,
        &base_a,
        ProjectHost {
            registry: &registry_fresh,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
    )
    .await
    .expect_err("corrupt target dir must not be adopted");
    assert_eq!(code, "CLONE_TARGET_CONFLICT");
}

#[tokio::test]
async fn ensure_repo_bounds_the_wait_for_another_ensure_of_the_same_repo() {
    let lock = inflight_lock("octocat/busy-repo");
    let _held = lock.lock().await;

    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("workspace");
    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());

    let (code, _) = tokio::time::timeout(
        Duration::from_secs(10),
        ensure_github_repo_with_timeout(
            EnsureGithubRepoRequest {
                repo_full_name: "octocat/busy-repo".into(),
                base_branch: None,
                create_worktree: false,
                ephemeral_clone_token: None,
                clone_base_url: None,
            },
            &workspace,
            "https://github.com",
            ProjectHost {
                registry: &registry,
                acp: &acp,
                pty: &pty,
                relay: &relay,
            },
            Duration::from_millis(200),
        ),
    )
    .await
    .expect("a queued ensure must not wait for the holder")
    .expect_err("a queued ensure past its wait must fail");
    assert_eq!(code, "CLONE_IN_PROGRESS");
}

#[tokio::test]
async fn ensure_repo_timeout_kills_clone_and_cleans_staging_dir() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _hang_server = tokio::spawn(async move {
        if let Ok((_socket, _)) = listener.accept().await {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });

    let tmp = TempDir::new().unwrap();
    let workspace = tmp.path().join("workspace");
    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());

    let (code, _) = ensure_github_repo_with_timeout(
        EnsureGithubRepoRequest {
            repo_full_name: "octocat/slow-repo".into(),
            base_branch: None,
            create_worktree: false,
            ephemeral_clone_token: Some(EphemeralGithubCloneToken {
                token: "ghs_timeout_test_secret".into(),
                expires_at_ms: 9_999_999_999_999,
            }),
            clone_base_url: Some(format!("http://127.0.0.1:{}", addr.port())),
        },
        &workspace,
        "https://github.com",
        ProjectHost {
            registry: &registry,
            acp: &acp,
            pty: &pty,
            relay: &relay,
        },
        Duration::from_millis(120),
    )
    .await
    .expect_err("stalled git server should time out");
    assert_eq!(code, "CLONE_TIMEOUT");

    let owner_dir = workspace.join("octocat");
    assert!(!owner_dir.join("slow-repo").exists());
    let leftovers: Vec<_> = std::fs::read_dir(&owner_dir)
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(
        leftovers.is_empty(),
        "staging directories must be cleaned on timeout, found {leftovers:?}"
    );
}

#[test]
fn gh_api_and_repo_list_parsers_include_org_and_collaborator_repos() {
    let api_json = br#"[
        {
            "full_name": "acme-org/platform",
            "owner": { "login": "acme-org", "type": "Organization" },
            "default_branch": "dev",
            "private": true,
            "description": "Org monorepo",
            "updated_at": "2026-10-01T12:00:00Z"
        },
        {
            "full_name": "gnoviawan/troupe",
            "owner": { "login": "gnoviawan", "type": "User" },
            "default_branch": "main",
            "private": false,
            "description": "  ",
            "updated_at": "2026-10-02T12:00:00Z"
        }
    ]"#;
    let parsed_api = parse_gh_api_repos(api_json).expect("valid gh api user/repos response");
    assert_eq!(parsed_api.len(), 2);
    assert_eq!(parsed_api[0].full_name, "acme-org/platform");
    assert_eq!(parsed_api[0].owner, "acme-org");
    assert_eq!(parsed_api[0].name, "platform");
    assert_eq!(parsed_api[0].default_branch, "dev");
    assert!(parsed_api[0].is_private);
    assert_eq!(parsed_api[0].description.as_deref(), Some("Org monorepo"));
    assert!(!parsed_api[0].user_owned);
    assert!(parsed_api[1].user_owned);
    assert_eq!(parsed_api[1].description, None);

    let fallback_json = br#"[{
        "nameWithOwner": "gnoviawan/troupe",
        "name": "troupe",
        "owner": { "login": "gnoviawan" },
        "defaultBranchRef": { "name": "dev" },
        "isPrivate": false,
        "description": "Agentic workspace"
    }]"#;
    let parsed_list = parse_gh_list_repos(fallback_json).expect("valid gh repo list fallback");
    assert_eq!(parsed_list.len(), 1);
    assert_eq!(parsed_list[0].full_name, "gnoviawan/troupe");
    assert_eq!(parsed_list[0].default_branch, "dev");
}

fn test_host<'a>(
    registry: &'a Arc<ProjectRegistry>,
    acp: &'a Arc<AcpManager>,
    pty: &'a Arc<crate::pty::PtyManager>,
    relay: &'a Arc<WsRelaySink>,
) -> ProjectHost<'a> {
    ProjectHost { registry, acp, pty, relay }
}

fn ensure_req(slug: &str, branch: Option<&str>, create_worktree: bool) -> EnsureGithubRepoRequest {
    EnsureGithubRepoRequest {
        repo_full_name: slug.into(),
        base_branch: branch.map(Into::into),
        create_worktree,
        ephemeral_clone_token: None,
        clone_base_url: None,
    }
}

#[test]
fn git_commands_clear_inherited_repository_location_variables() {
    let cmd = git_command();
    let removed: Vec<_> = cmd
        .as_std()
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"] {
        assert!(removed.iter().any(|k| k == key), "{key} must be cleared, got {removed:?}");
    }
}

#[tokio::test]
async fn stderr_capture_keeps_the_head_and_drains_the_rest() {
    let (mut reader, mut writer) = tokio::io::duplex(1024);
    let producer = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        writer.write_all(&vec![b'e'; 200_000]).await.unwrap();
    });
    let kept = tokio::time::timeout(Duration::from_secs(5), drain_capped(&mut reader, 16_384))
        .await
        .expect("drain finishes");
    tokio::time::timeout(Duration::from_secs(5), producer)
        .await
        .expect("a writer past the cap is never blocked")
        .unwrap();
    assert_eq!(kept.len(), 16_384);
}

#[cfg(unix)]
#[tokio::test]
async fn ensure_repo_refuses_an_owner_folder_symlinked_outside_the_workspace() {
    let tmp = TempDir::new().unwrap();
    let remotes = tmp.path().join("remotes");
    let workspace = tmp.path().join("workspace");
    let outside = tmp.path().join("outside");
    init_bare_repo_with_commit(&remotes);
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, workspace.join("octocat")).unwrap();

    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());
    let (code, _) = ensure_github_repo(
        ensure_req("octocat/hello-world", Some("main"), false),
        &workspace,
        &format!("file://{}", remotes.display()),
        test_host(&registry, &acp, &pty, &relay),
    )
    .await
    .expect_err("a symlinked owner folder must not be cloned through");
    assert_eq!(code, "CLONE_TARGET_OUTSIDE_WORKSPACE");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

#[tokio::test]
async fn ensure_repo_starts_a_worktree_from_a_remote_only_base_branch() {
    let tmp = TempDir::new().unwrap();
    let remotes = tmp.path().join("remotes");
    let workspace = tmp.path().join("workspace");
    init_bare_repo_with_commit(&remotes);
    let base_url = format!("file://{}", remotes.display());

    let registry = Arc::new(ProjectRegistry::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let pty = crate::web::test_pty_manager();
    let relay = Arc::new(WsRelaySink::new());
    let first = ensure_github_repo(
        ensure_req("octocat/hello-world", Some("main"), false),
        &workspace,
        &base_url,
        test_host(&registry, &acp, &pty, &relay),
    )
    .await
    .expect("initial clone");

    let seed = remotes.join("seed-src");
    let bare = remotes.join("octocat").join("hello-world.git");
    assert!(git().args(["branch", "dev"]).current_dir(&seed).status().unwrap().success());
    assert!(git()
        .args(["push", bare.to_str().unwrap(), "dev"])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    assert!(git()
        .args(["fetch", "origin"])
        .current_dir(&first.project_path)
        .status()
        .unwrap()
        .success());

    let reply = ensure_github_repo(
        ensure_req("octocat/hello-world", Some("dev"), true),
        &workspace,
        &base_url,
        test_host(&registry, &acp, &pty, &relay),
    )
    .await
    .expect("origin/dev without a local dev branch still starts a worktree");
    assert!(!reply.cloned);
    assert!(reply.worktree_path.as_deref().is_some_and(|p| Path::new(p).join("README.md").exists()));
}

#[test]
fn repos_reply_login_is_never_guessed_from_repository_owners() {
    let listed = vec![ListedGhRepo {
        full_name: "acme/app".into(),
        owner: "acme".into(),
        name: "app".into(),
        default_branch: "main".into(),
        is_private: false,
        description: None,
        user_owned: true,
    }];
    let reply = build_repos_reply(&BTreeMap::new(), listed.clone(), None);
    assert_eq!(reply.login, None, "an unknown gh login stays unset");
    assert_eq!(reply.repos.len(), 1);
    let reply = build_repos_reply(&BTreeMap::new(), listed, Some("gnoviawan".into()));
    assert_eq!(reply.login.as_deref(), Some("gnoviawan"));
}
