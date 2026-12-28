//! The crash screen (React `ErrorFallback.tsx`, shown by `ErrorBoundary`): when the app panics
//! while it builds a frame or runs a handler, rune catches the unwind, discards that turn and
//! draws this screen instead of closing the window. Try Again builds the normal view again from
//! the state the app holds, as React's boundary re-renders its children; a second panic right
//! after keeps the screen up with the repeat flag rune sets, so a view that always panics cannot
//! loop.
//!
//! rune catches the panic only with `panic = "unwind"` (the default). The web build compiles
//! with `panic = "abort"`, where recovery is a no-op and a panic still ends the tab.
//!
//! The process's panic hook still runs first and logs the panic with its location; this module
//! logs the recovery only. The desktop's crash report (`Troupe closed unexpectedly` at the next
//! start) is for a panic nothing caught, so the desktop hands its text over when this screen takes
//! over (`logs::recovered_panic`), for the host's error reports (`client_reports`).

use std::sync::OnceLock;

use rune::{Cx, El, PanicReport, Tx, col, icon, text};
use ui::type_::{TEXT_SM_SEMIBOLD, TEXT_XS};
use ui::{Button, ButtonSize};

use crate::State;

static RECOVERED: OnceLock<fn() -> Option<String>> = OnceLock::new();

/// Sets what the desktop does when the crash screen takes over a panic (it takes back the crash
/// report meant for a panic nothing caught); call before the app runs.
pub fn set_recovered_hook(hook: fn() -> Option<String>) {
    let _ = RECOVERED.set(hook);
}

/// rune caught a panic: log it once (the panic hook already logged its location) and tell the
/// desktop it was recovered. A view that panics on every try is reported once.
pub fn caught(s: &mut State, report: &PanicReport, _: &mut Tx) {
    log::error!("[crash-screen] panic in {} caught; showing the crash screen (repeat: {})", report.phase(), report.is_repeat());
    if let Some(text) = RECOVERED.get().and_then(|hook| hook())
        && !report.is_repeat()
    {
        s.report_crash_file(&model::bug_report::redact::redact_text(&text), true);
    }
}

/// `ErrorFallback`'s heading.
pub const HEADING: &str = "Something went wrong";
/// What it says when the panic carried no message.
pub const NO_MESSAGE: &str = "An unexpected error occurred.";
/// Its button.
pub const RETRY: &str = "Try Again";

/// The message under the heading: the panic's own, else React's `An unexpected error occurred.`
pub fn message(report: &PanicReport) -> String {
    let text = report.message().trim();
    if text.is_empty() { NO_MESSAGE.to_owned() } else { text.to_owned() }
}

/// The screen (`flex flex-col items-center justify-center h-full w-full p-6 bg-background
/// text-center`): a destructive 40 px alert glyph, the heading, the message and Try Again.
pub fn view(s: &State, report: &PanicReport, _cx: &mut Cx<State>) -> El {
    let t = s.tokens();
    let c = &t.colors;
    col()
        .key("crash-screen")
        .role("alert")
        .w_full()
        .h_full()
        .center()
        .padding(24.0)
        .fill(c.background)
        .child(icon(theme::icons::named("AlertTriangle").unwrap_or(&theme::icons::X), 40.0).color(c.destructive).a11y_hidden().mb(16.0))
        .child(text(HEADING).key("crash-screen-heading").role("heading").font(TEXT_SM_SEMIBOLD).color(c.foreground).mb(4.0))
        .child(
            text(message(report))
                .key("crash-screen-message")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap()
                .max_w(448.0)
                .mb(16.0),
        )
        .child(
            Button::new(RETRY)
                .size(ButtonSize::Sm)
                .icon(theme::icons::named("RefreshCw").unwrap_or(&theme::icons::X))
                .build(t)
                .key("crash-screen-retry")
                .on_press(|_: &mut State, tx: &mut Tx| {
                    log::info!("[crash-screen] Try Again");
                    tx.recover_panic();
                }),
        )
}

#[cfg(test)]
#[path = "crash_screen_tests.rs"]
mod tests;
