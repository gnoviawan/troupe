//! The host's `fs` watch: live refresh of what the app shows from disk.
//!
//! The web facade (`web-fs-watch.ts`) watches each registered project whose root contains a
//! watched directory, and the explorer watches its root and every folder it expands
//! (`file-explorer-store.ts`'s `watchDirectory`), so the app holds one `fs` watch per such
//! project. `useFileWatcher` applies each changed path: the deepest tracked working copy's git
//! status refreshes after a 1 s quiet period (`scheduleGitStatusRefreshForPath`), an
//! expanded parent folder lists again after 300 ms, a clean open buffer reloads in place and a
//! dirty one raises "File changed externally" with Reload. A later state frame means the
//! stream was interrupted, so every watched folder lists again; an ended watch or a refusal
//! re-arms with backoff.

use std::collections::{BTreeMap, BTreeSet};

use client::http::HttpError;
use client::ws::Command;
use model::editor::Read;
use model::explorer::Entry;
use serde_json::Value;
use troupe_protocol::ws::{FsWatchDelta, WsWatchName};
use ui::overlay::ToastKind;

use crate::State;
use crate::host::Fetch;

/// `useFileWatcher`'s explorer refresh debounce.
pub(crate) const DIR_DEBOUNCE: f64 = 0.3;
/// `schedule-git-status-refresh.ts`'s `DEBOUNCE_MS`.
pub(crate) const GIT_DEBOUNCE: f64 = 1.0;
/// `useFileWatcher`: a text file modified this recently (milliseconds) is our own write.
const RECENT_MS: f64 = 2000.0;
/// `editor-self-save.ts`'s `SELF_SAVE_GRACE_MS`.
const SELF_SAVE_GRACE_MS: f64 = 3000.0;
/// `REWATCH_DELAYS_MS`: waits before each attempt to re-arm a watch the host ended.
const REWATCH_DELAYS: [f64; 3] = [2.0, 10.0, 30.0];

/// An `/fs` read the watch asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchFetch {
    /// `/fs/ls` of an expanded folder that changed (`refreshDirectory`).
    List(String),
    /// `/fs/read` of a clean open file that changed (`reloadFile`).
    Read(String),
}

/// A watch the host ended or refused, waiting to be asked for again.
#[derive(Clone, Debug, Default)]
struct Lost {
    /// Attempts made since the watch last delivered a state.
    attempts: usize,
    /// When the next attempt is due; `None` once the attempts ran out.
    due: Option<f64>,
    /// The folders wanted when it was lost: a newly expanded one asks again.
    dirs: BTreeSet<String>,
}

#[derive(Default)]
pub struct FsWatch {
    /// Projects whose `fs` watch this link holds.
    subscribed: BTreeSet<String>,
    /// Projects whose watch already delivered a state: a later one is a resubscribe.
    seen: BTreeSet<String>,
    lost: BTreeMap<String, Lost>,
    /// Expanded folders waiting for the explorer debounce.
    dirs: BTreeSet<String>,
    dirs_due: Option<f64>,
    /// Tracked working copies waiting for the git debounce.
    git: BTreeSet<String>,
    git_due: Option<f64>,
    /// Files this client wrote, and when (epoch milliseconds).
    self_saved: BTreeMap<String, f64>,
    /// "File changed externally" toasts and their file, for Reload.
    reload_toasts: BTreeMap<u64, String>,
    /// Reads asked for with no server link (a headless run or a test), oldest first.
    pub(crate) unsent: Vec<WatchFetch>,
}

/// `normalizeWatchPath`: forward slashes, no trailing slash.
fn normalized(path: &str) -> String {
    let path = path.replace('\\', "/");
    if path.len() > 1 { path.trim_end_matches('/').to_owned() } else { path }
}

/// `getDirname`.
fn dirname(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.rfind('/') {
        None => path,
        Some(0) => "/".to_owned(),
        Some(i) => path[..i].to_owned(),
    }
}

impl State {
    /// The folders the explorer watches: its root and every expanded folder.
    fn watched_dirs(&self) -> Vec<String> {
        self.explorer.tree.root.iter().chain(self.explorer.tree.open.iter()).cloned().collect()
    }

    /// `resolveWatchProjectId`: the registered, non-archived project whose root contains
    /// `dir` (the longest root wins).
    fn watch_project(&self, dir: &str) -> Option<String> {
        let target = normalized(dir);
        self.projects
            .store
            .projects
            .iter()
            .filter(|p| p.is_archived != Some(true))
            .filter_map(|p| Some((p, normalized(p.path.as_deref()?))))
            .filter(|(_, root)| {
                let prefix = if root.ends_with('/') { root.clone() } else { format!("{root}/") };
                target == *root || target.starts_with(&prefix)
            })
            .max_by_key(|(_, root)| root.len())
            .map(|(p, _)| p.id.clone())
    }

    /// The watched folders by the project that serves them.
    fn wanted_watches(&self) -> BTreeMap<String, BTreeSet<String>> {
        let mut wanted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for dir in self.watched_dirs() {
            if let Some(project) = self.watch_project(&dir) {
                wanted.entry(project).or_default().insert(normalized(&dir));
            }
        }
        wanted
    }

    /// The link changed: the watches went with the old one.
    pub(crate) fn fs_watch_reset(&mut self) {
        let w = &mut self.fs_watch;
        w.subscribed.clear();
        w.seen.clear();
        w.lost.clear();
    }

    /// Follows the watched folders with the `fs` watches, re-arms lost ones that came due,
    /// then runs the debounced refreshes that came due. Returns when the next one is due.
    pub(crate) fn fs_watch_tick(&mut self, now: f64) -> Option<f64> {
        self.follow_watches(now);
        if self.fs_watch.dirs_due.is_some_and(|due| due <= now) {
            self.fs_watch.dirs_due = None;
            let open = self.watched_dirs();
            for dir in std::mem::take(&mut self.fs_watch.dirs) {
                if open.contains(&dir) {
                    self.fs_watch_fetch(WatchFetch::List(dir));
                }
            }
        }
        if self.fs_watch.git_due.is_some_and(|due| due <= now) {
            self.fs_watch.git_due = None;
            for key in std::mem::take(&mut self.fs_watch.git) {
                let Some(cwd) = self.git.cache.paths.get(&key).cloned() else { continue };
                self.git_step(model::git::Event::RefreshStatus(cwd.clone()));
                self.git_step(model::git::Event::RefreshDiffStat(cwd));
            }
        }
        let w = &self.fs_watch;
        let rewatch = w.lost.iter().filter(|(p, _)| !w.subscribed.contains(*p)).map(|(_, l)| l.due);
        [w.dirs_due, w.git_due].into_iter().chain(rewatch).flatten().reduce(f64::min)
    }

    fn follow_watches(&mut self, now: f64) {
        let wanted = self.wanted_watches();
        let stale: Vec<String> = self.fs_watch.subscribed.iter().filter(|p| !wanted.contains_key(*p)).cloned().collect();
        for project in stale {
            log::info!("[fs-watch] no folder of a project is watched any more; releasing its watch");
            self.unwatch_project(&project);
        }
        let subscribed = &self.fs_watch.subscribed;
        self.fs_watch.lost.retain(|project, lost| {
            // A project no longer wanted is forgotten; one that ran out of attempts asks again
            // once a folder it did not have is expanded (`watchWebDirectory`).
            wanted.get(project).is_some_and(|dirs| subscribed.contains(project) || lost.due.is_some() || dirs.is_subset(&lost.dirs))
        });
        for project in wanted.keys() {
            if self.fs_watch.subscribed.contains(project) {
                continue;
            }
            match self.fs_watch.lost.get(project) {
                Some(Lost { due: Some(due), .. }) if *due <= now => {}
                Some(_) => continue,
                None => {}
            }
            log::info!("[fs-watch] watching a project");
            if let Some(lost) = self.fs_watch.lost.get_mut(project) {
                lost.due = None;
            }
            self.fs_watch.subscribed.insert(project.clone());
            self.fs_watch.seen.remove(project);
            self.send(Command::Watch { watch: WsWatchName::Fs, scope: project.clone() });
        }
    }

    fn unwatch_project(&mut self, project: &str) {
        self.fs_watch.subscribed.remove(project);
        self.fs_watch.seen.remove(project);
        self.send(Command::Unwatch { watch: WsWatchName::Fs, scope: project.to_owned() });
    }

    /// `rearmEndedWatch`: forget the watch and ask again after the next backoff step.
    fn rearm_watch(&mut self, project: &str) {
        if !self.fs_watch.subscribed.contains(project) {
            return;
        }
        self.unwatch_project(project);
        let dirs = self.wanted_watches().remove(project).unwrap_or_default();
        let lost = self.fs_watch.lost.entry(project.to_owned()).or_default();
        lost.dirs = dirs;
        lost.due = REWATCH_DELAYS.get(lost.attempts).map(|delay| self.now + delay);
        lost.attempts += 1;
        match lost.due {
            Some(due) => log::info!("[fs-watch] watch lost; asking again in {:.0}s", due - self.now),
            None => log::warn!("[fs-watch] watch lost; giving up until another folder is expanded"),
        }
    }

    /// An `fs` watch frame: a state (`delta: None`) or a delta.
    pub(crate) fn fs_watch_frame(&mut self, project: &str, delta: Option<Value>) {
        if !self.fs_watch.subscribed.contains(project) {
            return;
        }
        let Some(delta) = delta else {
            self.fs_watch.lost.remove(project);
            if !self.fs_watch.seen.insert(project.to_owned()) {
                log::info!("[fs-watch] watch resubscribed; refreshing the watched folders");
                let dirs = self.wanted_watches().remove(project).unwrap_or_default();
                for dir in dirs {
                    let probe = if dir.ends_with('/') { format!("{dir}.") } else { format!("{dir}/.") };
                    self.fs_changed(&probe);
                }
            }
            return;
        };
        match serde_json::from_value::<FsWatchDelta>(delta) {
            Ok(FsWatchDelta::Ended(ended)) => {
                log::info!("[fs-watch] the host ended a watch: {}", ended.reason);
                self.rearm_watch(project);
            }
            Ok(FsWatchDelta::Change(change)) => {
                let root = normalized(&change.root);
                for path in change.paths.iter().filter(|p| p.replace('\\', "/").starts_with(&root)) {
                    self.fs_changed(path);
                }
            }
            Err(e) => log::warn!("[fs-watch] unreadable fs delta: {e}"),
        }
    }

    /// The host refused a project's watch.
    pub(crate) fn fs_watch_refused(&mut self, project: &str) {
        self.rearm_watch(project);
    }

    /// `handleFileWritten` for one changed path.
    fn fs_changed(&mut self, path: &str) {
        let now = self.now;
        // `scheduleGitStatusRefreshForPath`.
        let key = model::git::selectors::deepest_tracked_key(path, self.git.cache.paths.keys().map(String::as_str)).map(str::to_owned);
        if let Some(key) = key {
            self.fs_watch.git.insert(key);
            self.fs_watch.git_due = Some(now + GIT_DEBOUNCE);
        }
        // `scheduleRefresh` of the parent, when it is expanded.
        let parent = dirname(path);
        if let Some(dir) = self.watched_dirs().into_iter().find(|d| normalized(d) == parent) {
            self.fs_watch.dirs.insert(dir);
            self.fs_watch.dirs_due = Some(now + DIR_DEBOUNCE);
        }
        let Some(doc) = self.editors.docs.docs.get(path) else { return };
        let epoch = self.editors.now;
        if self.fs_watch.self_saved.remove(path).is_some_and(|at| epoch - at <= SELF_SAVE_GRACE_MS) {
            return;
        }
        if epoch - doc.modified_at < RECENT_MS {
            return;
        }
        if !doc.is_dirty() {
            self.editors.step(model::editor::Event::Refresh { path: path.to_owned(), force: false });
            self.run_editor_effects();
            return;
        }
        let name = path.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(path);
        let toast = self.toasts.push(self.now, ToastKind::Message, "File changed externally", Some(name));
        self.toasts.action(toast, "Reload");
        self.fs_watch.reload_toasts.insert(toast, path.to_owned());
    }

    /// The toast's Reload: read the disk version over the unsaved edits.
    pub(crate) fn run_fs_watch_reload(&mut self, toast: u64) {
        let Some(path) = self.fs_watch.reload_toasts.remove(&toast) else { return };
        self.toasts.dismiss(toast);
        log::info!("[fs-watch] reloading a file changed externally over its unsaved edits");
        self.editors.step(model::editor::Event::Refresh { path, force: true });
        self.run_editor_effects();
    }

    /// `markEditorSelfSave`: this client's write of `path` landed.
    pub(crate) fn fs_watch_self_saved(&mut self, path: &str) {
        self.fs_watch.self_saved.insert(path.to_owned(), self.editors.now);
    }

    pub(crate) fn fs_watch_fetch(&mut self, tag: WatchFetch) {
        let path = match &tag {
            WatchFetch::List(dir) => format!("/fs/ls?path={}", ui::composer::encode_query(dir)),
            WatchFetch::Read(file) => format!("/fs/read?path={}", ui::composer::encode_query(file)),
        };
        match &mut self.host {
            Some(host) => host.fetch(path, Fetch::FsWatch(tag)),
            None => self.fs_watch.unsent.push(tag),
        }
    }

    pub(crate) fn fs_watch_fetched(&mut self, tag: WatchFetch, result: Result<Value, HttpError>) {
        match tag {
            WatchFetch::List(dir) => match result.ok().and_then(|v| Entry::parse_listing(&v)) {
                // `refreshDirectory` silently keeps the listing it had when the read fails.
                None => log::warn!("[fs-watch] a changed folder could not be listed again"),
                Some(entries) => {
                    self.explorer.step(model::explorer::Event::Listed { dir, result: Ok(entries) });
                    self.run_explorer_effects();
                }
            },
            WatchFetch::Read(path) => {
                let result = match result {
                    Ok(v) => v
                        .get("content")
                        .and_then(Value::as_str)
                        .map(|content| Read {
                            content: content.to_owned(),
                            modified_at: v.get("modifiedAt").and_then(Value::as_f64).unwrap_or(0.0),
                            content_hash: v.get("contentHash").and_then(Value::as_str).map(str::to_owned),
                        })
                        .ok_or_else(|| ("UNREADABLE".to_owned(), "the read had no text content".to_owned())),
                    Err(HttpError::Refused { code, message, .. }) => Err((code, message)),
                    Err(e) => Err(("NETWORK_ERROR".to_owned(), e.to_string())),
                };
                self.editors.step(model::editor::Event::Refreshed { path, result });
                self.run_editor_effects();
            }
        }
    }
}
