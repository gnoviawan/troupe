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
    /// Renaming or starting the renamed app failed; this process goes on
    /// under the old name.
    Failed(String),
    /// The renamed app was started; this process must end without opening a window.
    Relaunched,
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

/// The path an earlier process left in `data_dir`, removed so it is read once.
pub(crate) fn take_marker(data_dir: &Path) -> Option<String> {
    let marker = data_dir.join(MARKER_FILE);
    let from = std::fs::read_to_string(&marker).ok()?;
    let _ = std::fs::remove_file(&marker);
    let from = from.trim();
    (!from.is_empty()).then(|| from.to_owned())
}

pub(crate) fn write_marker(data_dir: &Path, from: &Path) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(data_dir.join(MARKER_FILE), from.display().to_string());
}

/// Called at the top of `run()`, before any thread or window exists. On
/// [`Outcome::Relaunched`] the caller returns without building the app.
pub(crate) fn apply(identifier: &str) -> Outcome {
    if !cfg!(target_os = "macos") {
        return Outcome::Unchanged;
    }
    let data_dir = crate::rune_handoff::app_data_dir(identifier);
    if let Some(from) = data_dir.as_deref().and_then(take_marker) {
        return Outcome::Renamed { from };
    }
    let Ok(exe) = std::env::current_exe() else {
        return Outcome::Unchanged;
    };
    match plan(&exe, Path::exists) {
        Plan::Keep => Outcome::Unchanged,
        Plan::Translocated => Outcome::Skipped(format!(
            "{LEGACY_BUNDLE} runs translocated by macOS; move it to the Applications folder to rename it"
        )),
        Plan::TargetTaken(to) => Outcome::Skipped(format!(
            "{} already exists, so {LEGACY_BUNDLE} keeps its name",
            to.display()
        )),
        Plan::Rename { from, to } => rename_and_relaunch(&from, &to, data_dir.as_deref()),
    }
}

fn rename_and_relaunch(from: &Path, to: &Path, data_dir: Option<&Path>) -> Outcome {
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
    if let Some(dir) = data_dir {
        let _ = take_marker(dir);
    }
    // This process still runs from the old path; give it back.
    match std::fs::rename(to, from) {
        Ok(()) => Outcome::Failed(format!("{reason}; renamed the bundle back")),
        Err(error) => Outcome::Failed(format!(
            "{reason}; renaming {} back to {} failed too: {error}",
            to.display(),
            from.display()
        )),
    }
}

/// Boundary log, once the logger exists.
pub(crate) fn log_outcome(outcome: &Outcome) {
    match outcome {
        Outcome::Unchanged | Outcome::Relaunched => {}
        Outcome::Renamed { from } => {
            log::info!("[bundle] renamed {from} to {BUNDLE} and restarted from it")
        }
        Outcome::Skipped(reason) => log::info!("[bundle] kept the old app name: {reason}"),
        Outcome::Failed(reason) => log::warn!("[bundle] could not move to {BUNDLE}: {reason}"),
    }
}
