use super::{EnsureGithubRepoRequest, EphemeralGithubCloneToken};

#[test]
fn ephemeral_github_clone_token_redacts_secret_in_debug() {
    let token = EphemeralGithubCloneToken {
        token: "ghs_super_secret_installation_token_12345".into(),
        expires_at_ms: 1_900_000_000_000,
    };
    let req = EnsureGithubRepoRequest {
        repo_full_name: "gnoviawan/troupe".into(),
        create_worktree: true,
        base_branch: Some("dev".into()),
        ephemeral_clone_token: Some(token.clone()),
        clone_base_url: None,
    };
    for debug_str in [format!("{token:?}"), format!("{req:?}")] {
        assert!(
            !debug_str.contains("ghs_super_secret_installation_token_12345"),
            "token leaked in debug output: {debug_str}"
        );
        assert!(debug_str.contains("<redacted>"));
    }
}
