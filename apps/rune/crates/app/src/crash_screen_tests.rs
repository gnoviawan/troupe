//! The crash screen: a panic in an update or a view draws React's fallback instead of ending
//! the window, Try Again builds the normal view again, and a panic that repeats right away
//! keeps the screen up.

use rune::{App, AppSpec, Env, Runtime};

use crate::State;
use crate::tests::loaded;

fn runtime() -> Runtime<State> {
    let mut state = loaded();
    state.push.store = std::sync::Arc::new(crate::push_tests::MemoryStore::default());
    let mut slot = Some(state);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, crate::view) };
    let mut rt = crate::app_with(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t == words)
}

fn present(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// An update that panics: rune catches it and the next frame draws the fallback.
fn crash(rt: &mut Runtime<State>, message: &'static str) {
    rt.update(move |_, _| panic!("{}", message));
    rt.frame(0.016);
}

#[test]
fn a_panic_shows_something_went_wrong_with_the_message_and_try_again() {
    let mut rt = runtime();
    assert!(!present(&rt, "crash-screen"));
    crash(&mut rt, "the explorer broke");
    assert!(present(&rt, "crash-screen"), "the window keeps drawing");
    assert!(shows(&rt, "Something went wrong"));
    assert!(rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains("the explorer broke")), "the panic's message is under the heading");
    assert!(shows(&rt, "Try Again"));
    assert!(present(&rt, "crash-screen-retry"));
}

#[test]
fn try_again_builds_the_normal_view_again() {
    let mut rt = runtime();
    crash(&mut rt, "once");
    crate::tests::tap(&mut rt, "crash-screen-retry");
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(!present(&rt, "crash-screen"), "the shell is back");
    assert!(present(&rt, "tool-strip"));
}

#[test]
fn a_panic_with_no_message_says_an_unexpected_error_occurred() {
    use std::panic::panic_any;
    let mut rt = runtime();
    rt.update(|_, _| panic_any(()));
    rt.frame(0.016);
    assert!(shows(&rt, "An unexpected error occurred.") || rt.elements().into_iter().filter_map(|e| e.text).any(|t| t.contains("non-string")));
}

#[test]
fn a_panic_right_after_try_again_keeps_the_screen_up() {
    let mut rt = runtime();
    crash(&mut rt, "first");
    crate::tests::tap(&mut rt, "crash-screen-retry");
    rt.frame(0.016);
    crash(&mut rt, "second");
    assert!(present(&rt, "crash-screen"));
    assert!(rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains("second")));
}

#[test]
fn the_host_hears_of_a_caught_panic_once_not_of_its_repeats() {
    crate::crash_screen::set_recovered_hook(|| {
        let at = chrono::Utc::now().to_rfc3339();
        Some(format!(
            "Troupe closed unexpectedly\n\nVersion: 0.8.0\nOS: linux x86_64\nTime: {at}\n\nMessage:\npanicked at crates/app/src/view.rs:12:5:\nboom\n\nBacktrace:\n   0: troupe_app::view\n"
        ))
    });
    let mut rt = runtime();
    crash(&mut rt, "first");
    crate::tests::tap(&mut rt, "crash-screen-retry");
    rt.frame(0.016);
    crash(&mut rt, "second");
    rt.frame(0.016);
    let sources: Vec<_> = rt.state.client_reports.sent.iter().filter_map(|r| r.body.as_ref()).map(|body| body["source"].clone()).collect();
    assert_eq!(sources, ["rune.recovered-panic"]);
}
