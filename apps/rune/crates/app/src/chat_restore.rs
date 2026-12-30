//! Restored chat tabs (`useChatRehydrate`, `useIdleStopAutoResume`). Only a chat tab the view
//! draws reopens from history; a hidden one waits until it shows, so no agent starts for it in
//! the background. A restore that fails or stalls says so with Retry, a tab whose chat has no
//! history offers Close tab, and a chat the idle reaper stopped keeps its composer and resumes
//! on the first keystroke or send.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::acp::types::SessionStatus;
use model::acp::{Effect, Event, OpenHistoryOptions, OpenHistoryRequest};
use model::workspace::{PaneNode, Tab};
use rune::{El, col, text};
use theme::Tokens;
use ui::type_::{TEXT_SM, TEXT_TOUCH, TEXT_XS};

use crate::State;

/// `REHYDRATE_WATCHDOG_MS`: a restore with no session after this long shows Retry.
pub const RESTORE_WATCHDOG_S: f64 = 30.0;
/// The open settled without installing the chat.
pub const NOT_FINISHED: &str = "The chat did not finish opening.";
/// The watchdog ran out.
pub const TOO_LONG: &str = "Restoring this chat is taking longer than expected.";
/// The toast of a press whose open of a stopped chat failed (`useChatCardActions`).
pub const OPEN_FAILED: &str = "Could not open that chat. Try again.";
/// `CRASH_RESUME_FAILED_QUEUED_TOAST`.
pub const CRASH_RESUME_FAILED_QUEUED: &str = "Could not reopen this chat. Your message is still queued and goes out once the chat reopens.";
/// `AUTO_RESUME_FAILED_QUEUED_TOAST`.
pub const AUTO_RESUME_FAILED_QUEUED: &str = "Could not resume this chat. Your message is still queued — use Resume chat.";

/// Restore and automatic-resume opens: "RS" in the high bytes, then a sequence.
const REQUEST_BASE: u64 = 0x5253_0000_0000;

pub(crate) fn is_request(request: u64) -> bool {
    (REQUEST_BASE..REQUEST_BASE + (1 << 32)).contains(&request)
}

/// Calls `f` with the session of each chat tab under `node`, pane by pane in tree order.
fn each_chat_tab(node: &PaneNode, f: &mut impl FnMut(&str)) {
    match node {
        PaneNode::Leaf(leaf) => {
            for tab in &leaf.tabs {
                if let Tab::AgentChat { session_id, .. } = tab {
                    f(session_id);
                }
            }
        }
        PaneNode::Split(split) => {
            for child in &split.children {
                each_chat_tab(child, f);
            }
        }
    }
}

/// Why a request was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Why {
    /// A restored tab showing.
    Restore(String),
    /// A stopped chat's first keystroke or send.
    AutoResume(String),
    /// A press that opens a stopped chat.
    Open,
    /// A turn that began in a stopped chat on the host.
    HostTurn,
}

#[derive(Default)]
pub struct ChatRestore {
    seq: u64,
    opens: BTreeMap<u64, Why>,
    /// Per chat, when its restore began on the frame clock, until the chat installs.
    started: BTreeMap<String, f64>,
    /// Per chat, why its restore failed (`rehydrateError`), until Retry.
    errors: BTreeMap<String, String>,
    /// The chats open in any tree at the last sync, parked projects' included, so a closed
    /// tab is told apart from one a project switch hid.
    open: BTreeSet<String>,
    /// The sessions `open` was collected from, in tree order: while the tabs walk the same,
    /// `open` holds and the sync is skipped.
    walked: Vec<String>,
    /// The chats that closed while Crew kept them, until its page is another one.
    kept_for_crew: BTreeSet<String>,
    /// Resumable stopped chats whose draft was empty at the last render (`draftEmptyRef`):
    /// the first user edit or paste into one starts its resume.
    empty_drafts: RefCell<BTreeSet<String>>,
}

impl ChatRestore {
    /// Nobody waits for the opens in flight any more.
    pub(crate) fn forget_opens(&mut self) {
        self.opens.clear();
        self.started.clear();
    }

    /// The composer's render: whether the chat's draft is empty while its stop is resumable.
    pub(crate) fn note_draft(&self, session_id: &str, empty: bool) {
        let mut drafts = self.empty_drafts.borrow_mut();
        if empty {
            drafts.insert(session_id.to_owned());
        } else {
            drafts.remove(session_id);
        }
    }

    /// Whether the chat's restore is waiting for its session (the watchdog runs).
    #[must_use]
    pub fn restoring(&self, session_id: &str) -> bool {
        self.started.contains_key(session_id)
    }

    /// The restore failure the chat's tab shows instead of "Loading chat…".
    #[must_use]
    pub fn error(&self, session_id: &str) -> Option<&str> {
        self.errors.get(session_id).map(String::as_str)
    }
}

impl State {
    fn open_request(&mut self, why: Why) -> u64 {
        let restore = &mut self.session.chat.restore;
        restore.seq += 1;
        let request = REQUEST_BASE + restore.seq;
        restore.opens.insert(request, why);
        request
    }

    /// The open chat tabs' sessions, the quick chat view's chat among them.
    pub(crate) fn open_chat_tabs(&self) -> Vec<String> {
        let mut tabs = Vec::new();
        self.each_open_chat(false, &mut |session: &str| tabs.push(session.to_owned()));
        tabs
    }

    /// Calls `f` with each open chat tab's session in tree order: the tree on screen, every
    /// parked project's tree when `parked`, then the quick chat view's chat, the thread
    /// window's, and the chat the Crew shell is drawing.
    fn each_open_chat(&self, parked: bool, f: &mut impl FnMut(&str)) {
        each_chat_tab(self.session.workspace.root(), f);
        if parked {
            for tree in self.session.workspace.store.parked_trees.values() {
                each_chat_tab(&tree.root, f);
            }
        }
        if let Some(crate::new_chat::QuickView::Chat(session)) = &self.new_chat.quick {
            f(session);
        }
        if let Some(session) = self.thread_window_session() {
            f(&session);
        }
        if let Some(session) = self.crew_chat_session() {
            f(&session);
        }
        if let Some(session) = self.work_chat() {
            f(session);
        }
    }

    /// Whether [`Self::each_open_chat`] visits exactly `sessions`, in order, so a poll can tell
    /// the open chats did not move without collecting them.
    pub(crate) fn open_chats_are(&self, parked: bool, sessions: &[String]) -> bool {
        let mut at = 0;
        let mut same = true;
        self.each_open_chat(parked, &mut |session: &str| {
            same &= sessions.get(at).is_some_and(|s| s == session);
            at += 1;
        });
        same && at == sessions.len()
    }

    /// `useChatRehydrate`'s effect for each open chat tab the last view build drew
    /// (`ChatUi::drawn`): a tab the workspace marks active but something covers (the quick
    /// chat view, an SSH workspace) is not drawn, so it starts no agent (`isVisible`). A drawn
    /// tab whose chat is missing or errored reopens from history, once per attempt; a chat
    /// that lands `active` resets the attempt, so a later crash reopens it again.
    pub(crate) fn restore_shown_chats(&mut self, tabs: &[String]) {
        for session in tabs {
            if !self.session.chat.drawn.borrow().contains(session) || self.session.chat.restore.errors.contains_key(session) {
                continue;
            }
            match self.session.chat.acp.sessions.get(session).map(|x| &x.status) {
                Some(SessionStatus::Error) if self.session.chat.acp.is_failed_launch(session) => continue,
                Some(SessionStatus::Error) | None => {}
                Some(status) => {
                    // Only a landed `active` resets: a mid-open `closed` must not re-fire.
                    if *status == SessionStatus::Active {
                        self.session.chat.requested.remove(session);
                    }
                    continue;
                }
            }
            if !self.session.chat.requested.contains(session) {
                self.restore_chat(session);
            }
        }
    }

    /// Every open chat tab's session: the tree on screen, every parked project's tree (it
    /// stays mounted, `useMountedProjectIds`) and the quick chat view.
    pub(crate) fn chats_open_anywhere(&self) -> BTreeSet<String> {
        let mut open = BTreeSet::new();
        self.each_open_chat(true, &mut |session: &str| {
            open.insert(session.to_owned());
        });
        open
    }

    /// Closed chat tabs drop their restore (the panel unmounts): no watchdog fires for them,
    /// a pending open no longer settles into a failure, and a reopened tab starts afresh. A
    /// tab a project switch parked stays open and keeps its restore. The model's open itself
    /// runs on, as React's store open does after the panel's `cancelled` flag is set.
    pub(crate) fn forget_closed_restores(&mut self) {
        self.free_chats_crew_left();
        if self.open_chats_are(true, &self.session.chat.restore.walked) {
            return;
        }
        let mut walked = Vec::new();
        self.each_open_chat(true, &mut |session: &str| walked.push(session.to_owned()));
        let open: BTreeSet<String> = walked.iter().cloned().collect();
        self.session.chat.restore.walked = walked;
        self.session.chat.acp.book.chat_tabs_anywhere = open.clone();
        let before = std::mem::replace(&mut self.session.chat.restore.open, open);
        let closed: Vec<String> = before.difference(&self.session.chat.restore.open).cloned().collect();
        for session in &closed {
            let host = crate::composer::Host::Chat(session.clone());
            self.invalidate_pending_attach_reads(&host);
            self.composer_unmount_seeded(&host);
            let restore = &mut self.session.chat.restore;
            let pending = restore.opens.len();
            restore.opens.retain(|_, why| !matches!(why, Why::Restore(id) if id == session));
            let had = restore.started.remove(session).is_some()
                | restore.errors.remove(session).is_some()
                | (restore.opens.len() != pending);
            if had {
                log::debug!("[chat] a chat tab closed; dropping its restore");
            }
            self.session.chat.requested.remove(session);
            if self.crew_keeps_chat(session) {
                self.session.chat.restore.kept_for_crew.insert(session.clone());
            } else if self.workspace_settled() {
                // A tree still loading is a placeholder: its tabs can come back.
                self.acp_step(Event::ChatTabsClosed(session.clone()));
            }
        }
    }

    /// Frees the closed chats Crew kept, once it does not come back to them any more.
    fn free_chats_crew_left(&mut self) {
        if self.session.chat.restore.kept_for_crew.is_empty() || !self.workspace_settled() {
            return;
        }
        let kept = std::mem::take(&mut self.session.chat.restore.kept_for_crew);
        let (kept, left): (BTreeSet<String>, BTreeSet<String>) = kept.into_iter().partition(|chat| self.crew_keeps_chat(chat));
        self.session.chat.restore.kept_for_crew = kept;
        if left.is_empty() {
            return;
        }
        let open = self.chats_open_anywhere();
        for session in left.difference(&open) {
            self.acp_step(Event::ChatTabsClosed(session.clone()));
        }
    }

    /// Opens a shown chat tab's session from its history through the model.
    pub(crate) fn restore_chat(&mut self, session_id: &str) {
        self.session.chat.requested.insert(session_id.to_owned());
        self.session.chat.restore.errors.remove(session_id);
        self.session.chat.restore.started.insert(session_id.to_owned(), self.now);
        log::info!("[chat] restore a chat tab");
        self.open_on_screen(session_id, Why::Restore(session_id.to_owned()));
    }

    /// The failed restore's Retry (`retryRehydrate`).
    pub(crate) fn retry_restore(&mut self, session_id: &str) {
        log::info!("[chat] retry a failed restore");
        self.restore_chat(session_id);
    }

    /// The unavailable chat's Close tab.
    pub(crate) fn close_unavailable_chat(&mut self, session_id: &str) {
        let tab = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .find(|tab| matches!(tab, Tab::AgentChat { session_id: id, .. } if id == session_id))
            .map(|tab| tab.id().to_owned());
        if let Some(tab) = tab {
            log::info!("[chat] close an unavailable chat's tab");
            self.session.workspace.close(&tab);
        } else if self.quick_chat_tab().is_some_and(|tab| matches!(tab, Tab::AgentChat { session_id: id, .. } if id == session_id)) {
            self.leave_quick_view("unavailable-chat.close");
        }
        self.session.chat.restore.errors.remove(session_id);
        self.session.chat.restore.started.remove(session_id);
    }

    /// Runs a restore or automatic-resume answer.
    pub(crate) fn run_restore_effect(&mut self, effect: Effect) {
        let (request, rejected) = match effect {
            Effect::ActionResolved { request, .. } => (request, None),
            Effect::ActionRejected { request: Some(request), message } => (request, Some(message)),
            _ => return,
        };
        match self.session.chat.restore.opens.remove(&request) {
            Some(Why::Restore(session_id)) => self.restore_settled(session_id, rejected),
            Some(Why::AutoResume(session_id)) => self.auto_resume_settled(&session_id, rejected),
            Some(Why::Open) => {
                if let Some(message) = rejected {
                    log::warn!("[chat] opening a stopped chat failed: {message}");
                    self.toasts.push(self.now, ui::overlay::ToastKind::Error, OPEN_FAILED, None);
                }
            }
            // Nobody here asked for it, so nobody is told.
            Some(Why::HostTurn) => {
                if let Some(message) = rejected {
                    log::warn!("[chat] a turn of a stopped chat cannot be followed: {message}");
                }
            }
            None => {}
        }
    }

    /// `useChatRehydrate`'s settle: an open that leaves no chat behind shows Retry.
    fn restore_settled(&mut self, session_id: String, rejected: Option<String>) {
        let installed = self.session.chat.acp.sessions.contains_key(&session_id);
        if installed || self.session.chat.acp.history_opening(&session_id) {
            return;
        }
        self.session.chat.restore.started.remove(&session_id);
        let why = match rejected {
            Some(message) => {
                log::warn!("[chat] restoring a chat tab failed");
                message
            }
            None => {
                log::warn!("[chat] a chat tab's restore settled without a session; showing Retry");
                NOT_FINISHED.to_owned()
            }
        };
        self.session.chat.restore.errors.insert(session_id, why);
    }

    /// The restore watchdog: a restore still without its chat after
    /// [`RESTORE_WATCHDOG_S`] shows Retry. Returns whether it fired and when it is next due.
    pub(crate) fn restore_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let restore = &mut self.session.chat.restore;
        let sessions = &self.session.chat.acp.sessions;
        restore.started.retain(|id, _| !sessions.contains_key(id));
        let due: Vec<String> =
            restore.started.iter().filter(|(_, at)| now - **at >= RESTORE_WATCHDOG_S).map(|(id, _)| id.clone()).collect();
        for session_id in &due {
            log::warn!("[chat] a chat tab's restore produced no session in {RESTORE_WATCHDOG_S} s; showing Retry");
            restore.started.remove(session_id);
            restore.errors.insert(session_id.clone(), TOO_LONG.to_owned());
        }
        let next = restore.started.values().map(|at| at + RESTORE_WATCHDOG_S).reduce(f64::min);
        (!due.is_empty(), next)
    }

    /// `isResumableStop`: the chat stopped cleanly (closed, in the history, not signed out,
    /// no failed resume) and its automatic resume has not failed. Its composer stays and the
    /// stopped dock hides.
    pub(crate) fn resumable_stop(&self, session_id: &str) -> bool {
        let acp = &self.session.chat.acp;
        let Some(session) = acp.sessions.get(session_id) else { return false };
        let error = session.last_error.as_ref().and_then(Option::as_deref);
        session.status == SessionStatus::Closed
            && self.session.chat.loaded.contains(session_id)
            && self.in_history(session_id) == Some(true)
            // A discovered chat reopens through its own path (`!hasDiscoveredReopenContext`).
            && !self.session.chats.get(session_id).is_some_and(|c| c.discovered)
            && !acp.launching_session_ids.contains_key(session_id)
            && error != Some(crate::chat_lifecycle::CODEX_SIGNED_OUT)
            && !model::acp::queries::is_resume_failure_error(error)
    }

    /// `isCrashed`: the chat's agent crashed or was retired, so a prompt cannot reach it. A
    /// failed launch has its own Retry, which relaunches it.
    fn crashed_stop(&self, session_id: &str) -> bool {
        let acp = &self.session.chat.acp;
        let Some(session) = acp.sessions.get(session_id) else { return false };
        session.status == SessionStatus::Error
            && acp.agent_status.get(&session.agent_id).and_then(serde_json::Value::as_str) == Some("error")
            && model::acp::launch_failed::launch_config_id(session).is_none()
            && self.session.chat.loaded.contains(session_id)
            && self.in_history(session_id) == Some(true)
            && !self.session.chats.get(session_id).is_some_and(|c| c.discovered)
            && !acp.launching_session_ids.contains_key(session_id)
    }

    /// `hasHistoryEntry`: whether the host's chat list holds the chat. Before that list has
    /// loaded, a row the app indexed itself counts, and absence proves nothing (`None`).
    pub(crate) fn in_history(&self, session_id: &str) -> Option<bool> {
        if self.session.chats.is_loaded {
            return Some(self.session.chats.get(session_id).is_some());
        }
        let indexed = self.session.chat.acp.session_index.iter().any(|e| e.get("id").and_then(serde_json::Value::as_str) == Some(session_id));
        indexed.then_some(true)
    }

    /// `useComposerDraftStart`: the first user edit that leaves text in an empty draft, or a
    /// paste into one, starts the stopped chat's resume. A seeded or restored draft never does.
    pub(crate) fn draft_started(&mut self, host: &crate::composer::Host, paste: bool) {
        let crate::composer::Host::Chat(session_id) = host else { return };
        if !self.session.chat.restore.empty_drafts.borrow().contains(session_id) {
            return;
        }
        if !paste && self.draft(host).is_none_or(|d| d.edit.text.is_empty()) {
            return;
        }
        self.session.chat.restore.empty_drafts.borrow_mut().remove(session_id);
        self.start_auto_resume(session_id);
    }

    /// The open a press on a stopped (closed or crashed) chat starts before its tab shows. A
    /// live or unloaded chat needs none: the tab's restore loads an unloaded one.
    pub(crate) fn open_stopped_chat(&mut self, session_id: &str) {
        let stopped = self.session.chat.acp.sessions.get(session_id).is_some_and(|s| matches!(s.status, SessionStatus::Closed | SessionStatus::Error));
        // A failed launch has nothing on the host to open; its banner offers Retry.
        if !stopped || self.session.chat.acp.is_failed_launch(session_id) {
            return;
        }
        log::info!("[chat] reopen a stopped chat on open");
        self.open_on_screen(session_id, Why::Open);
    }

    /// Opens a chat for whoever looks at it. One that is only to read needs no agent for that.
    fn open_on_screen(&mut self, session_id: &str, why: Why) {
        self.open_from_history(session_id, self.crew.only_to_read(session_id), why);
    }

    /// A turn began on the host in a chat that is stopped here. The chat goes on with the agent
    /// that runs it. It starts none, because the turn can be an old one that a new link replays.
    pub(crate) fn open_for_host_turn(&mut self, session_id: &str) {
        log::info!("[chat] the host began a turn in a stopped chat; opening it again");
        self.open_from_history(session_id, true, Why::HostTurn);
    }

    fn open_from_history(&mut self, session_id: &str, attach_only: bool, why: Why) {
        let request = self.open_request(why);
        let options = OpenHistoryOptions { attach_only, one_earlier: self.crew.is_own_talk(session_id), ..Default::default() };
        self.acp_step(Event::OpenHistorySession(OpenHistoryRequest(session_id.to_owned(), Some(options), request)));
    }

    /// `startAutoResume`: the first keystroke or a send into a resumable stopped chat reopens
    /// it; a send meanwhile queues until the agent is back. One attempt per stop: while it
    /// runs a second start joins it, and once it fails the recorded resume error ends the
    /// resumable stop. A crashed chat keeps its error notice, so only a send resumes it (#3570):
    /// its draft is never noted as one that resumes on a keystroke.
    pub(crate) fn start_auto_resume(&mut self, session_id: &str) {
        let pending = self.session.chat.restore.opens.values().any(|why| matches!(why, Why::AutoResume(id) if id == session_id));
        if pending || !(self.resumable_stop(session_id) || self.crashed_stop(session_id)) {
            return;
        }
        // An open already in flight (a rail click) takes this request as one more waiter, so
        // its end settles the automatic resume too and nothing is read twice.
        log::info!("[chat] resume a stopped chat on user input");
        self.open_from_history(session_id, false, Why::AutoResume(session_id.to_owned()));
    }

    /// The automatic resume's open ended: a chat still stopped records why, so the stopped
    /// dock and its Resume chat come back; a message left queued says so.
    fn auto_resume_settled(&mut self, session_id: &str, rejected: Option<String>) {
        let Some(session) = self.session.chat.acp.sessions.get(session_id) else { return };
        if session.status == SessionStatus::Error {
            // A crashed chat keeps its error notice; its next send tries again.
            let queued = self.session.chat.acp.prompt_queues.get(session_id).map_or(0, Vec::len);
            log::warn!("[chat] reopening a crashed chat failed; {queued} queued");
            if queued > 0 {
                self.toasts.push(self.now, ui::overlay::ToastKind::Error, CRASH_RESUME_FAILED_QUEUED, None);
            }
            return;
        }
        if session.status != SessionStatus::Closed {
            return;
        }
        let recorded = model::acp::queries::is_resume_failure_error(session.last_error.as_ref().and_then(Option::as_deref));
        let queued = self.session.chat.acp.prompt_queues.get(session_id).map_or(0, Vec::len);
        log::warn!(
            "[chat] automatic resume of a stopped chat did not reconnect ({}; {queued} queued); manual Resume chat offered",
            if rejected.is_some() || recorded { "resume error" } else { "no live agent" }
        );
        if !recorded {
            let reason = crate::chat_lifecycle::RESUME_FAILED_REASON.to_owned();
            self.acp_step(Event::MarkResumeFailed(session_id.to_owned(), reason));
        }
        if queued > 0 {
            self.toasts.push(self.now, ui::overlay::ToastKind::Error, AUTO_RESUME_FAILED_QUEUED, None);
        }
    }
}

/// The tab body of a chat not loaded yet: "Loading chat…", or once its restore failed "Failed
/// to restore chat." with Retry, or "This chat is unavailable." with Close tab when the history
/// has no such chat.
pub(crate) fn unloaded_body(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> El {
    if let Some(body) = crate::crew::instead_of_chat(s, t, session_id, phone) {
        return body;
    }
    let c = &t.colors;
    let Some(error) = s.session.chat.restore.error(session_id) else {
        return col().key(format!("chat-loading-{session_id}")).w_full().grow(1.0).min_h(0.0).center().child(
            text("Loading chat…").font(TEXT_SM).color(c.muted_foreground),
        );
    };
    // Unavailable only once the host's loaded list lacks the chat; before that, Retry.
    // A teammate's chat for a group is in no list at all.
    let indexed = s.in_history(session_id) != Some(false) || s.crew.only_to_read(session_id);
    let (title, detail, action, key) = if indexed {
        ("Failed to restore chat.", error.to_owned(), "Retry", "retry")
    } else {
        (
            "This chat is unavailable.",
            "The session no longer exists. Close this tab, or open another chat from history.".to_owned(),
            "Close tab",
            "close",
        )
    };
    // `text-sm` title, `text-xs` detail; the phone's 15 px floor and 44 px target.
    let (font, small) = if phone { (TEXT_TOUCH, TEXT_TOUCH) } else { (TEXT_SM, TEXT_XS) };
    let size = if phone { ui::base::ButtonSize::Touch } else { ui::base::ButtonSize::Sm };
    let id = session_id.to_owned();
    let button = ui::base::Button::new(action)
        .variant(ui::base::ButtonVariant::Outline)
        .size(size)
        .build(t)
        .key(format!("chat-restore-{key}-{session_id}"))
        .on_press(move |s: &mut State| {
            if indexed {
                s.retry_restore(&id);
            } else {
                s.close_unavailable_chat(&id);
            }
        });
    col()
        .key(format!("chat-restore-failed-{session_id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(12.0)
        .child(
            col()
                .max_w(448.0)
                .px(24.0)
                .gap(4.0)
                .items_center()
                .child(text(title).font(font).color(c.foreground))
                .child(text(detail).font(small).color(c.muted_foreground).wrap()),
        )
        .child(button)
}
