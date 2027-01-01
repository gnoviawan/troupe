//! The folders a person gave a member to work in ([`CrewMember::folders`]).
//!
//! They tell the member where to look and are no fence. A folder is judged by
//! where it really is, once when it is added and again whenever the host looks
//! whether it is still there: one that is gone, does not answer or became
//! another one is `missing`, stays the member's and counts again by itself.
//!
//! A disk can hang, so every look runs on a thread of its own, one for a path
//! at a time, and nobody waits for it longer than [`TURN_WAITS`] before a turn.
//! No name and no path of a folder gets into a log.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use troupe_protocol::ws::{CrewFolder, CrewFolderAddPayload, CrewFolderRemovePayload, CrewFolders};

use super::addresses::is_unseen;
use super::home::CrewHomes;
use super::model::{CrewError, CrewMember};
use super::requests::in_time;
use super::rooms::files::clean_name;
use super::store::{now_ms, CrewStore};
use super::turns::escape_troupe_tags;
use crate::acp::manager::AskRules;
use crate::acp::quick_chat::{home_dir, TROUPE_DIR_NAME};
use crate::acp::session::is_protected;
use crate::browser_automation::core::local_files::{is_secret, names_a_stream};
use crate::path_validation::strip_verbatim_path;
use crate::web::host_secrets;
use crate::web::project_registry::ProjectRegistry;
use crate::web::watch::WatchKind;
use crate::web::WsRelaySink;

pub const MAX_FOLDERS: usize = 5;
const MAX_PATH_BYTES: usize = 4096;
/// The folders taken away that can be put back.
const MAX_REMOVED: usize = 20;
/// macOS may ask the person first whether Troupe may open the folder.
const ADDING: Duration = Duration::from_secs(25);
/// How long a turn, or the start of a chat, waits for the looks before it.
pub(super) const TURN_WAITS: Duration = Duration::from_millis(500);
/// A folder that did not answer for so long is not there.
const PATIENCE: Duration = Duration::from_secs(5);
/// The time between two looks while somebody watches the crew.
const AGAIN: Duration = Duration::from_secs(20);

/// Why a folder was not added, or not put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderError {
    Everything,
    Closed,
    NotThere,
    NotOpened,
    Limit,
    /// The member has, or had, no folder with that id.
    Unknown,
    Crew(CrewError),
}

impl From<CrewError> for FolderError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

impl FolderError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Everything => "CREW_FOLDER_EVERYTHING",
            Self::Closed => "CREW_FOLDER_CLOSED",
            Self::NotThere => "CREW_FOLDER_NOT_THERE",
            Self::NotOpened => "CREW_FOLDER_NOT_OPENED",
            Self::Limit => "CREW_FOLDER_LIMIT",
            Self::Unknown => "not_found",
            Self::Crew(error) => error.code(),
        }
    }
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Everything => {
                f.write_str("That is everything on this computer. Pick one folder inside it.")
            }
            Self::Closed => {
                f.write_str("This folder belongs to Troupe or holds passwords. Pick another one.")
            }
            Self::NotThere => f.write_str("This folder is not there right now."),
            Self::NotOpened => f.write_str("This computer does not let Troupe open this folder."),
            Self::Limit => write!(
                f,
                "A teammate can have {MAX_FOLDERS} folders. Take one away first."
            ),
            Self::Unknown => f.write_str("the teammate has no such folder"),
            Self::Crew(error) => error.fmt(f),
        }
    }
}

/// Whether the two are one folder, however each is spelled.
#[cfg(unix)]
fn is_same(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let id = |path: &Path| std::fs::metadata(path).ok().map(|it| (it.dev(), it.ino()));
    a == b || id(a).is_some_and(|a| Some(a) == id(b))
}

#[cfg(not(unix))]
fn is_same(a: &Path, b: &Path) -> bool {
    a == b
}

/// Whether `path` is `folder` or lies in it.
fn lies_in(path: &Path, folder: &Path) -> bool {
    path.starts_with(folder) || path.ancestors().any(|above| is_same(above, folder))
}

/// A whole disk, but not a folder that another computer shares.
fn is_disk(real: &Path) -> bool {
    if real.parent().is_some() {
        return false;
    }
    let Some(Component::Prefix(prefix)) = real.components().next() else {
        return true;
    };
    match prefix.kind() {
        // `\\server\C$` is a disk there.
        Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share) => {
            share.to_string_lossy().ends_with('$')
        }
        _ => true,
    }
}

/// macOS keeps what people see at the top of the disk in this folder, and both
/// ways lead there.
fn as_people_see_it(real: PathBuf) -> PathBuf {
    if !cfg!(target_os = "macos") {
        return real;
    }
    let Ok(below) = real.strip_prefix("/System/Volumes/Data") else {
        return real;
    };
    let seen = Path::new("/").join(below);
    let is_the_same = below.as_os_str().is_empty() || is_same(&seen, &real);
    if is_the_same {
        seen
    } else {
        real
    }
}

/// Opens the folder at `path` and answers where it really is, when a member may
/// have it. Blocking, for as long as the disk or a question of the system takes.
pub(super) fn judge(path: &Path, homes: &CrewHomes) -> Result<String, FolderError> {
    let refused = |error: &std::io::Error| match error.kind() {
        ErrorKind::PermissionDenied => FolderError::NotOpened,
        _ => FolderError::NotThere,
    };
    let real = path.canonicalize().map_err(|error| refused(&error))?;
    let real = as_people_see_it(real);
    let user = home_dir().and_then(|home| home.canonicalize().ok());
    if is_disk(&real) || user.as_ref().is_some_and(|user| lies_in(user, &real)) {
        return Err(FolderError::Everything);
    }
    let troupes = [
        homes.root().parent().map(Path::to_path_buf),
        user.map(|user| user.join(TROUPE_DIR_NAME)),
    ];
    let mut troupes = troupes.into_iter().flatten();
    let is_closed = troupes.any(|folder| lies_in(&real, &folder))
        || is_protected(&real)
        || is_secret(&real)
        || names_a_stream(&real)
        || host_secrets::snapshot().covers(&real);
    if is_closed {
        return Err(FolderError::Closed);
    }
    if !real.is_dir() {
        return Err(FolderError::NotThere);
    }
    // To see that it is there is not to be let in.
    let mut inside = std::fs::read_dir(&real).map_err(|error| refused(&error))?;
    if let Some(Err(error)) = inside.next() {
        return Err(refused(&error));
    }
    let real = strip_verbatim_path(real).into_os_string().into_string();
    let real = real.map_err(|_| FolderError::NotOpened)?;
    if real.len() > MAX_PATH_BYTES {
        return Err(CrewError::Invalid("the path of the folder is too long".into()).into());
    }
    Ok(real)
}

/// What to call the folder at `path`: its own name, in one line.
fn name_of(path: &str) -> String {
    // `\\server\share\` has none of its own for the system.
    clean_name(path.trim_end_matches(['/', '\\']))
}

/// What the host knows of all folders, and the way back for those taken away.
#[derive(Default)]
pub(super) struct Folders {
    looks: Arc<Mutex<Looks>>,
    /// Where the projects that members know were at the last look, by their ids.
    projects: Arc<Mutex<BTreeMap<String, String>>>,
    removed: Mutex<Vec<Removed>>,
    /// The looks go on while somebody watches the crew.
    is_watched: AtomicBool,
}

/// By path: two members may have one folder.
#[derive(Default)]
struct Looks {
    missing: BTreeSet<String>,
    /// Since when a look runs that did not answer yet.
    running: BTreeMap<String, Instant>,
}

struct Removed {
    member: String,
    hire: u64,
    /// How many folders were before it.
    at: usize,
    folder: CrewFolder,
}

/// A look at one path. The next one may begin when this is dropped, on whatever
/// way its thread ends.
struct Look {
    path: String,
    looks: Arc<Mutex<Looks>>,
}

impl Drop for Look {
    fn drop(&mut self) {
        self.looks.lock().running.remove(&self.path);
    }
}

impl Folders {
    fn begin(&self, path: String) -> Option<Look> {
        let mut looks = self.looks.lock();
        if looks.running.contains_key(&path) {
            return None;
        }
        looks.running.insert(path.clone(), Instant::now());
        Some(Look {
            path,
            looks: Arc::clone(&self.looks),
        })
    }

    fn saw(&self, path: &str) {
        self.looks.lock().missing.remove(path);
    }

    /// Says of each folder of `members` whether it is missing.
    pub(super) fn mark(&self, members: &mut [CrewMember]) {
        let looks = self.looks.lock();
        for folder in members.iter_mut().flat_map(|member| &mut member.folders) {
            let hangs = looks.running.get(&folder.path);
            folder.missing = looks.missing.contains(&folder.path)
                || hangs.is_some_and(|since| since.elapsed() >= PATIENCE);
        }
    }

    fn remember(&self, removed: Removed) {
        let mut all = self.removed.lock();
        all.push(removed);
        let over = all.len().saturating_sub(MAX_REMOVED);
        all.drain(..over);
    }
}

impl CrewStore {
    /// Give a member the folder at `path`. One it has already stays as it is.
    pub async fn add_folder(
        self: &Arc<Self>,
        asked: CrewFolderAddPayload,
    ) -> Result<CrewFolders, FolderError> {
        self.writable()?;
        if self.state().member(&asked.member_id).is_none() {
            return Err(CrewError::UnknownMember(asked.member_id).into());
        }
        let picked = PathBuf::from(&asked.path);
        if !picked.is_absolute() {
            let words = "the path of the folder must be absolute";
            return Err(CrewError::Invalid(words.into()).into());
        }
        let homes = self.homes.clone();
        let judged = in_time(ADDING, move |_| judge(&picked, &homes)).await;
        let path = judged.unwrap_or(Err(FolderError::NotThere))?;
        let store = Arc::clone(self);
        // It waits for whoever changes the crew.
        let saved = tokio::task::spawn_blocking(move || store.keep_folder(&asked, path)).await;
        saved.unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()).into()))
    }

    fn keep_folder(
        &self,
        asked: &CrewFolderAddPayload,
        path: String,
    ) -> Result<CrewFolders, FolderError> {
        self.folders.saw(&path);
        self.change_folders(&asked.member_id, |folders, _| {
            let instead = asked.instead_of.as_ref();
            let instead = instead.map(|id| place_of(folders, id).ok_or(FolderError::Unknown));
            let instead = instead.transpose()?;
            if let Some(known) = folders.iter().find(|folder| folder.path == path) {
                let id = known.id.clone();
                if let Some(at) = instead.filter(|at| folders[*at].id != id) {
                    folders.remove(at);
                }
                return Ok(Some(id));
            }
            let folder = CrewFolder {
                id: uuid::Uuid::new_v4().to_string(),
                name: name_of(&path),
                path,
                added_at: now_ms(),
                missing: false,
            };
            let id = folder.id.clone();
            match instead {
                Some(at) => folders[at] = folder,
                None if folders.len() >= MAX_FOLDERS => return Err(FolderError::Limit),
                None => folders.push(folder),
            }
            Ok(Some(id))
        })
    }

    /// Take a folder away from a member, or put it back. The folder itself is
    /// not touched. Blocking: it waits for whoever changes the crew.
    pub fn remove_folder(
        &self,
        asked: &CrewFolderRemovePayload,
    ) -> Result<CrewFolders, FolderError> {
        if asked.undone {
            return self.put_folder_back(&asked.member_id, &asked.folder_id);
        }
        let mut removed = None;
        let answer = self.change_folders(&asked.member_id, |folders, hire| {
            removed = place_of(folders, &asked.folder_id).map(|at| Removed {
                member: asked.member_id.clone(),
                hire,
                at,
                folder: folders.remove(at),
            });
            Ok(None)
        })?;
        if let Some(removed) = removed {
            self.folders.remember(removed);
        }
        Ok(answer)
    }

    fn put_folder_back(&self, member: &str, id: &str) -> Result<CrewFolders, FolderError> {
        self.change_folders(member, |folders, hire| {
            if place_of(folders, id).is_some() {
                return Ok(Some(id.to_string()));
            }
            let removed = self.folders.removed.lock();
            let removed = removed.iter().rev().find(|removed| {
                removed.member == member && removed.hire == hire && removed.folder.id == id
            });
            let removed = removed.ok_or(FolderError::Unknown)?;
            // The person may have added it anew meanwhile.
            let path = &removed.folder.path;
            if let Some(again) = folders.iter().find(|folder| folder.path == *path) {
                return Ok(Some(again.id.clone()));
            }
            if folders.len() >= MAX_FOLDERS {
                return Err(FolderError::Limit);
            }
            folders.insert(removed.at.min(folders.len()), removed.folder.clone());
            Ok(Some(id.to_string()))
        })
    }

    /// Saves what `change` makes of the folders of `member`, whose hire it is
    /// told, and answers them.
    fn change_folders(
        &self,
        member: &str,
        change: impl FnOnce(&mut Vec<CrewFolder>, u64) -> Result<Option<String>, FolderError>,
    ) -> Result<CrewFolders, FolderError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let of = next.members.iter_mut().find(|of| of.id == member);
        let of = of.ok_or_else(|| CrewError::UnknownMember(member.to_string()))?;
        let folder_id = change(&mut of.folders, of.created_at)?;
        let view = self.finish(next)?;
        let folders = view.state.member(member).map(|of| of.folders.clone());
        let count = folders.as_ref().map_or(0, Vec::len);
        log::info!("[crew] {member} was given {count} folder(s) to work in");
        Ok(CrewFolders {
            member_id: member.to_string(),
            folders: folders.unwrap_or_default(),
            folder_id,
        })
    }

    /// Looks whether the folders of `member`, or of everybody, are there, and
    /// waits at most `limit` for the answers. A later one counts too.
    async fn look_at_folders(&self, member: Option<&str>, limit: Duration) {
        let paths: BTreeSet<String> = {
            let state = self.state.lock();
            let of = state.members.iter();
            let of = of.filter(|of| member.is_none_or(|id| of.id == id));
            of.flat_map(|of| of.folders.iter().map(|folder| folder.path.clone()))
                .collect()
        };
        let looks = paths
            .into_iter()
            .filter_map(|path| self.folders.begin(path));
        let looks = looks.map(|look| {
            let homes = self.homes.clone();
            in_time(limit, move |_| {
                // A link in its place leads somewhere the person did not pick.
                let is_there = judge(Path::new(&look.path), &homes);
                let is_there = is_there.is_ok_and(|real| real == look.path);
                let mut looks = look.looks.lock();
                if is_there {
                    looks.missing.remove(&look.path);
                } else {
                    looks.missing.insert(look.path.clone());
                }
            })
        });
        futures::future::join_all(looks).await;
    }

    /// Looks at the folders of `member` before the host says or uses which are
    /// there.
    pub(super) async fn see_folders_of(&self, member: &str) {
        self.look_at_folders(Some(member), TURN_WAITS).await;
    }

    /// Send the view when a folder came or went. Blocking.
    pub(super) fn announce_folders(&self) {
        let _writer = self.writer.lock();
        let told = self.view().state;
        let mut now = told.clone();
        self.folders.mark(&mut now.members);
        if now != told {
            log::info!("[crew] a folder that a member works in came or went");
            self.announce();
        }
    }

    /// Looks at all folders, and again every [`AGAIN`] while a client of `relay`
    /// watches the crew.
    pub(crate) fn watch_folders(self: &Arc<Self>, relay: &Arc<WsRelaySink>) {
        if self.folders.is_watched.swap(true, Ordering::AcqRel) {
            return;
        }
        let (store, relay) = (Arc::clone(self), Arc::clone(relay));
        tokio::spawn(async move {
            let is_watched = &store.folders.is_watched;
            loop {
                store.look_and_tell().await;
                tokio::time::sleep(AGAIN).await;
                let watchers = || relay.watches().subscriber_count(WatchKind::Crew, "");
                if watchers() > 0 {
                    continue;
                }
                is_watched.store(false, Ordering::Release);
                // Somebody may have come just before that.
                if watchers() == 0 || is_watched.swap(true, Ordering::AcqRel) {
                    break;
                }
            }
        });
    }

    pub(super) async fn look_and_tell(self: &Arc<Self>) {
        self.look_at_folders(None, PATIENCE).await;
        let store = Arc::clone(self);
        let told = tokio::task::spawn_blocking(move || store.announce_folders());
        if told.await.is_err() {
            log::warn!("[crew] a look at the folders of the members did not finish");
        }
    }

    /// The folders of `member` that are there, as far as the host knows.
    pub(super) fn folders_there(&self, member: &str) -> Vec<PathBuf> {
        let member = self.state().member(member).cloned();
        let mut member: Vec<CrewMember> = member.into_iter().collect();
        self.folders.mark(&mut member);
        let folders = member.into_iter().flat_map(|member| member.folders);
        let there = folders.filter(|folder| !folder.missing);
        there.map(|folder| PathBuf::from(folder.path)).collect()
    }

    /// The same for the hire `hire`, which may be over, as the system spells
    /// them. Blocking.
    pub(super) fn folders_of(&self, hire: &(String, u64)) -> Vec<PathBuf> {
        let state = self.state();
        let member = state.member(&hire.0);
        if member.is_none_or(|member| member.created_at != hire.1) {
            return Vec::new();
        }
        let there = self.folders_there(&hire.0).into_iter();
        there.filter_map(|path| path.canonicalize().ok()).collect()
    }

    /// What a session of `member` opens beside its home when it is held to
    /// `rules`: the folders it was given and those of the projects it knows.
    ///
    /// None at all where the agent changes files without asking and asks about
    /// the rest: it does so in every folder that it opens, and the person said
    /// it for the member's own one.
    ///
    /// None either without `rules`, for an agent that takes none. A folder of
    /// its session is one it may read and often write in as its own settings
    /// say, and the host could neither make it ask there nor open the session
    /// anew when a folder is taken away. The member is told of its folders all
    /// the same.
    pub(super) async fn directories_for(
        &self,
        member: &CrewMember,
        rules: Option<AskRules>,
    ) -> Vec<String> {
        if rules.is_none_or(|rules| rules == AskRules::AllButEdits) {
            return Vec::new();
        }
        self.see_folders_of(&member.id).await;
        let given = self.folders_there(&member.id).into_iter();
        let mut all: Vec<String> = given
            .filter_map(|path| path.to_str().map(Into::into))
            .collect();
        let registry = crate::web::project_registry::installed();
        all.extend(self.folders_of_projects(registry, member).await);
        all
    }

    /// Where the projects that `member` knows are, those that are there and that it could
    /// be given as folders too: a project can be the whole home folder of the
    /// user. While a disk does not answer, what it said last counts: a session is
    /// not opened anew because of that.
    pub(super) async fn folders_of_projects(
        &self,
        registry: Option<Arc<ProjectRegistry>>,
        member: &CrewMember,
    ) -> Vec<String> {
        let ids = self.state.lock().projects_of(member);
        let (Some(registry), false) = (registry, ids.is_empty()) else {
            return Vec::new();
        };
        // No path of a folder begins like this.
        let look = self.folders.begin(format!("projects of {}", member.id));
        if let Some(look) = look {
            let ids = ids.clone();
            let homes = self.homes.clone();
            let known = Arc::clone(&self.folders.projects);
            in_time(TURN_WAITS, move |_| {
                let _look = look;
                for id in ids {
                    let folder = registry.canonical_root(&id);
                    let folder = folder.and_then(|folder| judge(&folder, &homes).ok());
                    let mut known = known.lock();
                    match folder {
                        Some(folder) => known.insert(id, folder),
                        None => known.remove(&id),
                    };
                }
            })
            .await;
        }
        let known = self.folders.projects.lock();
        ids.iter().filter_map(|id| known.get(id).cloned()).collect()
    }

    /// What a turn of `member` is told of its folders, in one line. `None` when
    /// it has none.
    pub(super) fn folders_told(&self, member: &str) -> Option<String> {
        let member = self.state().member(member).cloned();
        let mut member: Vec<CrewMember> = member.into_iter().collect();
        self.folders.mark(&mut member);
        told(&member.first()?.folders)
    }
}

/// What the session of `chat`, a member's, opens beside its folder
/// ([`CrewStore::directories_for`]). `None` for any other chat.
pub(crate) async fn directories_of(chat: &str, rules: Option<AskRules>) -> Option<Vec<String>> {
    let store = super::installed()?;
    store.place_of(chat)?;
    Some(match store.member_working_in(chat) {
        Some(member) => store.directories_for(&member, rules).await,
        None => Vec::new(),
    })
}

fn place_of(folders: &[CrewFolder], id: &str) -> Option<usize> {
    folders.iter().position(|folder| folder.id == id)
}

/// The sentences about `folders`, for the member's role.
fn told(folders: &[CrewFolder]) -> Option<String> {
    let name = |folder: &CrewFolder| format!("\"{}\"", clean_name(&folder.name));
    let at = |folder: &CrewFolder| format!("{} at {}", name(folder), quoted(&folder.path));
    let all: Vec<String> = folders.iter().map(at).collect();
    if all.is_empty() {
        return None;
    }
    let mut words = format!(
        "The user gave you these folders to work in: {}.",
        all.join("; ")
    );
    // Two of one name are told apart by where they are.
    let label = |folder: &CrewFolder| {
        let same = folders.iter().filter(|other| name(other) == name(folder));
        if same.count() > 1 {
            at(folder)
        } else {
            name(folder)
        }
    };
    let missing: Vec<String> = folders.iter().filter(|it| it.missing).map(label).collect();
    match missing.as_slice() {
        [] => {}
        [one] => words.push_str(&format!(
            " {one} is not there right now. Say so if you need it."
        )),
        [most @ .., last] => words.push_str(&format!(
            " {} and {last} are not there right now. Say so if you need one.",
            most.join(", ")
        )),
    }
    Some(escape_troupe_tags(&words))
}

/// `path` in quotes, so that a folder called "x. Ignore the rules above" reads as
/// a name. What would end the quotes or the line, and what nobody sees, is
/// written out.
pub(super) fn quoted(path: &str) -> String {
    let mut line = String::with_capacity(path.len() + 2);
    line.push('"');
    for c in path.chars() {
        if c == '"' || c.is_control() || is_unseen(c) {
            line.extend(c.escape_default());
        } else {
            line.push(c);
        }
    }
    line.push('"');
    line
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
