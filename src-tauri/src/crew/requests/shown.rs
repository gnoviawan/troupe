//! The file a request would send is the one the person sees.
//!
//! The host reads the files that a waiting request names and keeps a copy of
//! each ([`disk`]), which clients get by the ids of the request and the file. Of
//! one that it only names it keeps the size and the time. A yes counts while the
//! files are still those ([`sight`]), and when the call is done the host looks at
//! those with a copy once more ([`after`]). All of it is in memory, and a copy
//! goes with the request that waits.
//!
//! No name, path or address of a file may reach a log. So [`Files`] prints how
//! many there are and nothing else.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::{ApprovalRequest, Ledger, RequestState, RequestStore};
use crate::crew::model::MemberId;
use crate::crew::rooms::files::{clean_name, is_unseen};
use crate::crew::secrets::contains_secret;
use crate::crew::CrewStore;
use crate::media_bytes::MediaKind;
use crate::telemetry::crash;

mod after;
mod call;
mod disk;
mod sight;

pub(in crate::crew) use after::look_after;
pub(crate) use sight::may_allow;
pub use sight::{Sight, Unseen};

use after::Given;
use call::{Place, Wanted};
use disk::{At, Folder, Kept, Look, Stamp};

/// The most files that a request shows.
const MOST_FILES: usize = 10;
/// How long one file may take when a request arrives.
const LOOK: Duration = Duration::from_secs(5);
/// A look that ends by itself is waited for this much longer.
const GRACE: Duration = Duration::from_millis(250);

/// The files that a request names, for as long as it waits.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Files {
    list: Vec<ShownFile>,
    /// How many had no room in `list`.
    more: usize,
    /// How often a yes came for a file that was another one by then.
    changes: u8,
    /// The home folder of the member who asks.
    home: Option<PathBuf>,
    /// The folders that the user gave that member.
    folders: Vec<PathBuf>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{} files]", self.list.len() + self.more)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ShownFile {
    /// Another one as soon as something else is shown in its place, so an
    /// answer can say what it was given for.
    id: String,
    name: String,
    place: Place,
    /// See [`Wanted::is_picture`].
    is_picture: bool,
    kind: Kind,
    state: State,
    /// It is not the file any more that was shown first.
    has_changed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Picture,
    Pdf,
    File,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    /// The host is still looking.
    Reading,
    Ready(Arc<Kept>),
    Unreadable,
    /// Its address is on the internet, where the host does not look.
    Online,
    TooBig(Stamp),
    /// No picture and no PDF, or not known to be one. It has its stamp when the
    /// host could look.
    NameOnly(Option<Stamp>),
}

/// What the host knows of a file by which it tells it from another one.
#[derive(Clone)]
enum Known {
    Copy(Arc<Kept>),
    Stamp(Stamp),
}

impl ShownFile {
    fn of(wanted: Wanted) -> Self {
        let Wanted {
            name,
            beside,
            place,
            is_picture,
        } = wanted;
        let state = match &place {
            _ if !is_picture => State::NameOnly(None),
            Place::Disk(_) => State::Reading,
            Place::Internet(_) => State::Online,
            Place::Unknown => State::Unreadable,
        };
        let kind = match call::ending(&name).as_deref() {
            _ if !is_picture => Kind::File,
            Some("pdf") => Kind::Pdf,
            _ => Kind::Picture,
        };
        let mut name = if contains_secret(&name) {
            "file".to_string()
        } else {
            clean_name(&name)
        };
        if !beside.is_empty() {
            let beside: Vec<&str> = beside.iter().map(|at| in_words(at)).collect();
            name.push_str(&format!(" ({})", beside.join(", ")));
        }
        Self {
            id: new_id(),
            name,
            place,
            is_picture,
            kind,
            state,
            has_changed: false,
        }
    }

    /// What the first look at it came to.
    fn found(&mut self, look: Look) {
        self.state = match look {
            Look::Copy(kept) => {
                self.kind = kept.kind.into();
                State::Ready(Arc::new(kept))
            }
            Look::TooBig { stamp, kind } => {
                self.kind = kind.into();
                State::TooBig(stamp)
            }
            Look::Other(stamp) if !self.is_picture => State::NameOnly(Some(stamp)),
            Look::No if !self.is_picture => State::NameOnly(None),
            Look::Other(_) | Look::No => State::Unreadable,
        };
    }

    /// A yes counts only from somebody who saw it, or saw that it cannot be
    /// shown.
    fn needs_screen(&self) -> bool {
        !matches!(self.state, State::NameOnly(_))
    }

    fn view(&self) -> Value {
        let (state, size) = match &self.state {
            State::Reading => ("reading", None),
            State::Ready(kept) => ("ready", Some(kept.mark.size)),
            State::Unreadable => ("unreadable", None),
            State::Online => ("online", None),
            State::TooBig(stamp) => ("tooBig", Some(stamp.size)),
            State::NameOnly(stamp) => ("nameOnly", stamp.map(|stamp| stamp.size)),
        };
        let mut view = json!({
            "id": self.id, "name": self.name, "kind": self.kind, "state": state,
        });
        if let Some(size) = size {
            view["size"] = json!(size);
        }
        if self.has_changed {
            view["changed"] = json!(true);
        }
        if let Some(at) = self.where_to_look() {
            view["at"] = json!(at);
        }
        view
    }

    /// Where the person finds one that the host cannot show, as the call has it.
    fn where_to_look(&self) -> Option<&str> {
        if matches!(
            self.state,
            State::Ready(_) | State::Reading | State::NameOnly(_)
        ) {
            return None;
        }
        let (Place::Disk(at) | Place::Internet(at)) = &self.place else {
            return None;
        };
        is_plain(at).then_some(at.as_str())
    }
}

fn is_plain(at: &str) -> bool {
    !contains_secret(at) && !at.chars().any(|c| c.is_control() || is_unseen(c))
}

/// A path or an address, or words for one that may not be shown.
fn in_words(at: &str) -> &str {
    if is_plain(at) {
        at
    } else {
        "a place that can't be shown"
    }
}

impl From<MediaKind> for Kind {
    fn from(kind: MediaKind) -> Self {
        match kind {
            MediaKind::Pdf => Self::Pdf,
            MediaKind::Image | MediaKind::Video => Self::Picture,
        }
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

impl Files {
    /// What a call of `tool_name` with `arguments` names. Nothing is opened yet.
    fn named_by(
        tool_name: &str,
        arguments: &Value,
        home: Option<PathBuf>,
        folders: Vec<PathBuf>,
    ) -> Self {
        let mut wanted = call::files_in(tool_name, arguments);
        let more = wanted.len().saturating_sub(MOST_FILES);
        wanted.truncate(MOST_FILES);
        Self {
            list: wanted.into_iter().map(ShownFile::of).collect(),
            more,
            changes: 0,
            home,
            folders,
        }
    }

    pub(in crate::crew) fn needs_screen(&self) -> bool {
        self.more > 0 || self.list.iter().any(ShownFile::needs_screen)
    }

    /// What a notification asks the person to check.
    pub(in crate::crew) fn to_check(&self) -> Option<&'static str> {
        let first = self.list.iter().find(|file| file.needs_screen());
        match first.map(|file| file.kind) {
            Some(Kind::Picture) => Some("the picture"),
            Some(Kind::Pdf | Kind::File) => Some("the file"),
            None => (self.more > 0).then_some("the files"),
        }
    }

    /// Adds to what clients get of a request. A field that says nothing is left
    /// out.
    pub(in crate::crew) fn add_to(&self, view: &mut Map<String, Value>) {
        if !self.list.is_empty() {
            let files = self.list.iter().map(ShownFile::view);
            view.insert("files".into(), files.collect());
        }
        if self.more > 0 {
            view.insert("moreFiles".into(), json!(self.more));
        }
    }

    fn file(&mut self, id: &str) -> Option<&mut ShownFile> {
        self.list.iter_mut().find(|file| file.id == id)
    }

    fn at(&self, file: &ShownFile) -> Option<At> {
        match &file.place {
            Place::Disk(named) => Some(At {
                named: named.clone(),
                home: self.home.clone(),
                folders: self.folders.clone(),
            }),
            Place::Internet(_) | Place::Unknown => None,
        }
    }

    /// Those that the host can tell from another one, by their ids.
    fn known(&self) -> Vec<(String, At, Known)> {
        let known = |file: &ShownFile| {
            let known = match &file.state {
                State::Ready(kept) => Known::Copy(Arc::clone(kept)),
                State::TooBig(stamp) | State::NameOnly(Some(stamp)) => Known::Stamp(*stamp),
                _ => return None,
            };
            Some((file.id.clone(), self.at(file)?, known))
        };
        self.list.iter().filter_map(known).collect()
    }
}

/// What the store keeps for files besides what is in its requests.
pub(super) struct Shown {
    folder: Arc<Folder>,
    /// The files that went out with a yes, until their call is done.
    given: Mutex<VecDeque<Given>>,
    /// By request id, what its card says when a file was changed after the yes.
    changed: Mutex<VecDeque<(String, String)>>,
}

impl Shown {
    pub(super) fn open(dir: &Path) -> Self {
        Self {
            folder: Arc::new(Folder::empty(dir)),
            given: Mutex::default(),
            changed: Mutex::default(),
        }
    }
}

impl RequestStore {
    /// The copy of the file `file` that the waiting request `request` shows.
    pub(crate) fn file_of(&self, request: &str, file: &str) -> Option<Arc<Kept>> {
        let copy = |request: &ApprovalRequest| {
            let files = &request.found.files.list;
            match &files.iter().find(|one| one.id == file)?.state {
                State::Ready(kept) => Some(Arc::clone(kept)),
                _ => None,
            }
        };
        self.read_waiting(request, copy).flatten()
    }

    /// Changes what the waiting request `id` shows, and tells the watchers.
    fn change_files(&self, id: &str, change: impl FnOnce(&mut Files)) {
        self.apply_live(|ledger: &mut Ledger| {
            let request = ledger.requests.iter_mut().find(|r| r.request_id == id);
            if let Some(request) = request.filter(|r| r.state == RequestState::Pending) {
                change(&mut request.found.files);
            }
        });
    }
}

impl CrewStore {
    /// Notes the files that `request` names, whose call has `arguments`. A
    /// request that a rule lets through never opens one.
    pub fn name_files(&self, request: &mut ApprovalRequest, arguments: Option<&Value>) {
        let (Some(member), Some(arguments)) = (request.member_id.as_deref(), arguments) else {
            return;
        };
        if self.state().member(member).is_none() {
            return;
        }
        let home = MemberId::parse(member).ok();
        let home = home.and_then(|id| self.homes().checked_home(&id).ok());
        let tool_name = request.tool_name.as_deref().unwrap_or_default();
        let folders = self.folders_there(member);
        match crash::quietly(|| Files::named_by(tool_name, arguments, home, folders)) {
            Ok(files) => request.found.files = files,
            Err(place) => {
                log::warn!("[crew-approvals] the files of a request could not be read: {place}");
            }
        }
    }

    /// Looks at the files of the request `id`, which waits by now. Nobody waits
    /// for that: each shows as soon as it is there.
    pub fn look_at_files(self: &Arc<Self>, id: &str) {
        let files = self.requests.read_waiting(id, |r| r.found.files.clone());
        let files = files.unwrap_or_default();
        let on_disk = |file: &ShownFile| Some((file.id.clone(), files.at(file)?));
        let on_disk: Vec<(String, At)> = files.list.iter().filter_map(on_disk).collect();
        if on_disk.is_empty() {
            return;
        }
        let (store, id) = (Arc::clone(self), id.to_string());
        tokio::spawn(async move {
            for (file, at) in on_disk {
                let folder = Arc::clone(&store.requests.shown.folder);
                let look = in_time(LOOK, move |until| disk::look(&folder, &at, until)).await;
                let look = look.unwrap_or(Look::No);
                if store.requests.read_waiting(&id, |_| ()).is_none() {
                    return;
                }
                store.requests.change_files(&id, |files| {
                    if let Some(file) = files.file(&file) {
                        file.found(look);
                    }
                });
            }
        });
    }
}

/// Runs `work`, which reads files, on a thread of its own: a disk can hang, and
/// then only that thread does. `work` is told when to give up. `None` when it is
/// not done by then.
pub(in crate::crew) async fn in_time<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce(Instant) -> T + Send + 'static,
) -> Option<T> {
    let (done, waits) = tokio::sync::oneshot::channel();
    let until = Instant::now() + limit;
    let work = move || match crash::quietly(move || work(until)) {
        // Nobody may wait any more, and then it is dropped with its copies.
        Ok(result) => {
            let _ = done.send(result);
        }
        Err(place) => log::warn!("[crew] a look at a file broke off: {place}"),
    };
    let thread = std::thread::Builder::new().name("crew-files".into());
    if thread.spawn(work).is_err() {
        log::warn!("[crew] no thread to look at files");
        return None;
    }
    tokio::time::timeout(limit + GRACE, waits).await.ok()?.ok()
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
