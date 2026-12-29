//! "Switch back to the classic app": the way back from a handoff (`src-tauri/src/rune_handoff`).
//! The classic app starts this one with its own exe in `TROUPE_CLASSIC_EXE`. The switch writes
//! `client: "react"` into `<data dir>/ui-choice.json`, keeping the file's other fields, quits,
//! and once the server has stopped (it holds the data-dir lock the classic app takes) starts
//! the classic exe. It is in the macOS app menu and in Settings, About.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use rune::Tx;
use serde_json::Value;
use troupe_app::State;

pub const CHOICE_FILE: &str = "ui-choice.json";
pub const CLASSIC_EXE_ENV: &str = "TROUPE_CLASSIC_EXE";
/// Tells the classic app to wait until this app's server lets go of the data dir.
pub const WAIT_UNLOCK_ENV: &str = "TROUPE_RUNE_HANDOFF_WAIT";
pub const LABEL: &str = "Switch back to the classic app";

/// What the AppImage runtime sets for the app it mounts: the `.AppImage` file, the mount, the
/// name it ran as and the folder it ran from. A start of the image sets them afresh.
pub const APPIMAGE_ENV: &str = "APPIMAGE";
pub const APPDIR_ENV: &str = "APPDIR";
const APPIMAGE_VARS: [&str; 4] = [APPIMAGE_ENV, APPDIR_ENV, "ARGV0", "OWD"];
/// The AppImage runtime mounts the image at `<temp dir>/.mount_<name><random>`.
const MOUNT_PREFIX: &str = ".mount_";

/// The classic app that opened this one, as recorded at startup. What to start is decided at
/// switch time ([`Classic::target`]), as files can go in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classic {
    /// The exe the classic app recorded (`TROUPE_CLASSIC_EXE`).
    pub exe: PathBuf,
    /// The `.AppImage` file (`$APPIMAGE`), when absolute.
    pub image: Option<PathBuf>,
    /// Whether `exe` sits inside the classic app's temporary AppImage mount.
    pub in_mount: bool,
    /// Folders of the old mount, as given and resolved: variables pointing into them are
    /// dropped from the launch.
    pub stale: Vec<PathBuf>,
}

impl Classic {
    /// The file to start, checked to exist now. An AppImage records its exe inside its temporary
    /// mount (`$APPDIR/usr/bin/troupe`): run directly, its WebKit cannot find its helper
    /// processes (their paths are relative to the folder `AppRun` enters), and the mount goes
    /// once nothing from it runs. Then only the `.AppImage` file can start it. The errors name
    /// no paths.
    pub fn target(&self) -> Result<PathBuf, &'static str> {
        if self.in_mount {
            let Some(image) = &self.image else {
                return Err("the classic app ran as an AppImage but did not say where its file is");
            };
            if !image.is_file() {
                return Err("the classic AppImage file is gone");
            }
            return Ok(image.clone());
        }
        if self.exe.is_file() {
            Ok(self.exe.clone())
        } else {
            Err("the classic app is no longer where it started from")
        }
    }
}

/// The classic app, when it opened this one: `TROUPE_CLASSIC_EXE` must be absolute.
pub fn classic_exe(env: impl Fn(&str) -> Option<String>) -> Option<Classic> {
    let set = |name: &str| {
        env(name)
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let exe = set(CLASSIC_EXE_ENV)?;
    let image = set(APPIMAGE_ENV);
    let appdir = set(APPDIR_ENV);
    let mut tmp_dirs = vec![PathBuf::from("/tmp")];
    tmp_dirs.extend(set("TMPDIR"));
    let mount = find_mount(&exe, appdir.as_deref(), &tmp_dirs);
    let in_mount = !mount.is_empty();
    let mut stale = mount;
    for dir in appdir.iter().flat_map(|d| spellings(d)) {
        if !stale.contains(&dir) {
            stale.push(dir);
        }
    }
    if in_mount {
        log::info!("[switch-back] the classic app is an AppImage; its image file starts it");
    }
    Some(Classic {
        exe,
        image,
        in_mount,
        stale,
    })
}

/// `path` as given, and resolved through symlinks while it still exists.
fn spellings(path: &Path) -> Vec<PathBuf> {
    let mut all = vec![path.to_path_buf()];
    if let Ok(real) = std::fs::canonicalize(path)
        && real != path
    {
        all.push(real);
    }
    all
}

/// The AppImage mount `exe` sits in, in every spelling, or nothing: `$APPDIR` when `exe` is
/// under it (compared as given and resolved, since `$APPDIR` may be a symlink and the mount may
/// be gone), else a `.mount_*` folder right under a temp dir.
fn find_mount(exe: &Path, appdir: Option<&Path>, tmp_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let exes = spellings(exe);
    if let Some(appdir) = appdir {
        let dirs = spellings(appdir);
        if exes.iter().any(|e| dirs.iter().any(|d| e.starts_with(d))) {
            return dirs;
        }
    }
    let tmps: Vec<PathBuf> = tmp_dirs.iter().flat_map(|t| spellings(t)).collect();
    for exe in &exes {
        for dir in exe.ancestors().skip(1) {
            let named = dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(MOUNT_PREFIX) && n.len() > MOUNT_PREFIX.len());
            if named && dir.parent().is_some_and(|p| tmps.iter().any(|t| t == p)) {
                return spellings(dir);
            }
        }
    }
    Vec::new()
}

/// A change to the env the classic app is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvFix {
    Remove(String),
    Set(String, String),
}

/// Whether `value` names `dir` or something inside it (not a sibling sharing its prefix).
fn mentions(value: &str, dir: &Path) -> bool {
    let Some(dir) = dir.to_str() else {
        return false;
    };
    let dir = dir.trim_end_matches('/');
    !dir.is_empty()
        && value.match_indices(dir).any(|(at, _)| {
            matches!(
                value[at + dir.len()..].chars().next(),
                None | Some('/' | ':')
            )
        })
}

/// What to change in the inherited env so nothing points into the old mount (`stale`): the
/// AppImage runtime variables go, a path list (`PATH`, `XDG_DATA_DIRS`, ...) keeps its other
/// entries, and any other variable naming the mount (`GIO_MODULE_DIR`, `GDK_PIXBUF_MODULE_FILE`,
/// ...) goes.
pub fn env_fixes(
    vars: impl IntoIterator<Item = (String, String)>,
    stale: &[PathBuf],
) -> Vec<EnvFix> {
    let mut fixes = Vec::new();
    for (name, value) in vars {
        if APPIMAGE_VARS.contains(&name.as_str()) {
            fixes.push(EnvFix::Remove(name));
            continue;
        }
        if !stale.iter().any(|dir| mentions(&value, dir)) {
            continue;
        }
        let entries: Vec<&str> = value.split(':').collect();
        let inside = |entry: &str| {
            !entry.is_empty() && stale.iter().any(|dir| Path::new(entry).starts_with(dir))
        };
        let kept: Vec<&str> = entries.iter().copied().filter(|e| !inside(e)).collect();
        if entries.len() < 2 || kept.len() == entries.len() || kept.iter().all(|e| e.is_empty()) {
            // A single path, a value naming the mount some other way, or a list of nothing else.
            fixes.push(EnvFix::Remove(name));
        } else {
            fixes.push(EnvFix::Set(name, kept.join(":")));
        }
    }
    fixes
}

/// Sets `client: "react"` and clears the failed starts, keeping the file's other fields. The
/// file is written whole through a rename, so a repeat is harmless.
pub fn write_react(data_dir: &Path) -> std::io::Result<()> {
    let path = data_dir.join(CHOICE_FILE);
    let mut choice = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    choice.insert("client".into(), Value::from("react"));
    choice.insert("failedStarts".into(), Value::from(0));
    std::fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join(format!("{CHOICE_FILE}.{}.tmp", std::process::id()));
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&Value::Object(choice)).map_err(std::io::Error::other)?,
    )?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Where the switch writes and what it starts, set once at startup.
struct Target {
    data_dir: PathBuf,
    classic: Classic,
}

/// What the switch starts once the app has quit and its server stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub exe: PathBuf,
    /// The old mount's folders; see [`env_fixes`].
    pub stale: Vec<PathBuf>,
}

static TARGET: Mutex<Option<Target>> = Mutex::new(None);
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// Offers the switch when the classic app opened this one. True when it is offered.
pub fn install(data_dir: &Path, classic: Option<Classic>) -> bool {
    let Some(classic) = classic else {
        return false;
    };
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(Target {
        data_dir: data_dir.to_path_buf(),
        classic,
    });
    troupe_app::set_switch_back(switch_back);
    true
}

/// Whether `install` offered the switch.
pub fn offered() -> bool {
    TARGET.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Checks there is a classic app to start, writes the choice and queues the start; the caller
/// quits. With nothing to start it changes nothing, so Rune keeps running.
pub fn prepare() -> Result<(), String> {
    let target = TARGET.lock().unwrap_or_else(|e| e.into_inner());
    let Some(target) = target.as_ref() else {
        return Err("the classic app did not open Rune".into());
    };
    let exe = target.classic.target().map_err(|why| {
        log::warn!("[switch-back] nothing to start, Rune stays open: {why}");
        format!("{why}. Start Troupe from its installed app instead.")
    })?;
    write_react(&target.data_dir).map_err(|e| format!("cannot save the choice: {e}"))?;
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending {
        exe,
        stale: target.classic.stale.clone(),
    });
    log::info!("[switch-back] the classic app opens after quit");
    Ok(())
}

/// The menu item's and the About button's action.
pub fn switch_back(s: &mut State, tx: &mut Tx) {
    match prepare() {
        Ok(()) => crate::quit::after_saves(s, tx),
        Err(e) => s.toast_error("Could not switch back", &e),
    }
}

/// Starts the queued classic app, once; called after the server stopped.
pub fn launch_pending(launch: impl FnOnce(&Pending) -> std::io::Result<()>) {
    let Some(pending) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    match launch(&pending) {
        Ok(()) => log::info!("[switch-back] started the classic app"),
        Err(e) => log::error!("[switch-back] cannot start the classic app: {}", e.kind()),
    }
}

/// Starts the classic app detached, telling it to wait for the data dir, with an env that no
/// longer points into the classic app's old mount; an AppImage start sets its own.
pub fn launch(pending: &Pending) -> std::io::Result<()> {
    launch_with(pending, &[])
}

/// [`launch`] with `extra` variables set on the start (the updater's `TROUPE_APPLY_UPDATE`).
pub fn launch_with(pending: &Pending, extra: &[(&str, &str)]) -> std::io::Result<()> {
    launch_command(pending, extra).spawn().map(|_| ())
}

/// The start [`launch_with`] spawns.
pub fn launch_command(pending: &Pending, extra: &[(&str, &str)]) -> Command {
    launch_command_from(pending, extra, std::env::vars_os())
}

/// [`launch_command`] with the variables the start inherits.
fn launch_command_from(
    pending: &Pending,
    extra: &[(&str, &str)],
    inherited: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Command {
    let mut command = Command::new(&pending.exe);
    for name in APPIMAGE_VARS {
        command.env_remove(name);
    }
    let mut vars = Vec::new();
    for (name, value) in inherited {
        let Some(name) = name.to_str().map(str::to_owned) else {
            continue;
        };
        match value.into_string() {
            Ok(value) => vars.push((name, value)),
            // Not UTF-8: dropped whole if it names the mount.
            Err(value) => {
                let lossy = value.to_string_lossy();
                if pending.stale.iter().any(|dir| mentions(&lossy, dir)) {
                    command.env_remove(&name);
                }
            }
        }
    }
    let fixes = env_fixes(vars, &pending.stale);
    log::info!(
        "[switch-back] {} inherited variables cleaned for the launch",
        fixes.len()
    );
    for fix in fixes {
        match fix {
            EnvFix::Remove(name) => command.env_remove(name),
            EnvFix::Set(name, value) => command.env(name, value),
        };
    }
    command.envs(extra.iter().copied());
    command
        .env(WAIT_UNLOCK_ENV, "1")
        .env_remove(CLASSIC_EXE_ENV)
        .env_remove(crate::updater::CLASSIC_VERSION_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(test)]
#[path = "switch_back_tests.rs"]
mod tests;
