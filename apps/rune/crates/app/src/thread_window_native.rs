//! The desktop app's thread windows: each one is a Rune window with a `State` and a `/ws` link
//! of its own, as each `window.open` page is on the web, so the chat streams in both windows.
//! The shell crate supplies the native window ([`set_opener`]); without it (`troupe-dev`, tests)
//! the action is not offered.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use model::remote_cache::LOCAL_HOST_ID;
use model::thread_window::{DEFAULT_HEIGHT, DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH, hash_of, window_name};
use rune::{App, AppSpec, Tx, Waker, WindowHandle};

use super::OpenKind;
use crate::{Route, State};

/// A thread window for the shell to open.
pub struct ThreadWindow {
    /// Unique per chat.
    pub key: String,
    pub app: App<State>,
    /// Thread windows already open, so the shell does not put this one exactly over another.
    pub others: Vec<WindowHandle>,
}

/// Opens the window and returns its handle. Runs on the UI thread, in a handler.
pub type Opener = fn(ThreadWindow) -> WindowHandle;

static OPENER: OnceLock<Opener> = OnceLock::new();

/// A chat of one computer: two computers can hold the same session id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ChatKey {
    host: String,
    session: String,
}

impl ChatKey {
    fn new(s: &State, session: &str) -> Self {
        Self { host: host_key(s), session: session.to_owned() }
    }

    /// The chat of the thread window `s` is; none in the main window.
    fn of_window(s: &State) -> Option<Self> {
        let Route::ThreadWindow(session) = &s.route else { return None };
        Some(Self::new(s, session))
    }
}

/// The computer `s` shows. A server reached by a plain URL keeps the local id until it names
/// itself, and an old one never does, so its address tells it from this computer.
fn host_key(s: &State) -> String {
    let id = &s.host_switcher.active_host_id;
    match &s.first_run.config {
        Some(config) if id == LOCAL_HOST_ID => format!("{id} {}", config.base_url),
        _ => id.clone(),
    }
}

struct Open {
    handle: WindowHandle,
    /// The title the window has.
    title: String,
}

thread_local! {
    static OPEN: RefCell<BTreeMap<ChatKey, Open>> = const { RefCell::new(BTreeMap::new()) };
    /// The chat of the thread window in front.
    static WATCHED: RefCell<Option<ChatKey>> = const { RefCell::new(None) };
    /// The thread windows whose computer or chat was deleted, until they close
    /// ([`State::thread_window_ended`]).
    static ENDED: RefCell<BTreeSet<ChatKey>> = const { RefCell::new(BTreeSet::new()) };
}

/// Sets how the shell opens a thread window; call before the app runs.
pub fn set_opener(opener: Opener) {
    let _ = OPENER.set(opener);
}

pub(super) fn supported() -> bool {
    OPENER.get().is_some()
}

/// The chat of the computer `s` shows that the user looks at in its own window. The main window
/// posts no notice for it.
pub(crate) fn watched(s: &State) -> Option<String> {
    let host = host_key(s);
    WATCHED.with_borrow(|w| w.as_ref().filter(|w| w.host == host).map(|w| w.session.clone()))
}

/// Closes every thread window: they end with the main one where its close ends the app.
pub fn close_all() {
    OPEN.with_borrow(|open| open.values().for_each(|w| w.handle.close()));
}

/// Ends the thread windows of a computer the user removed.
pub(crate) fn end_host(host: &str) {
    end(|key| key.host == host);
}

/// Ends the thread window of a chat the user deleted in the main window `s`.
pub(crate) fn end_chat(s: &State, session: &str) {
    if ChatKey::of_window(s).is_none() {
        let chat = ChatKey::new(s, session);
        end(|key| *key == chat);
    }
}

fn end(gone: impl Fn(&ChatKey) -> bool) {
    OPEN.with_borrow(|open| {
        for (key, window) in open.iter().filter(|(key, _)| gone(key)) {
            log::info!("[thread-window] its chat was deleted or its computer removed; closing");
            ENDED.with_borrow_mut(|ended| ended.insert(key.clone()));
            window.handle.close();
        }
    });
}

/// Opens `session` of the computer `s` shows, or brings its window forward.
pub(super) fn open(s: &State, session: &str) -> OpenKind {
    match OPENER.get() {
        Some(opener) => open_with(*opener, s, session),
        None => OpenKind::Failed,
    }
}

fn open_with(opener: Opener, s: &State, session: &str) -> OpenKind {
    let chat = ChatKey::new(s, session);
    let front = OPEN.with_borrow_mut(|open| {
        // A window whose creation failed never ran its close hook.
        open.retain(|_, w| {
            if let Some(why) = w.handle.failure() {
                log::warn!("[thread-window] a window did not open: {why}");
            }
            !w.handle.is_closed()
        });
        open.get(&chat).map(|w| w.handle.clone())
    });
    if let Some(handle) = front {
        handle.open();
        handle.focus();
        return OpenKind::Focused;
    }
    let Some(state) = state_for(s, session) else {
        log::warn!("[thread-window] no route to the chat's computer");
        return OpenKind::Failed;
    };
    let title = super::labels(s, session).1;
    let key = format!("{}@{}", window_name(session), chat.host);
    let spec = AppSpec {
        title: title.clone().into(),
        size: (DEFAULT_WIDTH as f32, DEFAULT_HEIGHT as f32),
        min_size: Some((MIN_WIDTH as f32, MIN_HEIGHT as f32)),
        setup: Some(setup),
        ..crate::window_spec()
    };
    let others = OPEN.with_borrow(|open| open.values().map(|w| w.handle.clone()).collect());
    let handle = opener(ThreadWindow { key, app: crate::app_with(spec).with_state(state), others });
    OPEN.with_borrow_mut(|open| open.insert(chat, Open { handle, title }));
    OpenKind::Opened
}

/// A fresh state for `session`'s window, on the computer `s` shows and in its look, so the
/// first frame already has the theme and zoom.
pub(super) fn state_for(s: &State, session: &str) -> Option<State> {
    let host = s.host_switcher.active_host_id.clone();
    // Under the local id the live link is the truth: a plain URL may have replaced the launch's.
    let live = s.first_run.config.clone();
    let mut config = if host == LOCAL_HOST_ID { live } else { s.config_for_host(&host).or(live) }?;
    // A client of its own: two that share these would mint the same command ids.
    config.client_instance_id = format!("rune-{}", crate::ids::uuid());
    config.seed = crate::seed();
    let mut fresh = State::default();
    fresh.share_look(s);
    fresh.theme = s.theme;
    fresh.dark = s.dark;
    fresh.zoom = s.zoom;
    fresh.host_switcher.is_desktop = s.host_switcher.is_desktop;
    fresh.host_switcher.is_local_supervised = host == LOCAL_HOST_ID && config.host_local.is_some();
    fresh.host_switcher.active_host_id = host;
    fresh.host_switcher.device_auth = config.device.clone();
    fresh.session.server = config.base_url.clone();
    fresh.session.device_id = config.device_id.clone();
    fresh.push.store = s.push.store.clone();
    fresh.first_run.config = Some(config);
    fresh.chat_route_start(&hash_of(session));
    Some(fresh)
}

/// The part of the app's `setup` one chat needs. What belongs to the main window stays there:
/// the saved computers' background links, What's New, the updater and the terminals.
fn setup(state: &mut State, wake: Waker) {
    theme::apply_inter_features();
    let Some(config) = state.first_run.config.clone() else { return };
    // The Connect session, which a relay's sockets need.
    let _ = state.troupe_connect_boot_with("", None);
    state.push_load_native_prefs();
    let host = state.host_switcher.active_host_id.clone();
    let saved = (host != LOCAL_HOST_ID).then_some(host.as_str());
    crate::setup_host(state, wake, config, saved, false);
    log::info!("[thread-window] booted");
}

/// Reload in a thread window: the same chat on new links.
pub(crate) fn reload(state: &mut State, session: &str, wake: Waker) {
    let Some(fresh) = state_for(state, session) else {
        log::warn!("[thread-window] no route to reload the chat from");
        return;
    };
    *state = fresh;
    setup(state, wake);
}

impl State {
    /// This thread window's native window; none in the main window.
    pub fn thread_window_handle(&self) -> Option<WindowHandle> {
        let chat = ChatKey::of_window(self)?;
        OPEN.with_borrow(|open| open.get(&chat).map(|w| w.handle.clone()))
    }

    /// The shell's close hook of a thread window.
    pub fn thread_window_closed(&mut self) {
        let Some(chat) = ChatKey::of_window(self) else { return };
        OPEN.with_borrow_mut(|open| open.remove(&chat));
        ENDED.with_borrow_mut(|ended| ended.remove(&chat));
        self.thread_window_blurred();
        log::info!("[thread-window] closed");
    }

    /// Whether this thread window's chat was deleted or its computer removed. The native window
    /// closes a little later; until then it must not write its chats back to the disk.
    pub(crate) fn thread_window_ended(&self) -> bool {
        ChatKey::of_window(self).is_some_and(|chat| ENDED.with_borrow(|ended| ended.contains(&chat)))
    }

    /// The user left this window. The main window may look before this one's next poll.
    pub(crate) fn thread_window_blurred(&self) {
        let Some(chat) = ChatKey::of_window(self) else { return };
        WATCHED.with_borrow_mut(|watched| {
            watched.take_if(|w| *w == chat);
        });
    }

    /// Each poll of a thread window: whether the user looks at it, and its title after a rename.
    pub(crate) fn thread_window_tick(&mut self, tx: &mut Tx) {
        let Some(chat) = ChatKey::of_window(self) else { return };
        let session = &chat.session;
        if self.notify.focused && self.notify.visible {
            WATCHED.set(Some(chat.clone()));
        } else {
            self.thread_window_blurred();
        }
        if self.session.chats.get(session).is_none() {
            return;
        }
        let title = super::labels(self, session).1;
        OPEN.with_borrow_mut(|open| {
            if let Some(window) = open.get_mut(&chat)
                && window.title != title
            {
                tx.set_title(title.clone());
                window.title = title;
            }
        });
    }
}

#[cfg(test)]
#[path = "thread_window_native_tests.rs"]
mod tests;
