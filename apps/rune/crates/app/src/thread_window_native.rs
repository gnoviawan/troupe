//! The desktop app's thread windows: each one is a Rune window with a `State` and a `/ws` link
//! of its own, as each `window.open` page is on the web, so the chat streams in both windows.
//! The shell crate supplies the native window ([`set_opener`]); without it (`troupe-dev`, tests)
//! the action is not offered.

use std::cell::RefCell;
use std::collections::BTreeMap;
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

struct Open {
    handle: WindowHandle,
    /// The title the window has.
    title: String,
}

thread_local! {
    /// The thread windows by session.
    static OPEN: RefCell<BTreeMap<String, Open>> = const { RefCell::new(BTreeMap::new()) };
    /// The chat of the thread window in front.
    static WATCHED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Sets how the shell opens a thread window; call before the app runs.
pub fn set_opener(opener: Opener) {
    let _ = OPENER.set(opener);
}

pub(super) fn supported() -> bool {
    OPENER.get().is_some()
}

/// The chat the user looks at in its own window. The main window posts no notice for it.
pub(crate) fn watched() -> Option<String> {
    WATCHED.with_borrow(Option::clone)
}

/// Closes every thread window: they end with the main one where its close ends the app.
pub fn close_all() {
    OPEN.with_borrow(|open| open.values().for_each(|w| w.handle.close()));
}

pub(super) fn close(session: &str) {
    OPEN.with_borrow(|open| {
        if let Some(window) = open.get(session) {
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
    let front = OPEN.with_borrow_mut(|open| {
        // A window whose creation failed never ran its close hook.
        open.retain(|_, w| {
            if let Some(why) = w.handle.failure() {
                log::warn!("[thread-window] a window did not open: {why}");
            }
            !w.handle.is_closed()
        });
        open.get(session).map(|w| w.handle.clone())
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
    let key = window_name(session);
    let spec = AppSpec {
        title: title.clone().into(),
        size: (DEFAULT_WIDTH as f32, DEFAULT_HEIGHT as f32),
        min_size: Some((MIN_WIDTH as f32, MIN_HEIGHT as f32)),
        setup: Some(setup),
        ..crate::window_spec()
    };
    let others = OPEN.with_borrow(|open| open.values().map(|w| w.handle.clone()).collect());
    let handle = opener(ThreadWindow { key, app: crate::app_with(spec).with_state(state), others });
    OPEN.with_borrow_mut(|open| open.insert(session.to_owned(), Open { handle, title }));
    OpenKind::Opened
}

/// A fresh state for `session`'s window, on the computer `s` shows and in its look, so the
/// first frame already has the theme and zoom.
pub(super) fn state_for(s: &State, session: &str) -> Option<State> {
    let host = s.host_switcher.active_host_id.clone();
    let mut config = s.config_for_host(&host).or_else(|| s.first_run.config.clone())?;
    // A client of its own: two that share these would mint the same command ids.
    config.client_instance_id = format!("rune-{}", crate::ids::uuid());
    config.seed = crate::seed();
    let mut fresh = State::default();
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
        let Route::ThreadWindow(session) = &self.route else { return None };
        OPEN.with_borrow(|open| open.get(session).map(|w| w.handle.clone()))
    }

    /// The shell's close hook of a thread window.
    pub fn thread_window_closed(&mut self) {
        let Route::ThreadWindow(session) = &self.route else { return };
        OPEN.with_borrow_mut(|open| open.remove(session));
        WATCHED.with_borrow_mut(|watched| {
            watched.take_if(|w| w == session);
        });
        log::info!("[thread-window] closed");
    }

    /// Each poll of a thread window: whether the user looks at it, and its title after a rename.
    pub(crate) fn thread_window_tick(&mut self, tx: &mut Tx) {
        let Route::ThreadWindow(session) = &self.route else { return };
        let front = self.notify.focused && self.notify.visible;
        WATCHED.with_borrow_mut(|watched| {
            if front {
                if watched.as_ref() != Some(session) {
                    *watched = Some(session.clone());
                }
            } else {
                watched.take_if(|w| w == session);
            }
        });
        if self.session.chats.get(session).is_none() {
            return;
        }
        let title = super::labels(self, session).1;
        OPEN.with_borrow_mut(|open| {
            if let Some(window) = open.get_mut(session)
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
