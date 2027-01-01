//! Quitting the app (`use-app-close.ts`): unsaved files ask first, then what still waits to be
//! saved goes out, and the app ends once the host answered or [`FLUSH_SECS`] passed.

use rune::{El, Tx};
use ui::overlay::ConfirmDialog;

use crate::State;
use crate::sync::Pending;

/// How long the last saves may take (`CLOSE_WRITE_TIMEOUT_MS`).
pub const FLUSH_SECS: f64 = 1.0;

const SAVE_FAILED: &str = "Some files failed to save. Please try again or discard changes.";

#[derive(Debug, Default, PartialEq)]
pub(crate) enum Quit {
    #[default]
    No,
    /// The dialog asks about this many unsaved files.
    Asking(usize),
    /// Save all was pressed: the files are being written.
    /// `quiet` are the files whose own message it holds back.
    Saving { files: usize, quiet: Vec<String> },
    /// Don't save was pressed.
    Discarded,
    /// The last saves are out; the app ends when they are answered, or then.
    Leaving { until: f64 },
}

/// What a request to quit led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitStep {
    /// The dialog is up: a hidden window has to show.
    Asking,
    /// The app ends on its own within [`FLUSH_SECS`].
    Leaving,
}

impl State {
    /// The user asked to quit (the window's close button on Windows, the tray, the menu).
    pub fn quit_requested(&mut self, tx: &mut Tx) -> QuitStep {
        match self.quit {
            Quit::Leaving { .. } => return QuitStep::Leaving,
            Quit::Asking(_) | Quit::Saving { .. } => return QuitStep::Asking,
            Quit::No | Quit::Discarded => {}
        }
        self.sync_editors();
        match self.unsaved_files().len() {
            0 => {
                self.quit_after_saves(tx);
                QuitStep::Leaving
            }
            files => {
                log::info!("[quit] {files} files are unsaved; asking");
                self.quit = Quit::Asking(files);
                QuitStep::Asking
            }
        }
    }

    /// Ends the app once what waits to be saved is on the host. Unsaved files are not asked
    /// about: their drafts are kept with the workspace.
    pub fn quit_after_saves(&mut self, tx: &mut Tx) {
        if matches!(self.quit, Quit::Leaving { .. }) {
            return;
        }
        self.now = tx.clock();
        self.quit = Quit::Leaving { until: self.now + FLUSH_SECS };
        self.flush_saves();
        log::info!("[quit] saving what is left ({} saves), then leaving", self.saves_out());
        tx.wake_at(self.now);
    }

    fn unsaved_files(&self) -> Vec<String> {
        self.session.editors.docs.docs.values().filter(|doc| doc.needs_attention()).map(|doc| doc.path.clone()).collect()
    }

    fn quit_save_all(&mut self) {
        let Quit::Asking(files) = self.quit else { return };
        for path in self.unsaved_files() {
            self.session.editors.save(&path);
        }
        self.run_editor_effects();
        // The dialog speaks for these saves, so they toast nothing of their own.
        let saving: Vec<String> = self.session.editors.docs.docs.values().filter(|doc| doc.saving.is_some()).map(|doc| doc.path.clone()).collect();
        let held = self.session.editor_host.held_in(&self.session.workspace.store.active_project_id);
        let quiet = saving.into_iter().chain(held).filter(|path| self.session.editor_host.quiet.insert(path.clone())).collect();
        self.quit = Quit::Saving { files, quiet };
    }

    /// A file whose save the dialog speaks for has a new path.
    pub(crate) fn quit_quiet_moved(&mut self, from: &str, to: &str) {
        if let Quit::Saving { quiet, .. } = &mut self.quit
            && let Some(path) = quiet.iter_mut().find(|path| *path == from)
        {
            to.clone_into(path);
        }
    }

    fn quit_cancel(&mut self) {
        log::info!("[quit] cancelled");
        if let Quit::Saving { quiet, .. } = &self.quit {
            // Nobody speaks for these saves any more.
            for path in quiet {
                self.session.editor_host.quiet.remove(path);
            }
        }
        self.quit = Quit::No;
    }

    /// Sends every save that waits for a pause in the changes, or for its next try.
    pub fn flush_saves(&mut self) {
        let now = self.now;
        self.flush_own_saves();
        for parked in self.fleet.parked.values_mut() {
            parked.now = now;
            parked.flush_own_saves();
        }
    }

    /// Sends what waited for an answer that is in now. A computer in the background has no other
    /// tick that does.
    pub(crate) fn continue_saves(&mut self, now: f64) {
        self.composer_drafts_tick();
        self.group_drafts_tick();
        self.terminal_layout_tick();
        for parked in self.fleet.parked.values_mut() {
            parked.now = now;
            parked.composer_drafts_tick();
            parked.group_drafts_tick();
            parked.terminal_layout_tick();
        }
    }

    /// What this computer's own screens hold back.
    fn flush_own_saves(&mut self) {
        self.flush_drafts();
        self.flush_workspace_record();
        self.flush_composer_drafts();
        self.flush_group_drafts();
        self.flush_terminal_layout();
        self.flush_hidden_terminal_layouts();
        if self.prefs_save_held() {
            self.sidebar_reread_prefs_now();
        }
        self.prefs_save_owed();
    }

    /// The saves whose answer is still out.
    pub(crate) fn saves_out(&self) -> usize {
        let saves = |pending: &&Pending| {
            matches!(
                pending,
                Pending::WriteDraft(_)
                    | Pending::WriteShared(_)
                    | Pending::Write(_)
                    | Pending::WriteTerminalLayout(_)
                    // Read right before the write, to merge into.
                    | Pending::RefreshTerminalLayout(_)
                    | Pending::WritePrefs { .. }
                    | Pending::WriteWorkspace(_)
                    | Pending::WriteNotes(_)
                    | Pending::WriteSidebarLayout(_)
                    | Pending::McpSave(..)
                    // A message that was just sent.
                    | Pending::Prompt { .. }
                    | Pending::Steer(..)
                    | Pending::Answer(_)
            )
        };
        let own = |s: &State| {
            // Also of a file whose tab closed since.
            s.session.sync.pending.values().filter(saves).count()
                // A note record read to save a change over it.
                + s.session.sync.pending.values().filter(|p| matches!(p, Pending::ReadNotes(chat) if s.session.chat.notes.is_saving_after_read(chat))).count()
                + s.session.editor_host.writing.values().sum::<usize>()
                + s.session.editor_host.held_saves()
                + s.composer_drafts_unsaved()
                + usize::from(s.prefs_save_held())
                // The prefs are written once their secrets are stored.
                + usize::from(s.session.secrets.committing())
                // What was just pressed or sent in Crew, and what is half written in its groups.
                + usize::from(s.crew_has_unanswered() || s.crew_ui.rooms.unsaved())
        };
        own(self) + self.fleet.parked.values().map(|parked| own(parked)).sum::<usize>()
    }

    /// Each frame: Save all's end, then the app's.
    pub(crate) fn quit_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        match self.quit {
            Quit::No | Quit::Asking(_) => (false, None),
            Quit::Discarded => {
                self.quit_after_saves(tx);
                (true, None)
            }
            Quit::Saving { .. } => {
                if self.rename_holds_a_save() || self.session.editors.docs.docs.values().any(model::editor::Doc::save_ahead) {
                    return (false, None);
                }
                match self.unsaved_files().len() {
                    0 => self.quit_after_saves(tx),
                    files => {
                        log::warn!("[quit] {files} files could not be saved");
                        self.quit = Quit::Asking(files);
                        self.toast_error(SAVE_FAILED, "");
                    }
                }
                (true, None)
            }
            Quit::Leaving { until } => {
                self.continue_saves(now);
                let left = self.saves_out();
                if left > 0 && now < until {
                    return (false, Some(until));
                }
                if left > 0 {
                    log::warn!("[quit] {left} saves had no answer in {FLUSH_SECS} s; leaving anyway");
                }
                tx.quit();
                (false, None)
            }
        }
    }
}

/// `WorkspaceCloseDialogs`' app close confirm.
pub(crate) fn dialog(s: &State, t: &'static theme::Tokens, layer: &mut Vec<El>) {
    let files = match &s.quit {
        Quit::Asking(files) | Quit::Saving { files, .. } => files,
        Quit::No | Quit::Discarded | Quit::Leaving { .. } => return,
    };
    let files = *files;
    let plural = if files == 1 { "" } else { "s" };
    ConfirmDialog::new("quit-unsaved", format!("Save {files} unsaved file{plural} before closing?"), "Changes you do not save are lost.")
        .confirm_label("Save all")
        .cancel_label("Cancel")
        .secondary("Don't save", |s: &mut State| s.quit = Quit::Discarded)
        .open(true)
        .on_cancel(State::quit_cancel)
        .on_confirm(State::quit_save_all)
        .build(t, layer);
}

#[cfg(test)]
#[path = "quit_tests.rs"]
mod tests;
