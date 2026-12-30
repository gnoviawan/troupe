//! System notifications, wired: each poll reads the chats into `model::notify::chat`'s
//! snapshot, terminal output and exits feed `model::notify::terminal`, and each notice goes to
//! the shell's notifier (the desktop's notify service, set with [`set_notifier`]) or, in the
//! browser, to the Notification API. A click brings the window forward and opens the chat or
//! terminal it names. Port of `useAgentChatNotification`, `useTerminalIdleNotification`,
//! `useTerminalExitNotification` and `sendDesktopNotification`'s web half.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use model::notify::chat::{self, ChatNotifier};
use model::notify::terminal::{self as term_notify, IdleTracker};
use model::notify::{Notice, Target};
use model::workspace::Tab;
use serde_json::Value;

use crate::State;
use crate::crew::first_run::{Path, Step};
use crate::new_chat::QuickView;

/// Posts one notice for the shell. A click comes back through [`State::notification_clicked`]
/// with the notice's [`Target::encode`].
pub type Notifier = fn(&Notice);

static NOTIFIER: OnceLock<Notifier> = OnceLock::new();

/// Sets the shell's notifier; call before the app runs. Without one the browser build uses
/// the Notification API and a native build only logs.
pub fn set_notifier(notifier: Notifier) {
    let _ = NOTIFIER.set(notifier);
}

/// Whether the system lets this app show notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Allowed,
    /// The user was never asked; asking shows the system's prompt.
    NotAsked,
    Denied,
    /// Nothing here can show one.
    Unavailable,
}

/// One read of the system's [`Permission`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionRead {
    /// Counts up over the app's life, so a slow answer cannot replace a newer one.
    pub number: u64,
    /// Asks the user, where the system has a prompt.
    pub ask: bool,
}

/// Reads the system's [`Permission`]. The answer comes back with its read through
/// [`State::notification_permission`].
pub type PermissionReader = fn(PermissionRead);

static PERMISSION: OnceLock<PermissionReader> = OnceLock::new();

/// The last [`PermissionRead`]'s number. Reload and a host switch put another [`State`] on
/// screen, which then hears the answers to reads the one before it sent.
static PERMISSION_READ: AtomicU64 = AtomicU64::new(0);

/// Sets the shell's permission reader; call before the app runs. Without one the permission
/// stays unknown.
pub fn set_permission_reader(reader: PermissionReader) {
    let _ = PERMISSION.set(reader);
}

const NEEDS_YOU: &str = "notifyOnAgentChatNeedsYou";

pub struct NotifyUi {
    chat: ChatNotifier,
    idle: IdleTracker,
    /// Whether the window has focus (`document.hasFocus()`), from Rune's focus hook. True until
    /// it says otherwise, so a missed first event cannot ping for the chat on screen.
    pub(crate) focused: bool,
    /// Whether the window is on screen, as the last poll saw it.
    pub(crate) visible: bool,
    /// A terminal a click asked for, shown once its project's workspace is: (project, terminal).
    pub(crate) pending_terminal: Option<(String, String)>,
    /// Clicks the browser's notifications reported, waiting for the next poll.
    pub(crate) clicks: Rc<RefCell<VecDeque<String>>>,
    /// Waiting requests the approvals ledger pinged for (`crew::notices`): the chat notifier
    /// stays quiet about them when their chat loads.
    pub(crate) ledger_pinged: BTreeSet<String>,
    /// Notices of the crew that wait for what they say (`crew::notices`), each until when at most.
    pub(crate) crew_waits: Vec<(chat::Event, f64)>,
    /// The shell's last answer about the system permission; none before it answers.
    pub(crate) permission: Option<Permission>,
    /// Reads up to this one are answered or out of date.
    permission_heard: u64,
    /// Permission reads the shell was sent.
    #[cfg(test)]
    pub(crate) permission_reads: Vec<PermissionRead>,
    /// Every notice posted, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<Notice>,
}

impl Default for NotifyUi {
    fn default() -> Self {
        NotifyUi {
            chat: ChatNotifier::default(),
            idle: IdleTracker::default(),
            focused: true,
            visible: true,
            pending_terminal: None,
            clicks: Rc::default(),
            ledger_pinged: BTreeSet::new(),
            crew_waits: Vec::new(),
            permission: None,
            permission_heard: 0,
            #[cfg(test)]
            permission_reads: Vec::new(),
            #[cfg(test)]
            sent: Vec::new(),
        }
    }
}

impl NotifyUi {
    /// The system answers for the whole window, whichever computer it shows.
    pub(crate) fn trade_permission(&mut self, other: &mut NotifyUi) {
        std::mem::swap(&mut self.permission, &mut other.permission);
        std::mem::swap(&mut self.permission_heard, &mut other.permission_heard);
    }
}

/// Rune's focus hook.
pub(crate) fn on_focus(s: &mut State, focused: bool, _: &mut rune::Tx) {
    s.window_focused(focused);
    #[cfg(not(target_arch = "wasm32"))]
    if !focused {
        s.thread_window_blurred();
    }
}

impl State {
    /// A `notifyOn*` switch; on until the user turns it off, as the settings default it.
    fn notify_setting(&self, key: &str) -> bool {
        self.settings.get(key) != &Value::Bool(false)
    }

    /// The window took or lost focus. Coming back from the system's settings may have changed the
    /// permission the first run's Apps step shows.
    pub(crate) fn window_focused(&mut self, focused: bool) {
        self.notify.focused = focused;
        if focused && self.onboarding_shown() && self.first_run.crew.path == Path::Crew(Step::Apps) {
            self.read_notification_permission(false);
        }
    }

    pub(crate) fn notifies_finished(&self) -> bool {
        self.notify_setting("notifyOnAgentChatTurnFinished")
    }

    pub(crate) fn notifies_needs_you(&self) -> bool {
        self.notify_setting(NEEDS_YOU)
    }

    /// Reads the system permission again, or asks the user for it.
    pub(crate) fn read_notification_permission(&mut self, ask: bool) {
        let request = PermissionRead { number: PERMISSION_READ.fetch_add(1, Ordering::Relaxed) + 1, ask };
        #[cfg(test)]
        self.notify.permission_reads.push(request);
        if let Some(read) = PERMISSION.get() {
            log::info!("[notify] {} the notification permission", if ask { "asking for" } else { "reading" });
            read(request);
        }
    }

    /// The shell's answer to a permission read. The user's own answer to the prompt also outdates
    /// the reads sent while it was open.
    pub fn notification_permission(&mut self, read: PermissionRead, permission: Permission) {
        if !read.ask && read.number <= self.notify.permission_heard {
            log::info!("[notify] a newer answer replaced this permission read");
            return;
        }
        self.notify.permission_heard = if read.ask { PERMISSION_READ.load(Ordering::Relaxed) } else { read.number };
        log::info!("[notify] the notification permission is {permission:?}");
        self.notify.permission = Some(permission);
    }

    /// "Allow notifications": turns the "needs you" notices on, and asks the system once.
    pub(crate) fn allow_needs_you_notices(&mut self) {
        if !self.notifies_needs_you() {
            self.set_setting(NEEDS_YOU, Value::Bool(true));
        }
        if self.notify.permission == Some(Permission::NotAsked) {
            self.read_notification_permission(true);
        }
    }

    pub(crate) fn window_watched(&self) -> bool {
        self.notify.focused && self.notify.visible
    }

    /// The visible project's active pane's active tab, or the quick chat view's chat over it
    /// (`useWorkspaceStore.getActiveTab`).
    fn notify_active_tab(&self) -> Option<Tab> {
        // The snapshots page covers the workspace: no tab is on screen.
        if self.route == crate::Route::Snapshots {
            return None;
        }
        if let Some(tab) = self.quick_chat_tab() {
            return Some(tab);
        }
        if !self.session.workspace.ready {
            return None;
        }
        let pane = &self.session.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.session.workspace.root()).into_iter().find(|l| &l.id == pane)?;
        leaf.tabs.iter().find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref()).cloned()
    }

    fn project_name(&self, project_id: &str) -> Option<String> {
        self.session.projects.store.projects.iter().find(|p| p.id == project_id).map(|p| p.name.clone())
    }

    /// The name a chat notification's body leads with (`notificationCopy`): the live session's
    /// title, else its index row's, else a title derived from its first message (what the React
    /// store projects into the index the moment a prompt is sent), else the host list's, else
    /// none so the copy says "Agent Chat". A just-started chat has no host title yet; without the
    /// derived step it would announce the placeholder.
    pub(crate) fn chat_notice_title(&self, session_id: &str) -> Option<String> {
        let live = self
            .session.chat
            .acp
            .sessions
            .get(session_id)
            .and_then(|s| s.title.as_deref())
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);
        if live.is_some() {
            return live;
        }
        let indexed = self
            .session.chat
            .acp
            .session_index
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id))
            .and_then(|entry| entry.get("title").and_then(Value::as_str))
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);
        if indexed.is_some() {
            return indexed;
        }
        let derived = self
            .session.chat
            .acp
            .messages
            .get(session_id)
            .and_then(|messages| model::acp::types::derived_title(messages));
        derived.or_else(|| self.session.chats.get(session_id).and_then(|c| c.named_title()).map(str::to_owned))
    }

    /// One poll's notifications: settle timers, the chat snapshot, quiet terminals and the
    /// clicks the browser reported. Whether a click changed what shows, and the next timer for
    /// the poll's wake.
    pub(crate) fn notify_tick(&mut self, now: f64, visible: bool) -> (bool, Option<f64>) {
        self.notify.visible = visible;
        let clicks: Vec<String> = self.notify.clicks.borrow_mut().drain(..).collect();
        let mut changed = !clicks.is_empty();
        for target in clicks {
            self.notification_clicked(&target);
        }
        changed |= self.show_pending_terminal();

        let mut snapshot = chat::snapshot(&self.session.chat.acp, self.watched_chat(), self.notifies_finished(), self.notifies_needs_you());
        for (chat, session) in &mut snapshot.sessions {
            if self.crew.seat(chat).is_none_or(|seat| seat.member.is_none()) {
                continue;
            }
            let acp = &self.session.chat.acp;
            session.tells_failure = true;
            session.turn_end_seq += acp.unnoted_ends(chat);
            if acp.last_failure(chat).is_some() {
                session.stop_reason = Some("error".to_owned());
            }
        }
        let step = self.notify.chat.step(snapshot, now);
        if !step.deferred.is_empty() {
            log::info!("[notify] {} chat finished ping(s) deferred: a background command runs", step.deferred.len());
        }
        for event in step.send {
            if let chat::Event::NeedsApproval { session_id, request_id } = &event
                && (self.notify.ledger_pinged.contains(request_id) || self.crew_request_listed(session_id, request_id))
            {
                continue;
            }
            if self.crew_keeps_quiet(&event) || self.crew_job_tells(&event, now) {
                continue;
            }
            if !self.crew_notice_waits(&event, now) {
                self.tell_of_chat(&event);
            }
        }
        for event in self.crew_ends_due(now) {
            if !self.crew_notice_waits(&event, now) {
                self.tell_of_chat(&event);
            }
        }
        for event in self.crew_waits_due(now) {
            self.tell_of_chat(&event);
        }

        for terminal_id in self.notify.idle.take_quiet(now) {
            self.terminal_went_quiet(&terminal_id);
        }
        let next = [self.notify.chat.next_due(), self.notify.idle.next_due(), self.crew_ends_next(), self.crew_waits_next()];
        (changed, next.into_iter().flatten().reduce(f64::min))
    }

    /// The chat the user looks at.
    pub(crate) fn watched_chat(&self) -> Option<String> {
        let viewing = match self.notify_active_tab() {
            _ if !self.window_watched() => None,
            // Crew covers Code's tabs.
            _ if self.in_crew() => self.crew_viewed_chat(),
            // So does one of its pages with no project.
            _ if matches!(self.new_chat.quick, Some(QuickView::Group(_) | QuickView::Crew(_))) => None,
            Some(Tab::AgentChat { session_id, .. }) => Some(session_id),
            _ => None,
        };
        // The user looks at a chat in its own window: this one is not in front then.
        #[cfg(not(target_arch = "wasm32"))]
        let viewing = viewing.or_else(|| crate::thread_window::native::watched(self));
        viewing
    }

    fn tell_of_chat(&mut self, event: &chat::Event) {
        if let Some(notice) = self.crew_notice(event) {
            return self.post_notice(notice);
        }
        let session_id = event.session_id();
        let session = self.session.chat.acp.sessions.get(session_id);
        let project = session
            .and_then(|s| s.rest.get("projectId"))
            .and_then(Value::as_str)
            .and_then(|id| self.project_name(id));
        let title = self.crew_chat_name(session_id).or_else(|| self.chat_notice_title(session_id));
        let notice = crate::push::chat_notice(event, project.as_deref(), title.as_deref(), self.push.hide_content);
        self.post_notice(notice);
    }

    /// Output from terminal `id` (`terminalApi.onData`).
    pub(crate) fn notify_terminal_output(&mut self, id: &str, now: f64) {
        let enabled = self.notify_setting("notifyOnTerminalIdle");
        self.notify.idle.output(id, now, enabled);
    }

    /// `fireQuiet`: a long burst ended. Pings unless the setting is off or the user watches
    /// that terminal.
    fn terminal_went_quiet(&mut self, id: &str) {
        if !self.notify_setting("notifyOnTerminalIdle") {
            return;
        }
        let Some(session) = self.session.terms.sessions.get(id) else { return };
        let active = match self.notify_active_tab() {
            Some(Tab::Terminal { terminal_id, .. }) => Some(terminal_id),
            _ => None,
        };
        if term_notify::is_viewing(active.as_deref(), id, self.notify.focused, !self.notify.visible) {
            return;
        }
        let project = self.project_name(&session.project_id);
        let name = self.session.terms.names.get(id).cloned().unwrap_or_else(|| "Terminal".to_owned());
        self.post_notice(term_notify::idle_notice(id, project.as_deref(), &name));
    }

    /// Terminal `id`'s process exited (`useTerminalExitNotification`). A terminal this client
    /// closed is gone from the sessions by then, and SSH shells are never in them, so neither
    /// pings.
    pub(crate) fn notify_terminal_exit(&mut self, id: &str, exit_code: Option<i32>) {
        self.notify.idle.clear(id);
        let Some(session) = self.session.terms.sessions.get(id) else { return };
        let project = self.project_name(&session.project_id);
        let name = self.session.terms.names.get(id).cloned().unwrap_or_else(|| "Terminal".to_owned());
        self.post_notice(term_notify::exit_notice(id, project.as_deref(), &name, exit_code));
    }

    pub(crate) fn post_notice(&mut self, notice: Notice) {
        // The main window posts it (`useThreadWindowEffects`): a thread window would repeat it.
        if matches!(self.route, crate::Route::ThreadWindow(_)) {
            return;
        }
        let kind = match &notice.target {
            Some(Target::Chat(_)) => "chat",
            Some(Target::Terminal(_)) => "terminal",
            Some(Target::Group(_)) => "group",
            None => "app",
        };
        log::info!("[notify] posting a {kind} notification");
        #[cfg(test)]
        self.notify.sent.push(notice.clone());
        match NOTIFIER.get() {
            Some(notifier) => notifier(&notice),
            #[cfg(target_arch = "wasm32")]
            None => web::post(&notice, self.notify.clicks.clone(), self.waker.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            None => {}
        }
    }

    /// A click on a notice: open the chat in its own project, or show the terminal's project
    /// and select its tab. The shell has already brought the window forward.
    pub fn notification_clicked(&mut self, target: &str) {
        match Target::decode(target) {
            Some(Target::Chat(session_id)) => {
                if self.open_crew_notice(&session_id) {
                    return;
                }
                log::info!("[notify] a click opens its chat");
                self.route = crate::Route::Workspace;
                // Crew covers Code's tabs.
                self.leave_crew_for_code();
                self.open_chat(&session_id);
            }
            Some(Target::Group(group)) => {
                log::info!("[notify] a click opens its group");
                self.route = crate::Route::Workspace;
                self.open_group_here(&group);
            }
            Some(Target::Terminal(terminal_id)) => {
                let Some(project) = self.session.terms.sessions.get(&terminal_id).map(|s| s.project_id.clone()) else {
                    return;
                };
                log::info!("[notify] a click shows its terminal");
                self.route = crate::Route::Workspace;
                self.leave_crew_for_code();
                if self.session.workspace.project() != Some(project.as_str()) {
                    self.select_project(&project);
                } else {
                    self.leave_ssh_workspace_if_open();
                    self.leave_quick_view("notification");
                }
                self.notify.pending_terminal = Some((project, terminal_id));
                self.show_pending_terminal();
            }
            None => {}
        }
    }

    /// Selects the clicked terminal's tab once its project's workspace shows; true when it
    /// did.
    fn show_pending_terminal(&mut self) -> bool {
        let Some((project, terminal_id)) = &self.notify.pending_terminal else { return false };
        // The user went to another project before this one showed: the click is spent.
        if self.active_project().map(|p| p.id.as_str()) != Some(project.as_str()) {
            self.notify.pending_terminal = None;
            return false;
        }
        if self.session.workspace.project() != Some(project.as_str()) || !self.session.workspace.ready {
            return false;
        }
        let found = model::workspace::leaves(self.session.workspace.root()).into_iter().find_map(|leaf| {
            leaf.tabs.iter().find_map(|tab| match tab {
                Tab::Terminal { id, terminal_id: t } if t == terminal_id => Some((leaf.id.clone(), id.clone(), t.clone())),
                _ => None,
            })
        });
        self.notify.pending_terminal = None;
        let Some((pane, tab, terminal_id)) = found else { return false };
        self.session.workspace.select(&pane, &tab);
        self.session.terms.focused = Some(terminal_id);
        true
    }
}

/// The request in `slot`, else a new one from `ask` kept there: every notice posted while the
/// browser's permission prompt is open waits on that one prompt instead of asking again.
pub(crate) fn shared_request<T: Clone>(slot: &RefCell<Option<T>>, ask: impl FnOnce() -> Option<T>) -> Option<T> {
    let mut slot = slot.borrow_mut();
    if let Some(asking) = slot.as_ref() {
        return Some(asking.clone());
    }
    let asking = ask()?;
    *slot = Some(asking.clone());
    Some(asking)
}

/// The browser's half of `sendDesktopNotification`: permission is asked on the first notice
/// (never at startup), a grant is required to post, and a click focuses the window, then
/// queues the target for the next poll.
#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use model::notify::Notice;
    use rune::Waker;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::Closure;
    use web_sys::{Notification, NotificationOptions, NotificationPermission};

    use crate::push_platform::bridge;

    type Clicks = Rc<RefCell<VecDeque<String>>>;

    thread_local! {
        /// The permission prompt in flight, shared by every notice posted while it is open.
        static ASKING: RefCell<Option<js_sys::Promise>> = const { RefCell::new(None) };
    }

    pub(super) fn post(notice: &Notice, clicks: Clicks, wake: Option<Waker>) {
        let Some(window) = web_sys::window() else { return };
        // `typeof Notification === 'undefined'`: an insecure context or an old browser.
        if !js_sys::Reflect::has(&window, &"Notification".into()).unwrap_or(false) {
            return;
        }
        let notice = notice.clone();
        match Notification::permission() {
            NotificationPermission::Granted => show(&notice, clicks, wake),
            NotificationPermission::Denied => {}
            _ => {
                let asked = ASKING.with(|slot| super::shared_request(slot, || Notification::request_permission().ok()));
                let Some(asked) = asked else { return };
                wasm_bindgen_futures::spawn_local(async move {
                    let answer = wasm_bindgen_futures::JsFuture::from(asked).await;
                    // Answered: a later notice asks again only if the answer was not final.
                    ASKING.with(|slot| slot.borrow_mut().take());
                    let granted = answer
                        .ok()
                        .and_then(|answer| answer.as_string())
                        .is_some_and(|answer| answer == "granted");
                    if granted {
                        show(&notice, clicks, wake);
                    }
                });
            }
        }
    }

    fn show(notice: &Notice, clicks: Clicks, wake: Option<Waker>) {
        // The push of the same news is on this device already.
        if notice.id.as_deref().is_some_and(bridge::has_come) {
            return;
        }
        let options = NotificationOptions::new();
        options.set_body(&notice.body);
        if let Some(id) = &notice.id {
            options.set_tag(id);
        }
        let Ok(shown) = Notification::new_with_options(&notice.title, &options) else {
            log::warn!("[notify] the browser refused the notification");
            return;
        };
        if let Some(id) = &notice.id {
            bridge::is_shown(id, shown.as_ref());
        }
        let target = notice.target.as_ref().map(model::notify::Target::encode);
        let on_click = Closure::<dyn FnMut()>::new(move || {
            if let Some(window) = web_sys::window() {
                let _ = window.focus();
            }
            if let Some(target) = target.clone() {
                clicks.borrow_mut().push_back(target);
                if let Some(wake) = &wake {
                    wake();
                }
            }
        });
        shown.set_onclick(Some(on_click.as_ref().unchecked_ref()));
        // The notification holds the handler for as long as it shows.
        on_click.forget();
    }
}
