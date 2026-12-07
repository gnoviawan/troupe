//! Same-document URL changes on WKWebView (`pushState`, `replaceState`,
//! fragments, same-document history steps). Tauri's navigation delegate
//! reports only new-document commits, so a single-page app that routes
//! with the History API would leave the address bar on its first URL.
//!
//! The tab's `WKWebView` is observed for its `URL` and `loading` keys
//! (KVO). Like WebKitGTK's `notify::uri`, a change while a load is in
//! progress is not reported on its own: the load's commit carries its URL.
//! When the load ends the final URL is read again, so a `replaceState` made
//! while subresources were still loading is not lost. A URL is reported
//! only when it differs from the one the tab last published through either
//! commit path ([`TabEvents::last_url`]).
//!
//! The observer retains the webview and unregisters itself when dropped,
//! so it lives in a main-thread registry keyed by tab label and is dropped
//! by [`release_tab`] when the tab closes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::WKWebView;

use crate::browser_automation::engine::events::TabEvents;

/// `NSKeyValueObservingOptionNew`.
const OBSERVE_NEW: usize = 0x01;

/// The observed key paths: the URL itself, and the load state so a change
/// made during a load is reconciled once it ends.
const KEY_PATHS: [&str; 2] = ["URL", "loading"];

thread_local! {
    static WATCHES: RefCell<HashMap<String, Retained<UrlObserver>>> = RefCell::new(HashMap::new());
}

pub struct Ivars {
    webview: Retained<WKWebView>,
    events: TabEvents,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class
    // overrides no NSObject method it relies on and does not retain itself.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct UrlObserver;

    impl UrlObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&AnyObject>,
            _context: *mut c_void,
        ) {
            self.report();
        }
    }

    unsafe impl NSObjectProtocol for UrlObserver {}
);

impl UrlObserver {
    fn report(&self) {
        let ivars = self.ivars();
        // SAFETY: main thread (KVO on WKWebView fires on the thread that
        // changed it, the main thread); both are plain WKWebView getters.
        let loading: bool = unsafe { msg_send![&*ivars.webview, isLoading] };
        if loading {
            return;
        }
        // SAFETY: as above; `URL` is nullable.
        let url: Option<Retained<NSURL>> = unsafe { msg_send![&*ivars.webview, URL] };
        let Some(url) = url.and_then(|u| u.absoluteString()).map(|s| s.to_string()) else {
            return;
        };
        if url.is_empty() || ivars.events.last_url().as_deref() == Some(url.as_str()) {
            return;
        }
        ivars.events.same_document(&url);
    }
}

impl Drop for UrlObserver {
    fn drop(&mut self) {
        for key in KEY_PATHS {
            let key = NSString::from_str(key);
            // SAFETY: registered in `install` with this key path and
            // observer; unregistering before the observer is freed is what
            // KVO requires.
            let _: () = unsafe {
                msg_send![&*self.ivars().webview, removeObserver: &*self, forKeyPath: &*key]
            };
        }
    }
}

/// Observe `webview`'s `URL` for same-document changes of this tab.
pub fn install(webview: &WKWebView, events: TabEvents, mtm: MainThreadMarker) -> bool {
    let label = events.label().to_string();
    // SAFETY: a live WKWebView tauri handed out, retained for the
    // observer's lifetime.
    let Some(retained) = (unsafe { Retained::retain(ptr::from_ref(webview).cast_mut()) }) else {
        return false;
    };
    let observer = mtm.alloc::<UrlObserver>().set_ivars(Ivars {
        webview: retained,
        events,
    });
    // SAFETY: NSObject's designated initializer.
    let observer: Retained<UrlObserver> = unsafe { msg_send![super(observer), init] };
    // SAFETY: main thread; the observer unregisters itself in `Drop`,
    // before it is freed, and a null context is fine because neither the
    // observer's superclass nor a subclass observes anything.
    for key in KEY_PATHS {
        let key = NSString::from_str(key);
        let _: () = unsafe {
            msg_send![
                webview,
                addObserver: &*observer,
                forKeyPath: &*key,
                options: OBSERVE_NEW,
                context: ptr::null_mut::<c_void>()
            ]
        };
    }
    WATCHES.with(|w| {
        // A tab rebuilt under the same label replaces (and unregisters)
        // its old observer.
        w.borrow_mut().insert(label, observer);
    });
    true
}

/// Stop observing the tab's webview. Runs on the main thread when the tab
/// closes.
pub fn release_tab(label: &str) {
    let removed = WATCHES.with(|w| w.borrow_mut().remove(label));
    drop(removed);
}
