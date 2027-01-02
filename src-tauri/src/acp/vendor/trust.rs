//! Whether Cursor may work in a folder.
//!
//! Cursor opens no session in a folder the user has not trusted. The host asks
//! the user once: `session/new` fails with [`REQUIRED`], and the client sends
//! it again with `trustWorkspace`. A folder the host made, of a quick chat or
//! a member of the crew, needs no question, and a worktree inherits the trust of
//! its repository.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::json;

/// How the refusal starts. Clients match on it.
pub(crate) const REQUIRED: &str = "Workspace Trust Required";

const MARKER: &str = ".workspace-trusted";
/// How long a refusal can be answered, and an answer used.
const WINDOW: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
struct Grants {
    refused: HashMap<PathBuf, Instant>,
    granted: HashMap<PathBuf, Instant>,
}

static GRANTS: LazyLock<Mutex<Grants>> = LazyLock::new(Mutex::default);

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn fresh(map: &mut HashMap<PathBuf, Instant>) -> &mut HashMap<PathBuf, Instant> {
    map.retain(|_, at| at.elapsed() < WINDOW);
    map
}

/// The user trusts `cwd`. Only a folder Cursor just refused can be trusted.
pub(crate) fn grant(cwd: &str) {
    let path = canonical(Path::new(cwd));
    let mut grants = GRANTS.lock();
    if fresh(&mut grants.refused).remove(&path).is_some() {
        log::info!("[acp-vendor] the user trusted a folder for Cursor");
        fresh(&mut grants.granted).insert(path, Instant::now());
    } else {
        log::warn!("[acp-vendor] ignored trust for a folder Cursor did not refuse");
    }
}

/// The refusal clients see.
pub(super) fn refuse(cwd: &Path) -> String {
    fresh(&mut GRANTS.lock().refused).insert(canonical(cwd), Instant::now());
    format!(
        "{REQUIRED}: Cursor needs your permission to work in {}. Start a new Cursor chat in this folder to allow it.",
        super::plain(cwd)
    )
}

pub(super) fn take_grant(cwd: &Path) -> bool {
    fresh(&mut GRANTS.lock().granted)
        .remove(&canonical(cwd))
        .is_some()
}

/// Where Cursor keeps its trust markers.
pub(super) struct Markers {
    projects: Option<PathBuf>,
    home: Option<PathBuf>,
}

/// Cursor's folder name for a path.
fn slug(path: &str) -> String {
    path.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

impl Markers {
    pub(super) fn new(data: Option<PathBuf>, home: Option<PathBuf>) -> Self {
        let data = data.or_else(|| home.as_ref().map(|home| home.join(".cursor")));
        Self {
            projects: data.map(|data| data.join("projects")),
            home,
        }
    }

    fn marker(&self, path: &Path) -> Option<PathBuf> {
        Some(
            self.projects
                .as_ref()?
                .join(slug(&super::plain(&canonical(path))))
                .join(MARKER),
        )
    }

    fn marked(&self, path: &Path) -> bool {
        self.marker(path).is_some_and(|marker| marker.exists())
    }

    /// Cursor's own rule: the folder or a parent has a marker. A parent that
    /// holds the home folder, or lies near the root, does not count.
    pub(super) fn trusted(&self, path: &Path) -> bool {
        self.marked(path)
            || path.ancestors().skip(1).any(|parent| {
                let depth = parent
                    .components()
                    .filter(|c| !matches!(c, std::path::Component::RootDir))
                    .count();
                depth >= 3
                    && !self
                        .home
                        .as_ref()
                        .is_some_and(|home| home.starts_with(parent))
                    && self.marked(parent)
            })
    }

    /// Trust `path` without starting Cursor again.
    pub(super) fn write(&self, path: &Path) -> bool {
        let Some(marker) = self.marker(path) else {
            return false;
        };
        let body = json!({
            "trustedAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "workspacePath": super::plain(&canonical(path)),
            "trustMethod": "troupe",
        });
        let written = marker
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&marker, body.to_string()));
        if let Err(error) = &written {
            log::warn!("[acp-vendor] could not save Cursor's trust marker: {error}");
        }
        written.is_ok()
    }

    /// Whether `cwd` is trusted with no question.
    pub(super) fn implied(&self, cwd: &Path) -> bool {
        let cwd = canonical(cwd);
        if crate::acp::quick_chat::chat_id_of_canonical(&cwd).is_some()
            || crate::crew::is_home(&cwd)
        {
            return true;
        }
        main_checkout(&cwd).is_some_and(|main| self.trusted(&main))
    }
}

fn small_file(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    (meta.is_file() && meta.len() < 8192)
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
}

/// The same folder in the main checkout, when `cwd` is in a linked git
/// worktree. The repository must name the worktree back: any folder can hold
/// a `.git` file that points at a trusted repository.
pub(super) fn main_checkout(cwd: &Path) -> Option<PathBuf> {
    let top = cwd.ancestors().find(|dir| dir.join(".git").exists())?;
    let pointer = small_file(&top.join(".git"))?;
    let gitdir = canonical(&top.join(pointer.trim().strip_prefix("gitdir:")?.trim()));
    let back = small_file(&gitdir.join("gitdir"))?;
    if canonical(&gitdir.join(back.trim())) != canonical(&top.join(".git")) {
        return None;
    }
    let common = canonical(&gitdir.join(small_file(&gitdir.join("commondir"))?.trim()));
    if gitdir.parent()? != common.join("worktrees") || common.file_name()? != ".git" {
        return None;
    }
    Some(common.parent()?.join(cwd.strip_prefix(top).ok()?))
}
