//! The browser's half of [`crate::term_paste`]: on a page without `navigator.clipboard`, the
//! paste key of a focused terminal stays with the browser, and its paste event is read here.

use std::cell::{Cell, RefCell};

use rune::Waker;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{AddEventListenerOptions, ClipboardEvent, KeyboardEvent};

use crate::term_paste::{WebKey, pastes};

thread_local! {
    static TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The paste keys a shortcut holds ([`crate::State::paste_keys_held`]).
    static HELD: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
    static PASTED: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static WAKE: RefCell<Option<Waker>> = const { RefCell::new(None) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// The terminal that has the keyboard now, and the paste keys a shortcut holds.
pub fn set_target(id: Option<&str>, held: [bool; 2]) {
    HELD.set(held);
    TARGET.with(|t| {
        if t.borrow().as_deref() != id {
            *t.borrow_mut() = id.map(str::to_owned);
        }
    });
}

/// The pastes since the last poll: the terminal and the text.
pub fn take() -> Vec<(String, String)> {
    PASTED.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

fn target() -> Option<String> {
    TARGET.with(|t| t.borrow().clone())
}

/// Listens, once per page and only where the page can't read the clipboard. `wake` is this
/// state's.
pub fn install(wake: Waker) {
    WAKE.with(|w| *w.borrow_mut() = Some(wake));
    set_target(None, [false; 2]);
    let Some(window) = web_sys::window() else { return };
    let readable = js_sys::Reflect::get(&window.navigator(), &"clipboard".into()).is_ok_and(|c| !c.is_undefined());
    if readable || INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    log::info!("[term] this page can't read the clipboard; the browser's paste event is used");
    // Before Rune's own listeners: one that saw the key would claim it, and then no paste follows.
    let on_key = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        let name = e.key();
        let key = WebKey { key: &name, ctrl: e.ctrl_key(), meta: e.meta_key(), shift: e.shift_key(), alt: e.alt_key() };
        if target().is_some() && pastes(key, rune::KeyPlatform::current() == rune::KeyPlatform::Mac, HELD.get()) {
            e.stop_immediate_propagation();
        }
    });
    let on_paste = Closure::<dyn FnMut(ClipboardEvent)>::new(move |e: ClipboardEvent| {
        let Some(id) = target() else { return };
        let text = e.clipboard_data().and_then(|data| data.get_data("text/plain").ok()).unwrap_or_default();
        e.prevent_default();
        e.stop_immediate_propagation();
        if text.is_empty() {
            log::info!("[term] the paste holds no text");
            return;
        }
        PASTED.with(|p| p.borrow_mut().push((id, text)));
        if let Some(wake) = WAKE.with(|w| w.borrow().clone()) {
            wake();
        }
    });
    let capture = AddEventListenerOptions::new();
    capture.set_capture(true);
    let _ = window.add_event_listener_with_callback_and_add_event_listener_options("keydown", on_key.as_ref().unchecked_ref(), &capture);
    let _ = window.add_event_listener_with_callback_and_add_event_listener_options("paste", on_paste.as_ref().unchecked_ref(), &capture);
    // The page lives as long as the app.
    on_key.forget();
    on_paste.forget();
}
