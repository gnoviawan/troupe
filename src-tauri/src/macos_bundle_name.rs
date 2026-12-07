//! Renames a macOS app bundle still installed under the pre-0.5.0 name.
//!
//! 0.5.0 renamed `Termul Manager.app` to `Troupe.app`, but an update from
//! inside the app never renames the bundle: the updater plugin unpacks the new
//! `Troupe.app` over the path that is running, so the old
//! `/Applications/Termul Manager.app` stays, and Finder, Launchpad, Spotlight
//! and the Dock keep showing the old name. The DMG that the v0.4.60
//! `install.sh` downloads also holds the app under the old name
//! (`scripts/release/legacy-install-assets.sh`).
//!
//! [`apply`] runs before Tauri builds anything. When the running bundle is
//! `Termul Manager.app` and no `Troupe.app` sits next to it, it renames the
//! bundle (the code signature and the stapled ticket stay valid) and starts
//! the app again from the new path through LaunchServices, like Tauri's own
//! restart. The process that renamed ends there; the new one logs the rename.
//! The identifier, and with it every setting, project and sign-in, is
//! unchanged.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

/// The bundle name releases before 0.5.0 installed.
pub(crate) const LEGACY_BUNDLE: &str = "Termul Manager.app";
/// The bundle name releases from 0.5.0 install.
pub(crate) const BUNDLE: &str = "Troupe.app";
/// Written in the app data folder by the process that renamed, read and
/// removed by the process it started, which logs the rename.
const MARKER_FILE: &str = "bundle-renamed-from";

/// What to do with the running bundle.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Not a bundle under the old name (also every non-bundle build).
    Keep,
    /// macOS runs the app from a randomized read-only copy (App
    /// Translocation); renaming that copy would change nothing.
    Translocated,
    /// A bundle with the new name already sits next to this one. Nothing is
    /// renamed or removed: one of the two would be lost.
    TargetTaken(PathBuf),
    /// Rename `from` to `to`.
    Rename { from: PathBuf, to: PathBuf },
}

/// What [`apply`] did, for the log once the logger exists.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing to do.
    Unchanged,
    /// An earlier process renamed the bundle from this path and started this one.
    Renamed { from: String },
    /// The bundle keeps the old name, and why.
    Skipped(String),
    /// Renaming or starting the renamed app failed and the bundle has its
    /// old name again; this process goes on under the old name.
    Failed(String),
    /// The renamed app was started; this process must end without opening a window.
    Relaunched,
    /// The bundle was renamed, starting it failed and renaming it back failed
    /// too. This process runs from a path that no longer exists (resources,
    /// helper children and the Rune "classic app" path would all point at
    /// it), so it ends; the app opens again from the new name.
    Stranded(String),
}

impl Outcome {
    /// True when `run()` must return without building the app.
    pub(crate) fn ends_startup(&self) -> bool {
        matches!(self, Outcome::Relaunched | Outcome::Stranded(_))
    }
}

/// The `.app` bundle holding `exe`, when `exe` is `<bundle>.app/Contents/MacOS/<binary>`.
pub(crate) fn bundle_root(exe: &Path) -> Option<&Path> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name() != Some(OsStr::new("MacOS")) {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name() != Some(OsStr::new("Contents")) {
        return None;
    }
    let bundle = contents_dir.parent()?;
    let is_app = bundle
        .extension()
        .is_some_and(|extension| extension == "app");
    is_app.then_some(bundle)
}

/// Decide what to do for the binary at `exe`. `exists` is `Path::exists` in
/// production and a parameter so tests decide every case on any host.
pub(crate) fn plan(exe: &Path, exists: impl Fn(&Path) -> bool) -> Plan {
    let Some(bundle) = bundle_root(exe) else {
        return Plan::Keep;
    };
    if bundle.file_name() != Some(OsStr::new(LEGACY_BUNDLE)) {
        return Plan::Keep;
    }
    let translocated = bundle
        .components()
        .any(|component| component == Component::Normal(OsStr::new("AppTranslocation")));
    if translocated {
        return Plan::Translocated;
    }
    let to = bundle.with_file_name(BUNDLE);
    if exists(&to) {
        return Plan::TargetTaken(to);
    }
    Plan::Rename {
        from: bundle.to_path_buf(),
        to,
    }
}

/// The path an earlier process renamed the bundle from, if it left one.
pub(crate) fn read_marker(data_dir: &Path) -> Option<PathBuf> {
    let from = std::fs::read_to_string(data_dir.join(MARKER_FILE)).ok()?;
    let from = from.trim();
    (!from.is_empty()).then(|| PathBuf::from(from))
}

pub(crate) fn write_marker(data_dir: &Path, from: &Path) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(data_dir.join(MARKER_FILE), from.display().to_string());
}

pub(crate) fn clear_marker(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(MARKER_FILE));
}

/// The old bundle path when `marker` records the rename of the bundle that
/// runs `exe`. A marker another installation left (same identifier, another
/// folder) does not match, so it neither counts as this rename nor skips
/// [`plan`].
pub(crate) fn renamed_from(exe: &Path, marker: Option<&Path>) -> Option<PathBuf> {
    let marker = marker?;
    let bundle = bundle_root(exe)?;
    (marker.file_name() == Some(OsStr::new(LEGACY_BUNDLE))
        && marker.with_file_name(BUNDLE) == bundle)
        .then(|| marker.to_path_buf())
}

/// Called at the top of `run()`, before any thread or window exists. When
/// [`Outcome::ends_startup`] is true the caller returns without building the
/// app. The marker stays until [`log_outcome`] or [`record_without_logger`]
/// has recorded the rename.
pub(crate) fn apply(identifier: &str) -> Outcome {
    if !cfg!(target_os = "macos") {
        return Outcome::Unchanged;
    }
    let Ok(exe) = std::env::current_exe() else {
        return Outcome::Unchanged;
    };
    let data_dir = crate::rune_handoff::app_data_dir(identifier);
    match plan(&exe, Path::exists) {
        Plan::Keep => {
            let marker = data_dir.as_deref().and_then(read_marker);
            match renamed_from(&exe, marker.as_deref()) {
                Some(from) => Outcome::Renamed {
                    from: from.display().to_string(),
                },
                None => Outcome::Unchanged,
            }
        }
        Plan::Translocated => Outcome::Skipped(format!(
            "{LEGACY_BUNDLE} runs translocated by macOS; move it to the Applications folder to rename it"
        )),
        Plan::TargetTaken(to) => Outcome::Skipped(format!(
            "{} already exists, so {LEGACY_BUNDLE} keeps its name",
            to.display()
        )),
        Plan::Rename { from, to } => rename_and_relaunch(&exe, &from, &to, data_dir.as_deref()),
    }
}

fn rename_and_relaunch(exe: &Path, from: &Path, to: &Path, data_dir: Option<&Path>) -> Outcome {
    if let Err(error) = std::fs::rename(from, to) {
        return Outcome::Failed(format!(
            "could not rename {} to {}: {error}",
            from.display(),
            to.display()
        ));
    }
    if let Some(dir) = data_dir {
        write_marker(dir, from);
    }
    // Through LaunchServices, like Tauri's own restart on macOS: launchd owns
    // the new process and registers the bundle at its new path.
    let launched = Command::new("/usr/bin/open")
        .arg("-n")
        .arg(to)
        .arg("--args")
        .args(std::env::args_os().skip(1))
        .stdin(Stdio::null())
        .output();
    let reason = match launched {
        Ok(output) if output.status.success() => return Outcome::Relaunched,
        Ok(output) => format!(
            "open {} failed ({}): {}",
            to.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => format!("open {} failed: {error}", to.display()),
    };
    // This process still runs from the old path; give it back.
    let rollback = match std::fs::rename(to, from) {
        Ok(()) => {
            if let Some(dir) = data_dir {
                clear_marker(dir);
            }
            return Outcome::Failed(format!("{reason}; renamed the bundle back"));
        }
        Err(error) => error,
    };
    // The bundle is stuck at the new path. Start its binary directly, as
    // Tauri's restart does when LaunchServices fails.
    let new_exe = exe
        .file_name()
        .map(|binary| to.join("Contents/MacOS").join(binary));
    let spawned = match &new_exe {
        Some(path) => spawn_detached(path),
        None => Err(std::io::Error::other("the running binary has no file name")),
    };
    match spawned {
        Ok(()) => {
            // The relaunch succeeded, but neither failure would be recorded:
            // the new process only logs the rename from the marker, which stays.
            if let Some(dir) = data_dir {
                crate::rune_handoff::log_line(
                    dir,
                    &format!(
                        "[bundle] {reason}; renaming {} back to {} failed ({rollback}); started {} directly",
                        to.display(),
                        from.display(),
                        new_exe.as_deref().unwrap_or(to).display()
                    ),
                );
            }
            Outcome::Relaunched
        }
        Err(error) => {
            if let Some(dir) = data_dir {
                clear_marker(dir);
            }
            Outcome::Stranded(format!(
                "{reason}; renaming {} back to {} failed ({rollback}); starting {} failed ({error}). Open {} again",
                to.display(),
                from.display(),
                new_exe.as_deref().unwrap_or(to).display(),
                to.display()
            ))
        }
    }
}

#[cfg(unix)]
fn spawn_detached(binary: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    Command::new(binary)
        .args(std::env::args_os().skip(1))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(not(unix))]
fn spawn_detached(_binary: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("app bundles exist only on macOS"))
}

/// The line to record for `outcome`, and whether it is a warning.
pub(crate) fn message(outcome: &Outcome) -> Option<(bool, String)> {
    match outcome {
        Outcome::Unchanged | Outcome::Relaunched => None,
        Outcome::Renamed { from } => Some((
            false,
            format!("[bundle] renamed {from} to {BUNDLE} and restarted from it"),
        )),
        Outcome::Skipped(reason) => {
            Some((false, format!("[bundle] kept the old app name: {reason}")))
        }
        Outcome::Failed(reason) => Some((
            true,
            format!("[bundle] could not move to {BUNDLE}: {reason}"),
        )),
        Outcome::Stranded(reason) => Some((
            true,
            format!("[bundle] moved to {BUNDLE} but could not start it: {reason}"),
        )),
    }
}

/// Boundary log once the logger exists, then drop the rename marker.
pub(crate) fn log_outcome(outcome: &Outcome, identifier: &str) {
    match message(outcome) {
        Some((true, line)) => log::warn!("{line}"),
        Some((false, line)) => log::info!("{line}"),
        None => {}
    }
    forget_rename(outcome, identifier);
}

/// For a start that ends before the logger exists (the Rune handoff, or
/// [`Outcome::Stranded`]): append the line to the handoff log in the app data
/// folder (`rune/handoff.log`), then drop the rename marker.
pub(crate) fn record_without_logger(outcome: &Outcome, identifier: &str) {
    if let Some(dir) = crate::rune_handoff::app_data_dir(identifier) {
        record_in(outcome, &dir);
    }
}

/// [`record_without_logger`] for a known app data folder. The rename marker
/// is dropped only once the line is written, so a start whose write failed
/// leaves it for the next start to record.
pub(crate) fn record_in(outcome: &Outcome, data_dir: &Path) {
    let Some((_, line)) = message(outcome) else {
        return;
    };
    if crate::rune_handoff::try_log_line(data_dir, &line).is_ok()
        && matches!(outcome, Outcome::Renamed { .. })
    {
        clear_marker(data_dir);
    }
}

fn forget_rename(outcome: &Outcome, identifier: &str) {
    if matches!(outcome, Outcome::Renamed { .. }) {
        if let Some(dir) = crate::rune_handoff::app_data_dir(identifier) {
            clear_marker(&dir);
        }
    }
}
