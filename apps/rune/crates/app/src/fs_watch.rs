//! The host filesystem watch (`WsWatchName::Fs`, scope = the project id).
//!
//! React watches the project root and each expanded explorer folder
//! (`watchDirectory`). On the web that is one `fs` subscription per project.
//! A delta refreshes expanded folders after 300 ms, reloads a clean editor
//! buffer, toasts a dirty one with Reload, and refreshes git status after 1 s.
//! The same chain runs for a media tab. A later state frame means changes were
//! missed, so the open folders list again. A change to a mounted canvas's
//! document asks the host what changed after 250 ms (`canvas-disk-watch.ts`).

use std::collections::{BTreeMap, BTreeSet};

use client::ws::Command;
use model::explorer::{self, Event as TreeEvent};
use model::git::Event as GitEvent;
use serde_json::Value;
use troupe_protocol::ws::WsWatchName;
use ui::overlay::ToastKind;

use crate::State;
use crate::host::Fetch;

/// Explorer refresh debounce (`useFileWatcher`, 300 ms).
const EXPLORER_FLUSH: f64 = 0.3;
/// Git status debounce (`scheduleGitStatusRefreshForPath`, 1 s).
const GIT_FLUSH: f64 = 1.0;
/// Our own save (`SELF_SAVE_GRACE_MS`).
const SELF_SAVE: f64 = 3.0;
/// A text file touched this recently is left alone (`lastModified`, 2 s).
const TEXT_QUIET_MS: f64 = 2_000.0;
/// One save is several notify events; a canvas checks disk once they settle (`SETTLE_MS`).
const CANVAS_SETTLE: f64 = 0.25;
/// Re-arm delays after the host ends the watch (`REWATCH_DELAYS_MS`).
const REARM: [f64; 3] = [2.0, 10.0, 30.0];

#[derive(Default)]
pub(crate) struct FsWatch {
    /// The project id the socket is watching.
    project: Option<String>,
    /// A project whose watch ended, waiting out the re-arm delay.
    held: Option<String>,
    rearm_at: Option<f64>,
    attempts: u32,
    /// The project whose watch we stopped re-arming. Cleared when another project is active.
    gave_up: Option<String>,
    /// The first state frame has arrived.
    seen: bool,
    dirs: BTreeSet<String>,
    dirs_at: Option<f64>,
    /// The working copies whose files changed.
    git: BTreeSet<String>,
    git_at: Option<f64>,
    /// Project id to the time its canvas checks disk.
    canvas: BTreeMap<String, f64>,
    /// Path to the clock time of our write.
    saved: BTreeMap<String, f64>,
    /// Toast id to the dirty file its Reload reads again.
    reloads: BTreeMap<u64, String>,
    /// Clean files a watch asked to read again. Tests read this.
    #[cfg(test)]
    pub(crate) reads: Vec<String>,
}

impl State {
    /// Subscribes the active project, flushes debounced refreshes, and returns
    /// the next time it wants to run.
    pub(crate) fn sync_fs_watch(&mut self) -> Option<f64> {
        self.sync_fs_subscription();
        let dirs = self.flush_fs_dirs();
        let git = self.flush_fs_git();
        let canvas = self.flush_fs_canvas();
        [self.session.fs_watch.rearm_at, dirs, git, canvas]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// A save this client sent. The next watch of this path within 3 s is ours.
    pub(crate) fn note_self_save(&mut self, path: &str) {
        self.session.fs_watch.saved.insert(path.to_owned(), self.now);
    }

    /// The write's reply: holds the mark for its watcher event, but only while the send's mark
    /// is unconsumed. A watcher event that already arrived took it, and a fresh mark would then
    /// swallow a real external change (`noteSelfSave` once per write).
    pub(crate) fn renew_self_save(&mut self, path: &str) {
        let want = slash(path);
        if let Some((_, at)) = self.session.fs_watch.saved.iter_mut().find(|(key, _)| slash(key) == want) {
            *at = self.now;
        }
    }

    /// Drops reload toasts that the user closed or that expired, so the next change can toast.
    pub(crate) fn sweep_fs_reloads(&mut self) {
        self.session.fs_watch.reloads.retain(|id, _| self.toasts.contains(*id));
    }

    /// The close button on a reload toast: forget it without reloading the file.
    pub(crate) fn forget_fs_reload(&mut self, id: u64) {
        self.session.fs_watch.reloads.remove(&id);
    }

    /// The Reload button on a "File changed externally" toast.
    pub(crate) fn fs_watch_action(&mut self, toast: u64) {
        let Some(path) = self.session.fs_watch.reloads.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        log::info!("[fs-watch] reload {path}");
        self.session.editors.step(model::editor::Event::Reload { path });
        self.run_editor_effects();
    }

    /// The Overwrite button on the "File changed externally" toast a refused save raised.
    pub(crate) fn fs_watch_cancel(&mut self, toast: u64) {
        let Some(path) = self.session.fs_watch.reloads.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        log::info!("[fs-watch] overwrite {path}");
        self.session.editor_host.overwriting.insert(path.clone());
        self.session.editors.step(model::editor::Event::Overwrite { path });
        self.run_editor_effects();
    }

    /// The host refused a save because `path` changed on disk (`notifyExternalChange`): one
    /// "File changed externally" toast with Overwrite and Reload, in place of the watcher's
    /// Reload-only toast for the same file.
    pub(crate) fn toast_save_conflict(&mut self, path: &str) {
        self.sweep_fs_reloads();
        let stale: Vec<u64> = self.session.fs_watch.reloads.iter().filter(|(_, p)| *p == path).map(|(id, _)| *id).collect();
        for id in stale {
            self.session.fs_watch.reloads.remove(&id);
            self.toasts.dismiss(id);
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
        let id = self.toasts.push(self.now, ToastKind::Message, "File changed externally", Some(&name));
        self.toasts.action(id, "Reload");
        self.toasts.cancel(id, "Overwrite");
        self.session.fs_watch.reloads.insert(id, path.to_owned());
    }

    pub(crate) fn fs_state(&mut self, scope: &str, _state: &Value) {
        if self.session.fs_watch.project.as_deref() != Some(scope) {
            return;
        }
        self.session.fs_watch.attempts = 0;
        self.session.fs_watch.gave_up = None;
        let first = !self.session.fs_watch.seen;
        self.session.fs_watch.seen = true;
        if first {
            log::info!("[fs-watch] project {scope} watch is live");
            return;
        }
        log::info!("[fs-watch] project {scope} watch reset; refreshing open folders");
        self.schedule_open_tree();
    }

    pub(crate) fn fs_delta(&mut self, scope: &str, delta: &Value) {
        if self.session.fs_watch.project.as_deref() != Some(scope) {
            return;
        }
        if delta.get("ended").and_then(Value::as_bool) == Some(true) {
            let reason = delta
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("ended");
            log::warn!("[fs-watch] host ended the watch for project {scope}: {reason}");
            self.fs_ended(scope);
            return;
        }
        let Some(root) = delta.get("root").and_then(Value::as_str) else {
            log::warn!("[fs-watch] project {scope} delta has no root");
            return;
        };
        let Some(paths) = delta.get("paths").and_then(Value::as_array) else {
            return;
        };
        let root = slash(root);
        let mut count = 0;
        for path in paths {
            let Some(path) = path.as_str() else { continue };
            let path = slash(path);
            if !explorer::is_within(&path, &root) {
                continue;
            }
            count += 1;
            self.on_fs_path(&path);
        }
        if count > 0 {
            log::info!("[fs-watch] project {scope} changed {count} paths");
        }
    }

    pub(crate) fn fs_ended(&mut self, scope: &str) {
        if self.session.fs_watch.project.as_deref() != Some(scope)
            && self.session.fs_watch.held.as_deref() != Some(scope)
        {
            return;
        }
        self.drop_fs_watch();
        let attempt = self.session.fs_watch.attempts as usize;
        if attempt >= REARM.len() {
            log::warn!("[fs-watch] gave up re-arming project {scope}");
            self.session.fs_watch.gave_up = Some(scope.to_owned());
            self.session.fs_watch.held = None;
            self.session.fs_watch.rearm_at = None;
            return;
        }
        let delay = REARM[attempt];
        self.session.fs_watch.attempts += 1;
        self.session.fs_watch.held = Some(scope.to_owned());
        self.session.fs_watch.rearm_at = Some(self.now + delay);
        log::info!("[fs-watch] project {scope} watch re-arms in {delay}s");
    }

    fn sync_fs_subscription(&mut self) {
        let want = self.fs_project();
        if self.session.fs_watch.gave_up.is_some() && self.session.fs_watch.gave_up != want {
            self.session.fs_watch.gave_up = None;
            self.session.fs_watch.attempts = 0;
        }
        if self.session.fs_watch.gave_up.is_some() {
            return;
        }
        // A re-arm waits only while the same project is still the one on screen.
        // `held == want` is also true when both are empty, and that must not
        // keep a watch of a project the user already left.
        if self.session.fs_watch.held.is_some() && self.session.fs_watch.held != want {
            self.session.fs_watch.held = None;
            self.session.fs_watch.rearm_at = None;
            self.session.fs_watch.attempts = 0;
        }
        if self.session.fs_watch.held.is_some() {
            if let Some(at) = self.session.fs_watch.rearm_at
                && self.now >= at
            {
                self.arm_fs_watch(want);
            }
            return;
        }
        if self.session.fs_watch.project == want {
            return;
        }
        self.drop_fs_watch();
        self.session.fs_watch.attempts = 0;
        self.session.fs_watch.rearm_at = None;
        self.session.fs_watch.held = None;
        self.session.fs_watch.dirs.clear();
        self.session.fs_watch.dirs_at = None;
        self.session.fs_watch.git.clear();
        self.session.fs_watch.git_at = None;
        self.arm_fs_watch(want);
    }

    fn fs_project(&self) -> Option<String> {
        self.active_project()
            .filter(|p| p.path.as_ref().is_some_and(|path| !path.is_empty()))
            .map(|p| p.id.clone())
    }

    fn arm_fs_watch(&mut self, id: Option<String>) {
        let Some(id) = id else { return };
        self.session.fs_watch.held = None;
        self.session.fs_watch.rearm_at = None;
        self.session.fs_watch.seen = false;
        self.session.fs_watch.project = Some(id.clone());
        log::info!("[fs-watch] watching project {id}");
        self.send(Command::Watch {
            watch: WsWatchName::Fs,
            scope: id,
        });
    }

    fn drop_fs_watch(&mut self) {
        if let Some(id) = self.session.fs_watch.project.take() {
            log::info!("[fs-watch] stopped watching project {id}");
            self.send(Command::Unwatch {
                watch: WsWatchName::Fs,
                scope: id,
            });
        }
        self.session.fs_watch.seen = false;
    }

    fn schedule_open_tree(&mut self) {
        let dirs: Vec<String> = self
            .session.explorer
            .tree
            .root
            .iter()
            .cloned()
            .chain(self.session.explorer.tree.open.iter().cloned())
            .collect();
        for dir in dirs {
            self.session.fs_watch.dirs.insert(dir);
        }
        if !self.session.fs_watch.dirs.is_empty() {
            self.session.fs_watch.dirs_at = Some(self.now + EXPLORER_FLUSH);
        }
    }

    fn on_fs_path(&mut self, path: &str) {
        let parent = slash(explorer::parent_of(path));
        self.schedule_dir(&parent);
        self.schedule_git(path);
        self.schedule_canvas(path);
        if self.consume_self_save(path) {
            return;
        }
        if let Some(open) = self.keyed(&self.session.editors.docs.docs, path) {
            self.on_editor_path(&open);
        } else if let Some(open) = self.keyed(&self.session.viewers.files, path) {
            log::info!("[fs-watch] reload media {open}");
            self.session.viewers.reload(&open);
            self.run_viewer_effects();
        }
    }

    /// The stored key equal to `path` once both use `/`.
    fn keyed<V>(&self, map: &std::collections::BTreeMap<String, V>, path: &str) -> Option<String> {
        let want = slash(path);
        map.keys().find(|key| slash(key) == want).cloned()
    }

    fn schedule_dir(&mut self, dir: &str) {
        let Some(stored) = self.stored_dir(dir) else {
            return;
        };
        self.session.fs_watch.dirs.insert(stored);
        self.session.fs_watch.dirs_at = Some(self.now + EXPLORER_FLUSH);
    }

    /// The root or an open folder, in the tree's own spelling.
    fn stored_dir(&self, dir: &str) -> Option<String> {
        let want = slash(dir).trim_end_matches('/').to_owned();
        if want.is_empty() {
            return None;
        }
        let same = |p: &str| slash(p).trim_end_matches('/') == want;
        if self.session.explorer.tree.root.as_deref().is_some_and(same) {
            return self.session.explorer.tree.root.clone();
        }
        self.session.explorer.tree.open.iter().find(|p| same(p)).cloned()
    }

    /// The deepest working copy on screen that holds `path` is read again: a worktree lies inside
    /// its project's folder (`deepestTrackedKey`).
    fn schedule_git(&mut self, path: &str) {
        let path = slash(path);
        let folder = self.active_project().and_then(|p| p.path.clone());
        let copies = self.session.explorer.tree.root.clone().into_iter().chain(folder).chain(self.git_cwd()).chain(self.git_other_cwds());
        let deepest = copies.filter(|cwd| explorer::is_within(&path, slash(cwd).trim_end_matches('/'))).max_by_key(|cwd| slash(cwd).trim_end_matches('/').len());
        let Some(cwd) = deepest else { return };
        self.session.fs_watch.git.insert(cwd);
        self.session.fs_watch.git_at = Some(self.now + GIT_FLUSH);
    }

    /// Our own canvas writes reach here too; the host tells them apart by content hash.
    fn schedule_canvas(&mut self, path: &str) {
        let due = self.now + CANVAS_SETTLE;
        for session in self.session.canvases.sessions.values() {
            if ui::canvas::same_doc(&session.doc_path, path) {
                self.session.fs_watch.canvas.insert(session.project_id.clone(), due);
            }
        }
    }

    fn flush_fs_canvas(&mut self) -> Option<f64> {
        let now = self.now;
        let due: Vec<String> = self.session.fs_watch.canvas.iter().filter(|(_, at)| now >= **at).map(|(id, _)| id.clone()).collect();
        for project_id in &due {
            self.session.fs_watch.canvas.remove(project_id);
            log::info!("[fs-watch] a canvas document changed on disk; checking it");
            self.session.canvases.check_disk(project_id);
        }
        if !due.is_empty() {
            self.run_canvas_effects();
        }
        self.session.fs_watch.canvas.values().copied().reduce(f64::min)
    }

    fn flush_fs_dirs(&mut self) -> Option<f64> {
        let Some(at) = self.session.fs_watch.dirs_at else {
            return None;
        };
        if self.now < at {
            return Some(at);
        }
        let dirs: Vec<String> = std::mem::take(&mut self.session.fs_watch.dirs)
            .into_iter()
            .collect();
        self.session.fs_watch.dirs_at = None;
        if !dirs.is_empty() {
            log::info!("[fs-watch] refresh {} folders", dirs.len());
            self.session.explorer.step(TreeEvent::RefreshDirs(dirs));
            self.run_explorer_effects();
        }
        None
    }

    fn flush_fs_git(&mut self) -> Option<f64> {
        let Some(at) = self.session.fs_watch.git_at else {
            return None;
        };
        if self.now < at {
            return Some(at);
        }
        // A git write in flight holds the index; the refresh runs once it settles.
        if self.session.git.mutating {
            return None;
        }
        self.session.fs_watch.git_at = None;
        for cwd in std::mem::take(&mut self.session.fs_watch.git) {
            log::info!("[fs-watch] refresh git status {cwd}");
            self.git_step(GitEvent::RefreshStatus(cwd.clone()));
            self.git_step(GitEvent::RefreshDiffStat(cwd));
        }
        None
    }

    fn on_editor_path(&mut self, path: &str) {
        let quiet = self.session.editors.docs.docs.get(path).is_some_and(|doc| {
            doc.load == model::editor::Load::Ready
                && crate::editor_host::epoch_ms() - doc.modified_at < TEXT_QUIET_MS
        });
        if quiet {
            return;
        }
        let dirty = self
            .session.editors
            .docs
            .docs
            .get(path)
            .is_some_and(|doc| doc.is_dirty() || doc.draft_conflict.is_some());
        if !dirty {
            self.refresh_editor(path);
            return;
        }
        self.sweep_fs_reloads();
        if self.session.fs_watch.reloads.values().any(|saved| saved == path) {
            return;
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
        log::info!("[fs-watch] dirty file changed externally: {name}");
        let id = self.toasts.push(
            self.now,
            ToastKind::Message,
            "File changed externally",
            Some(&name),
        );
        self.toasts.action(id, "Reload");
        self.session.fs_watch.reloads.insert(id, path.to_owned());
    }

    fn refresh_editor(&mut self, path: &str) {
        log::info!("[fs-watch] reload clean file {path}");
        #[cfg(test)]
        self.session.fs_watch.reads.push(path.to_owned());
        let url = format!("/fs/read?path={}", ui::composer::encode_query(path));
        match &mut self.session.host {
            Some(host) => host.fetch(url, Fetch::FileRefresh(path.to_owned())),
            None => self.session.editors.step(model::editor::Event::Refreshed {
                path: path.to_owned(),
                result: Err(("NO_SERVER".into(), "No server".into())),
            }),
        }
    }

    /// True when this change is our own write, within the grace window.
    fn consume_self_save(&mut self, path: &str) -> bool {
        let want = slash(path);
        let Some(key) = self
            .session.fs_watch
            .saved
            .keys()
            .find(|key| slash(key) == want)
            .cloned()
        else {
            return false;
        };
        let at = self.session.fs_watch.saved.remove(&key).unwrap_or(0.0);
        self.now - at <= SELF_SAVE
    }
}

fn slash(path: &str) -> String {
    path.replace('\\', "/")
}
