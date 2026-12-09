use std::path::Path;
use std::process::Command as StdCommand;
use std::sync::Arc;

use tempfile::TempDir;
use troupe_protocol::ws::{EnsureGithubRepoRequest, EphemeralGithubCloneToken};

use crate::acp::AcpManager;
use crate::web::project_registry::{ProjectHost, ProjectRegistry};
use crate::web::sink::WsRelaySink;

use super::*;

fn init_bare_repo_with_commit(dir: &Path) {
    let seed = dir.join("seed-src");
    let bare = dir.join("octocat").join("hello-world.git");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::create_dir_all(bare.parent().unwrap()).unwrap();

    assert!(StdCommand::new("git")
        .args(["init", "-b", "main"])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    std::fs::write(seed.join("README.md"), "# Hello Troupe Connect\n").unwrap();
    assert!(StdCommand::new("git")
        .args(["add", "README.md"])
        .current_dir(&seed)
        .status()
        .unwrap()
        .success());
    assert!(StdCommand::new("git")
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
    assert!(StdCommand::new("git")
        .args(["clone", "--bare", seed.to_str().unwrap(), bare.to_str().unwrap()])
        .status()
        .unwrap()
        .success());
}

#[test]
fn slug_validation_rejects_traversal_and_accepts_owner_repo() {
    assert_eq!(
        validate_repo_slug("gnoviawan/troupe.git").unwrap(),
        ("gnoviawan".to_string(), "troupe".to_string())
    );
    for bad in ["", "onlyowner", "../etc", "owner/..", "a/b/c", "owner/re po"] {
        assert!(validate_repo_slug(bad).is_err(), "should reject {bad:?}");
    }
}

#[test]
fn remote_url_slug_extraction_handles_https_ssh_and_local_git() {
    assert_eq!(
        extract_slug_from_remote_url("https://github.com/gnoviawan/troupe.git").as_deref(),
        Some("gnoviawan/troupe")
    );
    assert_eq!(
        extract_slug_from_remote_url("git@github.com:pingdotgg/t3code.git").as_deref(),
        Some("pingdotgg/t3code")
    );
    assert_eq!(
        extract_slug_from_remote_url("http://127.0.0.1:8787/git/octocat/hello-world.git")
            .as_deref(),
        Some("octocat/hello-world")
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
