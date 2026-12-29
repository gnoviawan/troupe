//! Where an aborted cross-computer launch's prompt goes (`restorePromptOnAbort` and
//! `expiredLaunchMessage` in `use-troupe-connect-boot.ts`). Split from
//! `settings_troupe_connect_launch`.
//!
//! The prompt is never dropped. A switch that fails before the destination takes the launch
//! puts the source composer back as it was (text and attachments), on the computer it is on, and
//! so does one that never came up while that computer is parked, or whose destination is removed
//! before the chat starts. A launch that ends without a chat goes back to its launcher, else the
//! quick chat launcher, with its attachments; when both already hold something of their own, the
//! abort toast shows the text and stays until closed, with React's Copy prompt action (the copy
//! lands on the next tick, which has the clipboard).

use ui::composer::{Attachment, field};

use crate::State;
use crate::composer::Host;
use crate::new_chat::QUICK;
use crate::settings_troupe_connect::{CrossHostLaunchIntent, SourceDraft};

const LAUNCH_EXPIRED: &str = "The chat launch timed out and was not started.";

/// React's `COPY_HINT`: the toast carries the Copy prompt action.
pub(crate) const COPY_HINT: &str = "Your prompt could not be saved; use Copy prompt to keep it.";
const CONTEXT_LOST: &str = "Its attached context could not be kept; add it again.";
const COPY_PROMPT: &str = "Copy prompt";

/// What an aborted launch put back (React's `KeptLaunch`): its text, its attachments
/// (`context`), and the text for the toast's Copy prompt action when no launcher took it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeptPrompt {
    pub text: bool,
    pub context: bool,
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

/// The prompt carried context besides its text (`intent.contextBlocks`): a block that is not
/// text.
fn send_had_context(send: &ui::composer::Send) -> bool {
    match send {
        ui::composer::Send::Text { .. } => false,
        ui::composer::Send::Blocks { wire, display } => display
            .as_deref()
            .unwrap_or(wire)
            .iter()
            .any(|b| b["type"] != "text"),
    }
}

/// Whether `intent`'s prompt carries context besides its text.
pub(crate) fn intent_had_context(intent: &CrossHostLaunchIntent) -> bool {
    send_had_context(&intent.send) || intent.source.as_ref().is_some_and(|s| !s.attachments.is_empty())
}

/// What the user has to copy or add again. None when nothing was lost.
fn lost_message(kept: &KeptPrompt, had_context: bool) -> Option<String> {
    let context_lost = had_context && !kept.context;
    match (kept.recovery.is_some(), context_lost) {
        (true, true) => Some(format!("{COPY_HINT} {CONTEXT_LOST}")),
        (true, false) => Some(COPY_HINT.to_owned()),
        (false, true) => Some(CONTEXT_LOST.to_owned()),
        (false, false) => None,
    }
}

/// React's `expiredLaunchMessage`: toast copy saying only what was really kept.
pub(crate) fn expired_launch_message(kept: &KeptPrompt, had_context: bool) -> String {
    let base = LAUNCH_EXPIRED;
    let context_lost = had_context && !kept.context;
    if kept.text && context_lost {
        return format!("{base} Your prompt was kept, but its attached context was not; add it again.");
    }
    if kept.text {
        return format!("{base} Your prompt was kept.");
    }
    if let Some(lost) = lost_message(kept, had_context) {
        return format!("{base} {lost}");
    }
    if kept.context {
        return format!("{base} Its attached context was kept.");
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

    fn composer_holds_something(&self, host: &Host) -> bool {
        self.draft(host).is_some_and(|d| {
            !field::doc_of(&d.edit).is_blank() || !d.edit.text.is_empty() || !d.attachments.is_empty()
        })
    }

    /// Put `text` and `attachments` into `host`'s empty composer. False when it holds
    /// something of its own.
    fn troupe_connect_restore_into(&mut self, host: &Host, text: &str, attachments: &[Attachment]) -> bool {
        if self.composer_holds_something(host) {
            return false;
        }
        if !text.is_empty() && !self.restore_saved_text(host, text) {
            return false;
        }
        if !attachments.is_empty() {
            self.draft_mut(host).attachments = attachments.to_vec();
            self.composer_changed(host);
        }
        true
    }

    /// `restorePromptOnAbort`: a cross-computer launch that opened nothing puts its prompt and
    /// attachments back in a launcher on this computer, `project`'s or else the quick chat's.
    /// The display tokens carry its mention pills too. When those launchers already hold
    /// something of their own, the text is handed back as `recovery` for the toast's Copy
    /// prompt action.
    pub(crate) fn troupe_connect_restore_intent_prompt(
        &mut self,
        send: &ui::composer::Send,
        project: Option<String>,
        attachments: Vec<Attachment>,
    ) -> KeptPrompt {
        let text = send_display_text(send);
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return KeptPrompt::default();
        }
        let kept = KeptPrompt {
            text: !text.is_empty(),
            context: !attachments.is_empty(),
            recovery: None,
        };
        if let Some(project) = project.as_deref() {
            self.open_new_chat(Some(project), None, "connect-launch-restore");
            if self.troupe_connect_restore_into(&Host::Launcher(project.to_owned()), text, &attachments) {
                log::info!("[troupe-connect] restored the prompt of a cross-computer launch that did not start");
                return kept;
            }
            log::info!("[troupe-connect] the launch's launcher is in use; trying the quick chat launcher");
        }
        self.open_new_quick_chat("connect-launch-restore");
        if self.troupe_connect_restore_into(&Host::Launcher(QUICK.to_owned()), text, &attachments) {
            log::info!("[troupe-connect] restored a cross-computer launch prompt in the quick chat launcher");
            return kept;
        }
        log::warn!("[troupe-connect] every launcher is in use; the launch prompt stays in its toast");
        KeptPrompt {
            text: false,
            context: false,
            recovery: (!text.is_empty()).then(|| text.to_owned()),
        }
    }

    /// A Send whose computer switch failed before the destination took the launch: the source
    /// composer gets its text and attachments back. If that composer holds something new, the
    /// prompt goes to a launcher (or its toast) instead.
    pub(crate) fn troupe_connect_abort_switch(&mut self, why: &str) {
        let Some(intent) = self.troupe_connect.cross_host_intent.take() else {
            return;
        };
        log::warn!("[troupe-connect] cross-computer switch ended before the launch: {why}");
        self.troupe_connect_return_send(&intent);
    }

    /// Puts back a Send that never started, and says what found no composer.
    pub(crate) fn troupe_connect_return_send(&mut self, intent: &CrossHostLaunchIntent) {
        let kept = self.troupe_connect_put_back(intent);
        if let Some(lost) = lost_message(&kept, intent_had_context(intent)) {
            self.troupe_connect_abort_toast(&lost, &kept, true);
        }
    }

    /// Puts a Send that never started back in the composer it left, else in a launcher beside it:
    /// on the parked computer it left, or here.
    pub(crate) fn troupe_connect_put_back(&mut self, intent: &CrossHostLaunchIntent) -> KeptPrompt {
        let parked = intent.source.as_ref().and_then(|s| self.fleet.parked.remove_entry(&s.computer));
        if let Some((computer, mut left)) = parked {
            self.trade_window(&mut left);
            let kept = left.troupe_connect_put_back(intent);
            self.trade_window(&mut left);
            self.fleet.parked.insert(computer, left);
            return kept;
        }
        if let Some(source) = &intent.source
            && source.computer == self.host_switcher.active_host_id
            && self.troupe_connect_restore_source(source)
        {
            return KeptPrompt {
                text: !source.edit.text.is_empty(),
                context: !source.attachments.is_empty(),
                recovery: None,
            };
        }
        let project = self.troupe_connect_intent_restore_project(intent.repo.is_some());
        let attachments = intent.source.as_ref().map(|s| s.attachments.clone()).unwrap_or_default();
        self.troupe_connect_restore_intent_prompt(&intent.send, project, attachments)
    }

    /// False when the composer it left holds something of its own, or its chat or project is gone.
    fn troupe_connect_restore_source(&mut self, source: &SourceDraft) -> bool {
        let there = match &source.host {
            Host::Chat(id) => self.session.chats.get(id).is_some(),
            Host::Launcher(id) => id == QUICK || self.session.projects.store.projects.iter().any(|p| p.id == *id),
            Host::Group(_) | Host::Today => false,
        };
        if !there || self.composer_holds_something(&source.host) {
            return false;
        }
        let draft = self.draft_mut(&source.host);
        draft.edit = source.edit.clone();
        draft.attachments = source.attachments.clone();
        self.composer_changed(&source.host);
        log::info!("[troupe-connect] put a cross-computer Send back in its composer");
        true
    }

    /// A launch an intent started was cancelled (another computer opened): its prompt and
    /// attachments go to the quick chat launcher, which survives the switch. When that launcher
    /// is in use, a toast keeps the text and says that the attachments are lost.
    pub(crate) fn troupe_connect_keep_cancelled_handoff(
        &mut self,
        send: &ui::composer::Send,
        attachments: Vec<Attachment>,
    ) {
        let text = send_display_text(send);
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return;
        }
        if self.troupe_connect_restore_into(&Host::Launcher(QUICK.to_owned()), text, &attachments) {
            log::info!("[troupe-connect] kept a cancelled cross-computer launch in the quick chat launcher");
            return;
        }
        let kept = KeptPrompt {
            recovery: (!text.is_empty()).then(|| text.to_owned()),
            ..KeptPrompt::default()
        };
        if let Some(lost) = lost_message(&kept, send_had_context(send) || !attachments.is_empty()) {
            self.troupe_connect_abort_toast(&lost, &kept, true);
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

    /// Forgets that a cross-computer intent started the current launch: the launch ends or its
    /// chat opens. Whether its repository still has no project, and the intent. None for any
    /// other launch.
    pub(crate) fn troupe_connect_take_intent_launch(&mut self) -> Option<(bool, CrossHostLaunchIntent)> {
        let (seq, intent) = self.troupe_connect.intent_launch.take()?;
        let repo_pending = std::mem::take(&mut self.troupe_connect.intent_launch_repo_pending);
        (seq == self.session.composer.launch_seq).then_some((repo_pending, intent))
    }

    /// The prompt and attachments of the current launch when a cross-computer intent started
    /// it, with the project it goes back to: if the launch ends without a chat, they go back
    /// to a launcher here.
    pub(crate) fn troupe_connect_take_intent_launch_send(
        &mut self,
    ) -> Option<(ui::composer::Send, Option<String>, Vec<Attachment>)> {
        let (repo_pending, intent) = self.troupe_connect_take_intent_launch()?;
        let launch = self.session.composer.launching.as_ref()?;
        let project = if repo_pending {
            None
        } else if launch.project_id.is_empty() {
            self.troupe_connect_intent_restore_project(false)
        } else {
            Some(launch.project_id.clone())
        };
        let attachments = intent.source.map(|s| s.attachments).unwrap_or_default();
        Some((launch.send.clone(), project, attachments))
    }
}
