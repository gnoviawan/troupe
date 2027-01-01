//! One chat in a window of its own (`#/popout/c/<id>`). The web client opens it with
//! `window.open`, the desktop app as a second native window ([`native`]).

use std::cell::{Cell, RefCell};

use model::thread_window::{self, ScreenArea};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::overlay::ToastKind;
use ui::type_::{TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};

use crate::window_caption::Caption;
use crate::{Route, State};

#[cfg(not(target_arch = "wasm32"))]
#[path = "thread_window_native.rs"]
pub mod native;

thread_local! {
    static FORCE: Cell<bool> = const { Cell::new(false) };
    static FAIL_OPEN: Cell<bool> = const { Cell::new(false) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
    static OPENS: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
}

/// One `window.open` a test recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub session_id: String,
    pub name: String,
    pub features: String,
    pub tab: bool,
}

/// Tests turn the action on. The web client has it without this.
pub fn force_supported(on: bool) {
    FORCE.with(|cell| cell.set(on));
}

/// The next open fails, as a blocked pop-up does.
pub fn fail_next_open() {
    FAIL_OPEN.with(|cell| cell.set(true));
}

/// Opens a test recorded, oldest first. Clears the list.
pub fn take_opens() -> Vec<Opened> {
    OPENS.with(|opens| std::mem::take(&mut *opens.borrow_mut()))
}

/// Whether a test closed the window.
pub fn closed_for_test() -> bool {
    CLOSED.with(|cell| cell.get())
}

/// The browser can pop a chat out, and so can a shell that opens windows.
pub fn supported() -> bool {
    if FORCE.with(|cell| cell.get()) {
        return true;
    }
    #[cfg(target_arch = "wasm32")]
    return true;
    #[cfg(not(target_arch = "wasm32"))]
    native::supported()
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The row button beside "More actions". None where a thread window cannot open, and for a failed
/// launch: the other window would ask the host, which doesn't know the chat.
pub fn popout_button(t: &Tokens, session_id: &str, title: &str) -> Option<El> {
    if !supported() || model::acp::launch_failed::is_launch_placeholder(session_id) {
        return None;
    }
    let id = session_id.to_owned();
    let c = &t.colors;
    Some(
        row()
            .key(format!("rail-chat-popout-{session_id}"))
            .role("button")
            .label(format!("Open {title} in new window"))
            .help("Open in new window")
            .size(20.0, 20.0)
            .center()
            .radius(4.0)
            .hover(c.row_hover)
            .press(c.foreground.alpha(0.06))
            .child(icon(glyph("PopOut"), 12.0).color(c.muted_foreground))
            .on_press(move |s: &mut State| s.pop_out_chat(&id)),
    )
}

impl State {
    /// Open `session_id` in its own window, or focus the window already open.
    pub fn pop_out_chat(&mut self, session_id: &str) {
        if !supported() {
            log::warn!("[thread-window] open requested, unsupported in this shell");
            return;
        }
        match open_window(self, session_id, false) {
            OpenKind::Opened => {
                log::info!("[thread-window] opened a window")
            }
            OpenKind::Focused => {
                log::info!("[thread-window] focused the open window")
            }
            OpenKind::Failed => {
                log::warn!("[thread-window] could not open a window");
                self.toast_error("Could not open the chat in a new window", "");
            }
            OpenKind::Blocked => {
                log::warn!("[thread-window] the browser blocked the window");
                let id = self.toasts.push(
                    self.now,
                    ToastKind::Error,
                    "Pop-up blocked",
                    Some("Allow pop-ups for Troupe, or open the chat in a new tab."),
                );
                self.toasts.action(id, "Open in new tab");
                self.toasts.stick(id);
                // Each blocked chat keeps its own toast and fallback.
                self.popout_blocked.insert(id, session_id.to_owned());
            }
        }
    }

    /// The blocked-pop-up toast's action: the same chat in a tab.
    pub(crate) fn popout_toast_action(&mut self, toast: u64) {
        let Some(session) = self.popout_blocked.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        match open_window(self, &session, true) {
            OpenKind::Blocked => {
                log::warn!("[thread-window] could not open a new tab after a blocked window")
            }
            _ => log::info!("[thread-window] opened a new tab after a blocked window"),
        }
    }

    /// Read the chat list again after it failed.
    pub(crate) fn retry_chat_list(&mut self) {
        log::info!("[thread-window] retry the chat list");
        self.session.chats_list_error = false;
        self.list_chats();
    }

    /// The session a thread window is showing, once the list says it exists or it is already live.
    pub(crate) fn thread_window_session(&self) -> Option<String> {
        let Route::ThreadWindow(id) = &self.route else {
            return None;
        };
        let live = self.session.chat.acp.sessions.contains_key(id);
        (live || self.in_history(id) == Some(true)).then(|| id.clone())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum OpenKind {
    Opened,
    #[allow(dead_code)]
    Focused,
    #[allow(dead_code)]
    Blocked,
    /// The desktop app has no route to the chat's computer, or no window to open.
    #[allow(dead_code)]
    Failed,
}

fn open_window(s: &State, session_id: &str, tab: bool) -> OpenKind {
    let name = thread_window::window_name(session_id);
    let features = if tab {
        String::new()
    } else {
        default_features()
    };
    if FORCE.with(|cell| cell.get()) {
        if FAIL_OPEN.with(|cell| cell.replace(false)) {
            return OpenKind::Blocked;
        }
        OPENS.with(|opens| {
            opens.borrow_mut().push(Opened {
                session_id: session_id.to_owned(),
                name,
                features,
                tab,
            });
        });
        return OpenKind::Opened;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        return wasm::open(session_id, &name, &features, tab);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (name, features);
        native::open(s, session_id)
    }
}

/// The `window.open` features: the saved bounds and the real screen in a browser,
/// else the default size.
fn default_features() -> String {
    #[cfg(target_arch = "wasm32")]
    if let Some(features) = wasm::features() {
        return features;
    }
    thread_window::popup_features(
        None,
        0,
        0,
        ScreenArea {
            avail_width: 1920,
            avail_height: 1080,
            avail_left: 0,
            avail_top: 0,
        },
    )
}

/// The thread window: a breadcrumb and the chat. No rail, tool strip or tabs.
pub(crate) fn screen(s: &State, t: &'static Tokens, session_id: &str, phone: bool, caption: Caption) -> El {
    // The next thread window opens where and as large as this one was.
    #[cfg(target_arch = "wasm32")]
    wasm::remember_bounds();
    let c = &t.colors;
    let (project, title) = labels(s, session_id);
    let body = if s.session.chats_list_error && !s.session.chats.is_loaded && s.in_history(session_id) != Some(true)
    {
        message(
            t,
            "thread-window-load-error",
            "The chat list did not load.",
            "Try again. The chat may still be there.",
            Some("Try again"),
            "thread-window-retry",
            |s: &mut State| s.retry_chat_list(),
        )
    } else if s.in_history(session_id) == Some(false)
        && !s.session.chat.acp.sessions.contains_key(session_id)
        && !s.session.chat.acp.history_opening(session_id)
    {
        message(
            t,
            "thread-window-missing",
            "This chat no longer exists.",
            "It was deleted, or the link is out of date.",
            Some("Close window"),
            "thread-window-close",
            |s: &mut State| s.close_thread_window(),
        )
    } else if let Some(panel) = chat_panel(s, t, session_id, phone) {
        panel
    } else {
        el()
    };
    col()
        .key("thread-window")
        .w_full()
        .h_full()
        .fill(ui::glass::pane(c.background))
        .child(title_bar(t, &project, &title, caption))
        .child(
            el().key("thread-window-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body),
        )
}

fn labels(s: &State, session_id: &str) -> (String, String) {
    let chat = s.session.chats.get(session_id);
    let project_id = chat.and_then(|c| c.project());
    let project = project_id
        .and_then(|id| s.session.projects.store.projects.iter().find(|p| p.id == id))
        .map(|p| p.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "No project".to_owned());
    let title = chat
        .and_then(|c| {
            let title = model::js_trim(&c.title);
            (!title.is_empty()).then(|| title.to_owned())
        })
        .unwrap_or_else(|| "Untitled chat".to_owned());
    (project, title)
}

/// The breadcrumb. In a native window without a titlebar of its own it is the titlebar: it drags
/// the window and keeps clear of the traffic lights or the caption buttons.
fn title_bar(t: &Tokens, project: &str, title: &str, caption: Caption) -> El {
    let c = &t.colors;
    let native = caption.titlebar || caption.lights > 0.0;
    let bar = row()
        .key("thread-window-title-bar")
        .role("navigation")
        .label("Breadcrumb")
        .w_full()
        .h(if native { ui::shell::TOP_ROW } else { 40.0 })
        .pl(caption.lights.max(12.0))
        .pr(12.0 + caption.width)
        .gap(6.0)
        .items_center()
        .child(
            text(project.to_owned())
                .key("thread-window-project")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .single_line(),
        )
        .child(
            text("/")
                .font(TEXT_XS)
                .color(c.muted_foreground),
        )
        .child(
            text(title.to_owned())
                .key("thread-window-title")
                .font(TEXT_XS_MEDIUM)
                .color(c.foreground)
                .single_line()
                .grow(1.0)
                .min_w(0.0),
        );
    if native { bar.window_drag() } else { bar }
}

fn message(
    t: &Tokens,
    key: &str,
    title: &str,
    detail: &str,
    action: Option<&str>,
    action_key: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let c = &t.colors;
    let mut column = col()
        .key(key)
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(12.0)
        .child(
            text(title.to_owned())
                .font(TEXT_SM)
                .color(c.foreground),
        )
        .child(
            text(detail.to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    if let Some(label) = action {
        column = column.child(
            ui::Button::new(label)
                .variant(ui::ButtonVariant::Outline)
                .size(ui::ButtonSize::Sm)
                .build(t)
                .key(action_key)
                .on_press(on_press),
        );
    }
    column
}

fn chat_panel(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let tab = model::workspace::Tab::AgentChat {
        id: format!("thread-{session_id}"),
        session_id: session_id.to_owned(),
        mount_key: None,
    };
    let place = if phone {
        ui::composer::view::Place::Phone
    } else {
        ui::composer::view::Place::Chat
    };
    crate::chat_view::tab_body(s, t, &tab, place)
}

impl State {
    /// Closes this thread window. The main window is left alone.
    pub(crate) fn close_thread_window(&mut self) {
        if !matches!(self.route, Route::ThreadWindow(_)) {
            return;
        }
        CLOSED.with(|cell| cell.set(true));
        log::info!("[thread-window] close");
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(window) = web_sys::window() {
                let _ = window.close();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(window) = self.thread_window_handle() {
            window.close();
        }
    }

    /// A shortcut in a thread window: zoom, and Close Tab closes the window. The rest open or
    /// move things only the main window shows.
    pub(crate) fn thread_window_shortcut(&mut self, id: &str, tx: &mut rune::Tx) -> crate::keys::Dispatch {
        match id {
            "zoomIn" | "zoomOut" | "zoomReset" => self.zoom_shortcut(id, tx),
            "closeTab" => self.close_thread_window(),
            _ => log::info!("[thread-window] {id} does nothing here"),
        }
        crate::keys::Dispatch::Handled
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::OpenKind;
    use model::thread_window::{self, ScreenArea};
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static WINDOWS: RefCell<HashMap<String, web_sys::Window>> = RefCell::new(HashMap::new());
    }

    pub fn open(session_id: &str, name: &str, features: &str, tab: bool) -> OpenKind {
        let Some(window) = web_sys::window() else {
            return OpenKind::Blocked;
        };
        if let Some(open) = WINDOWS.with(|windows| windows.borrow().get(name).cloned())
            && open.closed().ok() == Some(false)
        {
            let _ = open.focus();
            return OpenKind::Focused;
        }
        let url = match thread_url(&window, session_id) {
            Some(url) => url,
            None => return OpenKind::Blocked,
        };
        let opened = if tab {
            window.open_with_url_and_target(&url, name)
        } else {
            window.open_with_url_and_target_and_features(&url, name, features)
        };
        match opened {
            Ok(Some(popup)) => {
                let _ = popup.focus();
                WINDOWS.with(|windows| {
                    windows.borrow_mut().insert(name.to_owned(), popup);
                });
                OpenKind::Opened
            }
            _ => OpenKind::Blocked,
        }
    }

    fn thread_url(window: &web_sys::Window, session_id: &str) -> Option<String> {
        let location = window.location();
        let origin = location.origin().ok()?;
        let path = location.pathname().ok()?;
        Some(format!(
            "{origin}{path}{}",
            thread_window::hash_of(session_id)
        ))
    }

    fn saved_features(opener_x: i32, opener_y: i32, screen: ScreenArea) -> String {
        let saved = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|storage| storage.get_item(thread_window::BOUNDS_KEY).ok().flatten())
            .as_deref()
            .and_then(thread_window::parse_bounds);
        thread_window::popup_features(saved, opener_x, opener_y, screen)
    }

    fn px(value: Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>) -> Option<i32> {
        value.ok()?.as_f64().map(|v| v.round() as i32)
    }

    /// Saved bounds placed against the opener's corner and the real screen area.
    pub fn features() -> Option<String> {
        let window = web_sys::window()?;
        let screen = window.screen().ok()?;
        let area = ScreenArea {
            avail_width: screen.avail_width().ok()?,
            avail_height: screen.avail_height().ok()?,
            avail_left: js_sys::Reflect::get(&screen, &"availLeft".into())
                .ok()
                .and_then(|v| v.as_f64())
                .map_or(0, |v| v.round() as i32),
            avail_top: js_sys::Reflect::get(&screen, &"availTop".into())
                .ok()
                .and_then(|v| v.as_f64())
                .map_or(0, |v| v.round() as i32),
        };
        let x = px(window.screen_x())?;
        let y = px(window.screen_y())?;
        Some(saved_features(x, y, area))
    }

    fn save_bounds() {
        let Some(window) = web_sys::window() else {
            return;
        };
        let (Some(width), Some(height)) = (px(window.inner_width()), px(window.inner_height()))
        else {
            return;
        };
        let bounds = thread_window::Bounds {
            width,
            height,
            left: px(window.screen_x()).unwrap_or(0),
            top: px(window.screen_y()).unwrap_or(0),
        };
        let Some(record) = thread_window::bounds_json(bounds) else {
            return;
        };
        if let Some(storage) = window.local_storage().ok().flatten() {
            // Storage can be off or full: the next window opens at the default size.
            let _ = storage.set_item(thread_window::BOUNDS_KEY, &record);
        }
    }

    thread_local! {
        static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Save this window's content size and position on resize and when it closes.
    pub fn remember_bounds() {
        if WATCHING.with(|cell| cell.replace(true)) {
            return;
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        use wasm_bindgen::JsCast;
        let save = wasm_bindgen::closure::Closure::<dyn Fn()>::new(save_bounds);
        for event in ["resize", "pagehide"] {
            if window
                .add_event_listener_with_callback(event, save.as_ref().unchecked_ref())
                .is_err()
            {
                log::warn!("[thread-window] could not watch {event} to save the window bounds");
            }
        }
        save.forget();
        log::info!("[thread-window] saving the window bounds on resize and close");
    }
}

#[cfg(test)]
#[path = "thread_window_tests.rs"]
mod tests;
