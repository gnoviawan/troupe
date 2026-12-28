//! The server's default paths agree (#3012, P1.3t), from 106879a57 (#839) and f569475d5
//! (#697): with no `--state-dir` and no path override, the sessions dir and the projects file
//! live in the state dir, and none of them resolves relative to the working directory.
//!
//! Every combination of `XDG_STATE_HOME` and `HOME` (unset, empty, absolute, relative) is
//! tried. Each runs in a child process of this test binary that starts from an empty
//! environment, so this process's environment never changes, tests that read it without a lock
//! are not raced, and no variable another test set for itself reaches the child.
//! The combinations with a relative value that `service_account_state_dir` still accepts are
//! #3296 and are checked by an ignored test.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{default_projects_file, default_sessions_dir, ServerConfig};

/// Set in a child process: [`probe`] prints the three defaults instead of returning.
const PROBE_ENV: &str = "TERMUL_PATHS_PROPS_PROBE";
const PROBE_MARK: &str = "paths-probe:";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Unset,
    Empty,
    Absolute,
    Relative,
}

const VALUES: [Value; 4] = [Value::Unset, Value::Empty, Value::Absolute, Value::Relative];

type Defaults = (PathBuf, Option<PathBuf>, Option<PathBuf>);

/// Not a check: run in a child process by [`resolve`], it prints the state dir, sessions dir
/// and projects file it resolves. Without [`PROBE_ENV`] it does nothing.
#[test]
fn probe() {
    if std::env::var_os(PROBE_ENV).is_none() {
        return;
    }
    // Any parsed config, then without `--state-dir`: only the env-based branches remain.
    let mut cfg = ServerConfig::from_args(["--state-dir".to_owned(), "/unused".to_owned()])
        .expect("a config");
    cfg.state_dir = None;
    let defaults: Defaults = (
        cfg.service_account_state_dir(),
        default_sessions_dir(),
        default_projects_file(),
    );
    println!(
        "{PROBE_MARK}{}",
        serde_json::to_string(&defaults).expect("json")
    );
}

/// An absolute directory to point variables at, also when `TMPDIR` is relative.
fn fixture_root() -> PathBuf {
    let tmp = std::env::temp_dir();
    std::env::current_dir()
        .expect("the working directory")
        .join(tmp)
        .join(format!("termul-paths-props-{}", std::process::id()))
}

/// The defaults a child process resolves with this `XDG_STATE_HOME` and `HOME`.
fn resolve(xdg: Value, home: Value, root: &Path) -> Defaults {
    let name = module_path!()
        .split_once("::")
        .map_or(module_path!(), |(_, rest)| rest);
    let mut child = Command::new(std::env::current_exe().expect("this test binary"));
    child
        .args([
            &format!("{name}::probe"),
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        // An empty environment: no path override, no `TERMUL_PROJECT_ROOT` a parallel test set
        // for itself, nothing but the variables under test and the temp dir the parent sees.
        .env_clear()
        .env(PROBE_ENV, "1");
    if let Some(tmp) = std::env::var_os("TMPDIR") {
        child.env("TMPDIR", tmp);
    }
    for (key, value, absolute) in [
        ("XDG_STATE_HOME", xdg, root.join("xdg")),
        ("HOME", home, root.join("home")),
    ] {
        match value {
            Value::Unset => child.env_remove(key),
            Value::Empty => child.env(key, ""),
            Value::Absolute => child.env(key, absolute),
            Value::Relative => child.env(key, format!("relative/{}", key.to_ascii_lowercase())),
        };
    }
    let output = child.output().expect("the probe runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        // libtest may print the probe's line after "test … probe ... " on the same line.
        .find_map(|line| line.split_once(PROBE_MARK).map(|(_, json)| json.trim()))
        .unwrap_or_else(|| {
            panic!(
                "no probe output for {xdg:?}, {home:?}: {stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            )
        });
    serde_json::from_str(line).expect("the probe's defaults")
}

/// The shared rule: the state dir is never relative (when the OS temp dir is not), and the
/// sessions dir and projects file are both inside it, or both absent.
fn agree((state, sessions, projects): &Defaults) -> Result<(), String> {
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
    let root = fixture_root();
    let failures: Vec<String> = combinations
        .filter_map(|(xdg, home)| {
            agree(&resolve(xdg, home, &root))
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
    let root = fixture_root();
    let base = root
        .join("home")
        .join(".local")
        .join("state")
        .join("termul");
    let (_, sessions, projects) = resolve(Value::Relative, Value::Absolute, &root);
    assert_eq!(sessions, Some(base.join("sessions")));
    assert_eq!(projects, Some(base.join("projects.json")));
    // A relative `HOME` never places the sessions dir either (the projects file still takes
    // it: #3296).
    let (_, sessions, _) = resolve(Value::Unset, Value::Relative, &root);
    assert_eq!(sessions, None);
}

/// Every combination, relative values included.
#[test]
#[ignore = "#3296: service_account_state_dir accepts a relative XDG_STATE_HOME or HOME, and default_projects_file a relative HOME"]
fn the_default_paths_share_one_root_with_relative_values() {
    check(all());
}
