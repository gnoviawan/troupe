//! The server's default paths agree (#3012, P1.3t), from 106879a57 (#839) and f569475d5
//! (#697): with no `--state-dir` and no path override, the sessions dir and the projects file
//! live in the state dir, and none of them resolves relative to the working directory.
//!
//! Every combination of `XDG_STATE_HOME` and `HOME` (unset, empty, absolute, relative) is
//! tried, under the config tests' env lock. The combinations with a relative value that
//! `service_account_state_dir` still accepts are #3296 and are checked by an ignored test.

use std::path::{Path, PathBuf};

use super::tests::lock_env;
use super::{default_projects_file, default_sessions_dir, ServerConfig};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Unset,
    Empty,
    Absolute,
    Relative,
}

const VALUES: [Value; 4] = [Value::Unset, Value::Empty, Value::Absolute, Value::Relative];

fn set(key: &str, value: Value, absolute: &Path) {
    match value {
        Value::Unset => std::env::remove_var(key),
        Value::Empty => std::env::set_var(key, ""),
        Value::Absolute => std::env::set_var(key, absolute),
        Value::Relative => std::env::set_var(key, format!("relative/{}", key.to_ascii_lowercase())),
    }
}

/// The state dir, sessions dir and projects file for one combination.
fn resolve(
    cfg: &ServerConfig,
    xdg: Value,
    home: Value,
    root: &Path,
) -> (PathBuf, Option<PathBuf>, Option<PathBuf>) {
    set("XDG_STATE_HOME", xdg, &root.join("xdg"));
    set("HOME", home, &root.join("home"));
    (
        cfg.service_account_state_dir(),
        default_sessions_dir(),
        default_projects_file(),
    )
}

/// The shared rule: the state dir is never relative (when the OS temp dir is not), and the
/// sessions dir and projects file are both inside it, or both absent.
fn agree(
    state: &Path,
    sessions: &Option<PathBuf>,
    projects: &Option<PathBuf>,
) -> Result<(), String> {
    if std::env::temp_dir().is_absolute() && !state.is_absolute() {
        return Err(format!("the state dir {} is relative", state.display()));
    }
    match (sessions, projects) {
        (Some(sessions), Some(projects)) => {
            if *sessions != state.join("sessions") || *projects != state.join("projects.json") {
                return Err(format!(
                    "{} and {} are not in {}",
                    sessions.display(),
                    projects.display(),
                    state.display()
                ));
            }
        }
        (None, None) => {}
        (sessions, projects) => {
            return Err(format!(
                "only one default exists: {sessions:?}, {projects:?}"
            ))
        }
    }
    Ok(())
}

fn check(combinations: impl Iterator<Item = (Value, Value)>) {
    let _env = lock_env();
    let root = std::env::temp_dir().join(format!("termul-paths-props-{}", std::process::id()));
    // Any parsed config, then without `--state-dir`: only the env-based branches remain.
    let mut cfg = ServerConfig::from_args([
        "--state-dir".to_owned(),
        root.to_string_lossy().into_owned(),
    ])
    .expect("a config");
    cfg.state_dir = None;
    let failures: Vec<String> = combinations
        .filter_map(|(xdg, home)| {
            let (state, sessions, projects) = resolve(&cfg, xdg, home, &root);
            agree(&state, &sessions, &projects)
                .err()
                .map(|why| format!("XDG_STATE_HOME {xdg:?}, HOME {home:?}: {why}"))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

fn all() -> impl Iterator<Item = (Value, Value)> {
    VALUES
        .into_iter()
        .flat_map(|xdg| VALUES.into_iter().map(move |home| (xdg, home)))
}

/// Without a relative value, the three defaults share one root.
#[test]
fn the_default_paths_share_one_root() {
    check(all().filter(|&(xdg, home)| xdg != Value::Relative && home != Value::Relative));
}

/// A relative `XDG_STATE_HOME` is ignored by the sessions and projects defaults, which fall
/// back to an absolute `HOME` (#839), and a relative `HOME` by the sessions default.
#[test]
fn relative_state_values_are_ignored_where_839_fixed_them() {
    let _env = lock_env();
    let root = std::env::temp_dir().join(format!("termul-paths-props-rel-{}", std::process::id()));
    set("XDG_STATE_HOME", Value::Relative, &root);
    set("HOME", Value::Absolute, &root.join("home"));
    let base = root
        .join("home")
        .join(".local")
        .join("state")
        .join("termul");
    assert_eq!(default_sessions_dir(), Some(base.join("sessions")));
    assert_eq!(default_projects_file(), Some(base.join("projects.json")));
    // A relative `HOME` never places the sessions dir either (the projects file still takes
    // it: #3296).
    set("XDG_STATE_HOME", Value::Unset, &root);
    set("HOME", Value::Relative, &root);
    assert_eq!(default_sessions_dir(), None);
}

/// Every combination, relative values included.
#[test]
#[ignore = "#3296: service_account_state_dir accepts a relative XDG_STATE_HOME or HOME, and default_projects_file a relative HOME"]
fn the_default_paths_share_one_root_with_relative_values() {
    check(all());
}
