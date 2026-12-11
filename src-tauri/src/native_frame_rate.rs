//! Lets the main webview render at the display's native refresh rate on macOS.
//!
//! On macOS 13 to 15, WKWebView paces rendering updates (and with them
//! `requestAnimationFrame`, scrolling and CSS animations driven by the page)
//! near 60 fps, even on a 120 Hz ProMotion panel or a 144 Hz external display.
//! Safari exposes this as the "Prefer Page Rendering Updates near 60fps"
//! feature flag; WKWebView has no public switch for it. The flag is turned off
//! through `WKPreferences`' private feature list, the same list Safari's
//! Feature Flags menu edits. macOS 26 and later render at the native rate
//! already and ignore the flag, so this is a no-op there.
//!
//! Every step is checked: a WebKit without the private selectors, or without
//! the feature, leaves the webview as it was and logs why.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use objc2_foundation::{NSArray, NSString};
use objc2_web_kit::WKWebView;
use tauri::WebviewWindow;

/// The WebKit feature key behind Safari's "Prefer Page Rendering Updates near
/// 60fps" flag.
const NEAR_60FPS_FEATURE: &str = "PreferPageRenderingUpdatesNear60FPSEnabled";

/// What [`unlock`] did, for the log line.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Unlocked,
    NoPrivateApi,
    NoFeature,
}

/// Turn off the 60 fps preference on `window`'s webview. Runs the WebKit calls
/// on the main thread through `with_webview`; failures are logged, never
/// raised.
pub fn unlock_native_refresh_rate(window: &WebviewWindow) {
    let queued = window.with_webview(|platform| {
        let webview = platform.inner();
        if webview.is_null() {
            log::warn!("[frame-rate] no WKWebView on the main window; left at the default rate");
            return;
        }
        // SAFETY: tauri hands out the window's live WKWebView, and this
        // closure runs on the main thread that owns it.
        let webview = unsafe { &*webview.cast::<WKWebView>() };
        match unsafe { unlock(webview) } {
            Outcome::Unlocked => log::info!("[frame-rate] WKWebView renders at the display's native refresh rate"),
            Outcome::NoPrivateApi => log::info!(
                "[frame-rate] this WebKit has no feature list; left at the default rate"
            ),
            Outcome::NoFeature => log::info!(
                "[frame-rate] this WebKit has no {NEAR_60FPS_FEATURE} feature (macOS 26 and later render at the native rate already)"
            ),
        }
    });
    if let Err(e) = queued {
        log::warn!("[frame-rate] could not reach the main webview: {e}");
    }
}

/// # Safety
/// Main thread, with `webview` alive for the call.
unsafe fn unlock(webview: &WKWebView) -> Outcome {
    let Some(class) = AnyClass::get(c"WKPreferences") else {
        return Outcome::NoPrivateApi;
    };
    let lists_features: Bool = unsafe { msg_send![class, respondsToSelector: sel!(_features)] };
    if !lists_features.as_bool() {
        return Outcome::NoPrivateApi;
    }
    let preferences = unsafe { webview.configuration().preferences() };
    let sets_features: Bool =
        unsafe { msg_send![&*preferences, respondsToSelector: sel!(_setEnabled:forFeature:)] };
    if !sets_features.as_bool() {
        return Outcome::NoPrivateApi;
    }
    // +[WKPreferences _features]: NSArray<_WKFeature *>.
    let features: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![class, _features] };
    let Some(features) = features else {
        return Outcome::NoPrivateApi;
    };
    for index in 0..features.count() {
        let feature = features.objectAtIndex(index);
        let key: Option<Retained<NSString>> = unsafe { msg_send![&*feature, key] };
        if key.is_some_and(|key| key.to_string() == NEAR_60FPS_FEATURE) {
            let _: () =
                unsafe { msg_send![&*preferences, _setEnabled: Bool::NO, forFeature: &*feature] };
            return Outcome::Unlocked;
        }
    }
    Outcome::NoFeature
}
