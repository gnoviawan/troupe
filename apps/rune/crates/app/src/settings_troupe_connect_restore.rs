//! Where an aborted cross-computer launch's prompt goes (`restorePromptOnAbort` and
//! `expiredLaunchMessage` in `use-troupe-connect-boot.ts`). Split from
//! `settings_troupe_connect_launch`.
//!
//! The prompt is never dropped: it goes back to the launch's launcher, else the quick chat
//! launcher, and when both already hold text of their own the abort toast shows it and stays
//! until closed, with React's Copy prompt action (the copy lands on the next tick, which has
//! the clipboard).

use crate::State;
use crate::new_chat::QUICK;

const LAUNCH_EXPIRED: &str = "The chat launch timed out and was not started.";

/// React's `COPY_HINT`: the toast carries the Copy prompt action.
pub(crate) const COPY_HINT: &str = "Your prompt could not be saved; use Copy prompt to keep it.";
const COPY_PROMPT: &str = "Copy prompt";

/// What an aborted launch put back (React's `KeptLaunch`). A launcher keeps only text, so
/// attached context (images, files sent as blocks) is never kept here; `recovery` is set when
/// the text found no launcher.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeptPrompt {
    pub text: bool,
    pub recovery: Option<String>,
}

/// The text a launch's prompt showed (`displayPromptText ?? promptText`).
pub(crate) fn send_display_text(send: &ui::composer::Send) -> String {
    match send {
        ui::composer::Send::Text { text } => text.clone(),
        ui::composer::Send::Blocks { wire, display } => {
            ui::composer::send::display_token_text(display.as_deref().unwrap_or(wire))
        }
    }
}

/// The prompt carried context a launcher cannot hold (`intent.contextBlocks`): a block that
/// is not text.
pub(crate) fn send_had_context(send: &ui::composer::Send) -> bool {
    match send {
        ui::composer::Send::Text { .. } => false,
        ui::composer::Send::Blocks { wire, display } => display
            .as_deref()
            .unwrap_or(wire)
            .iter()
            .any(|b| b["type"] != "text"),
    }
}

/// React's `expiredLaunchMessage`: toast copy saying only what was really kept.
pub(crate) fn expired_launch_message(kept: &KeptPrompt, had_context: bool) -> String {
    let base = LAUNCH_EXPIRED;
    if kept.text && had_context {
        return format!("{base} Your prompt was kept, but its attached context was not; add it again.");
    }
    if kept.text {
        return format!("{base} Your prompt was kept.");
    }
    if kept.recovery.is_some() {
        return if had_context {
            format!("{base} {COPY_HINT} Its attached context could not be kept; add it again.")
        } else {
            format!("{base} {COPY_HINT}")
        };
    }
    if had_context {
        return format!("{base} Its attached context could not be kept; add it again.");
    }
    base.to_owned()
}

impl State {
    /// Where an aborted cross-computer launch's prompt goes back: the project it launched in,
    /// or, for a repository whose project never resolved, no project (the quick chat
    /// launcher), never the unrelated fallback project.
    pub(crate) fn troupe_connect_intent_restore_project(&self, repo_targeted: bool) -> Option<String> {
        if repo_targeted {
            return None;
        }
        self.resolve_launch_project().map(|(id, _)| id)
    }

    /// `restorePromptOnAbort`: a cross-computer launch that opened nothing puts its prompt back
    /// in a launcher on this computer, `project`'s or else the quick chat's. The display tokens
    /// carry its mention pills too. When those launchers already hold text of their own, the
    /// prompt is handed back as `recovery` for the toast's Copy prompt action.
    pub(crate) fn troupe_connect_restore_intent_prompt(
        &mut self,
        send: &ui::composer::Send,
        project: Option<String>,
    ) -> KeptPrompt {
        let text = send_display_text(send);
        let text = text.trim();
        if text.is_empty() {
            return KeptPrompt::default();
        }
        if let Some(project) = project.as_deref() {
            self.open_new_chat(Some(project), None, "connect-launch-restore");
            if self.restore_saved_text(&crate::composer::Host::Launcher(project.to_owned()), text) {
                log::info!("[troupe-connect] restored the prompt of a cross-computer launch that did not start");
                return KeptPrompt { text: true, recovery: None };
            }
            log::info!("[troupe-connect] the launch's launcher has text; trying the quick chat launcher");
        }
        self.open_new_quick_chat("connect-launch-restore");
        if self.restore_saved_text(&crate::composer::Host::Launcher(QUICK.to_owned()), text) {
            log::info!("[troupe-connect] restored a cross-computer launch prompt in the quick chat launcher");
            return KeptPrompt { text: true, recovery: None };
        }
        log::warn!("[troupe-connect] every launcher has text; the launch prompt stays in its toast");
        KeptPrompt {
            text: false,
            recovery: Some(text.to_owned()),
        }
    }

    /// An abort toast (React's `abortToast`). An unsaved prompt is shown in it, and the toast
    /// stays until closed with a Copy prompt action. `hinted` when `message` already ends with
    /// [`COPY_HINT`].
    pub(crate) fn troupe_connect_abort_toast(&mut self, message: &str, kept: &KeptPrompt, hinted: bool) {
        let Some(text) = kept.recovery.clone() else {
            self.toast_error(message, "");
            return;
        };
        let title = if hinted { message.to_owned() } else { format!("{message} {COPY_HINT}") };
        let id = self.toasts.push(self.now, ui::overlay::ToastKind::Error, title, Some(&text));
        self.toasts.action(id, COPY_PROMPT);
        self.toasts.stick(id);
        self.troupe_connect.recovery_toasts.insert(id, text);
    }

    /// The Copy prompt action of an abort toast: the prompt goes to the clipboard on the next
    /// tick (`troupe_connect_tick` holds the clipboard).
    pub(crate) fn run_copy_prompt_toast(&mut self, toast: u64) {
        let Some(text) = self.troupe_connect.recovery_toasts.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        self.troupe_connect.pending_copy = Some(text);
        self.toasts.push(self.now, ui::overlay::ToastKind::Success, "Prompt copied", None);
    }

    /// The prompt of the current launch when a cross-computer intent started it, with the
    /// project it goes back to: if the launch ends without a chat, it goes back to a launcher
    /// here.
    pub(crate) fn troupe_connect_take_intent_launch_send(
        &mut self,
    ) -> Option<(ui::composer::Send, Option<String>)> {
        let seq = self.troupe_connect.intent_launch_seq.take()?;
        let repo_pending = std::mem::take(&mut self.troupe_connect.intent_launch_repo_pending);
        if seq != self.composer.launch_seq {
            return None;
        }
        let launch = self.composer.launching.as_ref()?;
        let project = if repo_pending {
            None
        } else if launch.project_id.is_empty() {
            self.troupe_connect_intent_restore_project(false)
        } else {
            Some(launch.project_id.clone())
        };
        Some((launch.send.clone(), project))
    }
}
