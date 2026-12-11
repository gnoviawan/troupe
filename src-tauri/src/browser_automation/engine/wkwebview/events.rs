//! WKWebView tab events. Starts, commits, loads and titles come from
//! tauri's builder hooks (navigation delegate and title observer). Same-
//! document URL changes (`pushState`, fragments) come from key-value
//! observation of the webview's `URL` (`url_watch`), on every tab. Agent
//! tabs get the JavaScript-panel delegate, and tabs whose downloads the
//! host holds the download watch.

use objc2::MainThreadMarker;
use objc2_web_kit::WKWebView;
use tauri::webview::PlatformWebview;

use super::{downloads, ui_delegate, url_watch};
use crate::browser_automation::engine::events::{TabEvents, TabRole};

/// Confirm the engine created the `WKWebView`, observe its URL for
/// same-document changes, and put the download watch and, on an agent tab,
/// the panel delegate in front of wry's delegates.
pub fn attach(platform: &PlatformWebview, events: TabEvents) -> bool {
    if platform.inner().is_null() {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    // SAFETY: tauri hands out the tab's live WKWebView, and this closure
    // runs on the main thread that owns it.
    let webview = unsafe { &*platform.inner().cast::<WKWebView>() };
    if !url_watch::install(webview, events.clone(), mtm) {
        log::warn!("[browser-tab] WKWebView URL observer not installed; pushState URLs arrive with the next commit");
    }
    let agent = events.role() == TabRole::Agent;
    let holds_downloads = events.holds_downloads();
    if !agent && !holds_downloads {
        return true;
    }
    if holds_downloads && !downloads::install(webview, events.clone(), mtm) {
        return false;
    }
    !agent || ui_delegate::install(webview, events, mtm)
}
