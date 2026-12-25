//! Which `gh` runs, and with what (gh-2269).

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::runner::{build_gh_search_path, GhCall, SpawnFailure, SystemGh};

/// A folder of a search path, by what it holds under the name `gh`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Folder {
    /// A program, one of two.
    Program(bool),
    /// A file nobody may run.
    PlainFile,
    /// Another folder.
    Directory,
    /// A link to a program that was uninstalled.
    DeadLink,
    Nothing,
    /// The folder doesn't exist.
    Missing,
    /// An empty entry, which a shell takes for the current folder.
    Empty,
}

impl Folder {
    const ALL: [Self; 8] = [
        Self::Program(false),
        Self::Program(true),
        Self::PlainFile,
        Self::Directory,
        Self::DeadLink,
        Self::Nothing,
        Self::Missing,
        Self::Empty,
    ];

    fn path(self, root: &Path) -> String {
        if self == Self::Empty {
            return String::new();
        }
        root.join(format!("{self:?}")).display().to_string()
    }

    fn create(self, root: &Path) {
        let path = PathBuf::from(self.path(root));
        if matches!(self, Self::Missing | Self::Empty) {
            return;
        }
        std::fs::create_dir(&path).expect("a folder");
        let gh = path.join("gh");
        match self {
            // The shell stands in for `gh`: it can tell what it was started with.
            Self::Program(_) => symlink("/bin/sh", gh).expect("a link"),
            Self::PlainFile => {
                std::fs::write(&gh, "").expect("a file");
                let mode = std::fs::Permissions::from_mode(0o644);
                std::fs::set_permissions(&gh, mode).expect("a mode");
            }
            Self::Directory => std::fs::create_dir(gh).expect("a folder"),
            Self::DeadLink => symlink(root.join("gone"), gh).expect("a link"),
            Self::Nothing | Self::Missing | Self::Empty => {}
        }
    }
}

fn folders() -> impl Strategy<Value = Vec<Folder>> {
    prop::collection::vec(prop::sample::select(Folder::ALL.to_vec()), 0..5)
}

/// Prints how it was started, one thing per line, then its input. Built-ins only: the search path
/// has no other program.
const REPORT: &str = r#"
printf '%s\n' "$0" "$PATH" "${GH_HOST-none}" "${GH_REPO-none}"
pwd -P
while IFS= read -r line; do printf '%s\n' "$line"; done
printf %s "$line"
"#;

fn check(
    users: &[Folder],
    fallback: &[Folder],
    host: Option<&str>,
    checkout: bool,
    input: Option<String>,
) -> Result<(), TestCaseError> {
    let root = tempfile::tempdir().expect("a folder");
    let root = root.path();
    for folder in Folder::ALL {
        folder.create(root);
    }
    let paths = |folders: &[Folder]| -> Vec<String> {
        folders.iter().map(|folder| folder.path(root)).collect()
    };
    let (own, standard) = (paths(users), paths(fallback));
    let standard: Vec<&str> = standard.iter().map(String::as_str).collect();
    let search_path = build_gh_search_path(&own.join(":"), &standard);

    let mut call = GhCall::new(host, ["-c", REPORT]);
    let mut cwd = std::env::temp_dir();
    if checkout {
        cwd = root.to_path_buf();
        call = call.in_checkout(&root.display().to_string(), Duration::from_secs(20));
    }
    if let Some(input) = &input {
        call = call.with_stdin(input.clone().into_bytes());
    }
    let result = SystemGh.run_with_search_path(&call, &search_path);

    let mut order: Vec<Folder> = Vec::new();
    for folder in users.iter().chain(fallback) {
        if *folder != Folder::Empty && !order.contains(folder) {
            order.push(*folder);
        }
    }
    let runnable = |folder: &&Folder| matches!(folder, Folder::Program(_));
    let Some(first) = order.iter().find(runnable) else {
        prop_assert!(matches!(result, Err(SpawnFailure::Missing)), "{result:?}");
        return Ok(());
    };
    let output = result.map_err(|error| TestCaseError::fail(format!("{error:?}")))?;
    prop_assert!(output.success, "{}", output.stderr);
    let expected = format!(
        "{}/gh\n{}\n{}\nnone\n{}\n{}",
        first.path(root),
        paths(&order).join(":"),
        host.unwrap_or("none"),
        cwd.canonicalize().expect("a folder").display(),
        input.unwrap_or_default(),
    );
    prop_assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// The first `gh` that can run is used, the user's own folders before the standard ones. It
    /// starts outside any checkout unless the call names one, and the tools it starts are looked
    /// up in the same folders, never in the current one.
    #[test]
    fn the_users_first_working_gh_runs(
        users in folders(),
        fallback in folders(),
        host in prop::option::of("[a-z]{1,8}\\.com"),
        checkout: bool,
        input in prop::option::of("[a-zé\n]{0,20}"),
    ) {
        check(&users, &fallback, host.as_deref(), checkout, input)?;
    }
}

/// The same holds when Troupe itself was started with a host and a repository for `gh`: neither
/// reaches a call. A process of its own, because other tests share this one's environment.
#[test]
fn nothing_is_taken_from_troupes_own_environment() {
    let (_crate, module) = module_path!().split_once("::").expect("a module");
    let property = format!("{module}::the_users_first_working_gh_runs");
    let run = std::process::Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", &property])
        .env("GH_HOST", "inherited.example")
        .env("GH_REPO", "inherited/repo")
        .output()
        .expect("the property runs");
    let report = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success(), "{report}");
    assert!(report.contains("1 passed"), "{report}");
}
