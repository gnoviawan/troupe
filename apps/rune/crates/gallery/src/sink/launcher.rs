//! Where a new chat runs, in the states the launcher's foot row has.

use ui::composer::view::{ComputerChoice, Mode, RepoChoice, Workspace, WorktreeChoice};

/// The workspace of one of the composer section's launcher states.
pub fn workspace(name: &str) -> Workspace {
    let git = Workspace { is_git_repo: true, existing_reason: Some("No worktrees yet".into()), ..Workspace::default() };
    match name {
        "launcher, new worktree" | "launcher, starting" => Workspace {
            mode: Mode::New,
            base: Some("dev".into()),
            bases: [("dev", "dev (current)"), ("main", "main"), ("feat/composer", "feat/composer"), ("release/0.9", "release/0.9")].map(|(v, l)| (v.into(), l.into())).into(),
            ..git
        },
        "launcher, worktree" => Workspace {
            mode: Mode::Existing,
            worktrees: [("charming-hamilton", false), ("rune-fold", false), ("outside-checkout", true)].map(|(n, disabled)| WorktreeChoice { id: n.into(), label: n.into(), disabled }).into(),
            existing_reason: None,
            ..git
        },
        "launcher, detached" => Workspace { mode: Mode::New, detached: true, ..git },
        "launcher, computers" | "launcher, narrow" => Workspace {
            computers: [("build-box", "Online · Same Wi-Fi", true), ("studio-mac", "Offline", false)]
                .map(|(n, status, online)| ComputerChoice { id: n.into(), label: n.into(), status: status.into(), online })
                .into(),
            ..git
        },
        "launcher, repository" => Workspace {
            repos: [("acme/app", true), ("acme/website", false)].map(|(n, cloned)| RepoChoice { full_name: n.into(), cloned }).into(),
            repo: Some("acme/website".into()),
            current_project_label: Some("troupe".into()),
            ..git
        },
        "launcher, crowded" => Workspace {
            detached: true,
            mode: Mode::New,
            computers: workspace("launcher, computers").computers,
            repo: Some("acme-industries/customer-portal".into()),
            repos: vec![RepoChoice { full_name: "acme-industries/customer-portal".into(), cloned: false }],
            ..git
        },
        _ => git,
    }
}
