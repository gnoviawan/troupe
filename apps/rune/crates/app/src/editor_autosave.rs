//! Auto save (`lib/editor-auto-save.ts`): with Settings → Auto save on, a dirty file is
//! written once its buffer rests for `editorAutoSaveDelayMs`; every edit restarts the wait.
//! A file with a draft conflict, or whose last save the host refused because the disk changed,
//! waits for the user's choice instead. A file mid-write or mid-reload waits another window.
//! Auto save writes silently (no "saved" toast); a failure toasts once per failure episode
//! and retries after another window.

use std::collections::{BTreeMap, BTreeSet};

use model::editor::{Event, Load};
use ui::overlay::ToastKind;

use crate::State;

/// `DEFAULT_AUTO_SAVE_DELAY_MS`, for a missing or non-positive delay.
const DEFAULT_DELAY_MS: f64 = 1000.0;
/// `MIN_AUTO_SAVE_DELAY_MS`.
const MIN_DELAY_MS: f64 = 100.0;

#[derive(Default)]
pub(crate) struct AutoSave {
    /// Each open file's buffer version when last seen, and when its timer fires (app clock
    /// seconds); `None` while no timer runs.
    timers: BTreeMap<String, ((u64, u64), Option<f64>)>,
    /// Files whose write in flight is an auto save.
    pub(crate) writing: BTreeSet<String>,
    /// Files whose last auto save failed: no further toast until the next edit.
    failed: BTreeSet<String>,
    /// Files whose save a rename held at the last tick.
    held: BTreeSet<String>,
    /// Auto save was on at the last tick.
    on: bool,
}

impl State {
    fn auto_save_on(&self) -> bool {
        self.settings.bool("editorAutoSave")
    }

    /// `resolveDelayMs`, in seconds.
    fn auto_save_delay(&self) -> f64 {
        let raw = self.settings.get("editorAutoSaveDelayMs").as_f64().unwrap_or(0.0);
        let ms = if raw.is_finite() && raw > 0.0 { raw.max(MIN_DELAY_MS) } else { DEFAULT_DELAY_MS };
        ms / 1000.0
    }

    /// Arms a timer for every edited file and saves the files whose timer is up.
    pub(crate) fn auto_save_tick(&mut self, now: f64) {
        self.auto_save_run(now, false);
    }

    /// [`State::auto_save_tick`]; with `flush`, a pending timer, or one an edit since the last
    /// tick arms, is up now.
    fn auto_save_run(&mut self, now: f64, flush: bool) {
        let on = self.auto_save_on();
        let delay = self.auto_save_delay();
        // Turning auto save on covers buffers that were already dirty (`scheduleAllDirtyAutoSaves`).
        let turned_on = on && !self.session.editor_host.auto.on;
        self.session.editor_host.auto.on = on;
        let held = self.session.editor_host.held_in(&self.session.workspace.store.active_project_id);
        let docs = &self.session.editors.docs.docs;
        let auto = &mut self.session.editor_host.auto;
        auto.timers.retain(|path, _| docs.contains_key(path));
        auto.writing.retain(|path| docs.contains_key(path));
        auto.failed.retain(|path| docs.contains_key(path));
        let mut due = Vec::new();
        for (path, doc) in docs {
            let version = doc.version();
            let entry = auto.timers.entry(path.clone()).or_insert(((u64::MAX, u64::MAX), None));
            if entry.0 != version {
                entry.0 = version;
                auto.failed.remove(path);
                entry.1 = doc.is_dirty().then_some(now + delay);
            } else if turned_on && doc.is_dirty() {
                entry.1 = Some(now + delay);
            }
            if held.contains(path) {
                // The save a rename holds writes this buffer once the rename answers, so no
                // timer runs; a project left takes the latest text into the held save.
                entry.1 = (flush && doc.is_dirty()).then_some(now);
            } else {
                // Released, and still dirty (its write failed, or it is still on the wire):
                // auto save picks the file up again.
                if auto.held.contains(path) && doc.is_dirty() && entry.1.is_none() {
                    entry.1 = Some(now + delay);
                }
                if flush && entry.1.is_some() {
                    entry.1 = Some(now);
                }
            }
            if !on {
                entry.1 = None;
                continue;
            }
            if entry.1.is_none_or(|at| at > now) {
                continue;
            }
            entry.1 = None;
            if !doc.is_dirty() || doc.external_conflict || doc.draft_conflict.is_some() {
                continue;
            }
            if doc.saving.is_some() || doc.load == Load::Loading {
                entry.1 = Some(now + delay);
                continue;
            }
            due.push(path.clone());
        }
        auto.held = held;
        if due.is_empty() {
            return;
        }
        for path in due {
            log::info!("[editor] auto save {}", file_name(&path));
            self.session.editor_host.auto.writing.insert(path.clone());
            self.session.editors.step(Event::Save { path });
        }
        self.run_editor_effects();
    }

    /// When the next auto save timer fires.
    pub(crate) fn next_auto_save(&self) -> Option<f64> {
        if !self.session.editor_host.auto.on {
            return None;
        }
        self.session.editor_host.auto.timers.values().filter_map(|(_, at)| *at).reduce(f64::min)
    }

    /// Saves every file with a pending timer now (`flushPendingAutoSaves`): before its project
    /// is left.
    pub(crate) fn flush_auto_saves(&mut self) {
        if !self.auto_save_on() {
            return;
        }
        self.auto_save_run(self.now, true);
    }

    /// A save landed: true when it was an auto save, which writes silently.
    pub(crate) fn auto_save_landed(&mut self, path: &str) -> bool {
        self.session.editor_host.auto.failed.remove(path);
        self.session.editor_host.auto.writing.remove(path)
    }

    /// A save failed: true when it was an auto save. A refusal because the disk changed waits
    /// for the user's Reload or Overwrite; any other failure toasts once and retries.
    pub(crate) fn auto_save_failed(&mut self, path: &str) -> bool {
        if !self.session.editor_host.auto.writing.remove(path) {
            // The user asked for this save too, while auto save's write was on the wire. It
            // toasts as theirs, and auto save still has the text to write. For a save that a
            // rename held, the next tick starts the timer.
            if !self.session.editor_host.auto.held.contains(path) {
                self.retry_auto_save(path);
            }
            return false;
        }
        let Some(doc) = self.session.editors.docs.docs.get(path) else {
            return true;
        };
        if !doc.is_dirty() || doc.external_conflict {
            return true;
        }
        if self.session.editor_host.auto.failed.insert(path.to_owned()) {
            self.toasts.push(self.now, ToastKind::Error, "Auto save failed", Some(file_name(path)));
        }
        self.retry_auto_save(path);
        true
    }

    /// Starts the timer of a file whose save failed, unless one runs or the user must choose
    /// between the disk and the buffer first.
    fn retry_auto_save(&mut self, path: &str) {
        let waits = self.session.editors.docs.docs.get(path).is_some_and(|doc| doc.is_dirty() && !doc.external_conflict);
        if !waits || !self.auto_save_on() {
            return;
        }
        let at = self.now + self.auto_save_delay();
        if let Some(entry) = self.session.editor_host.auto.timers.get_mut(path) {
            entry.1.get_or_insert(at);
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
