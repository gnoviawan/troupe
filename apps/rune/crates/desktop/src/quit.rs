//! The desktop half of quitting: the app asks or saves (`troupe_app::QuitStep`), and here a
//! hidden window shows for the question and nothing can keep a quit from ending.

use std::sync::OnceLock;
use std::time::Duration;

use rune::{AppHandle, Tx};
use troupe_app::{QUIT_FLUSH_SECS, QuitStep, State};

/// What the app's own deadline gets on top, before the quit is forced.
const GRACE: Duration = Duration::from_secs(1);

static APP: OnceLock<AppHandle<State>> = OnceLock::new();

pub fn attach(app: AppHandle<State>) {
    let _ = APP.set(app);
}

/// The user asked to quit.
pub fn requested(s: &mut State, tx: &mut Tx) {
    match s.quit_requested(tx) {
        // The tray's Quit comes while the window is hidden.
        QuitStep::Asking => {
            if let Some(app) = APP.get() {
                app.open();
            }
        }
        QuitStep::Leaving => end_in_time(),
    }
}

/// Install and restart, and the switch back: they have asked already.
pub fn after_saves(s: &mut State, tx: &mut Tx) {
    s.quit_after_saves(tx);
    end_in_time();
}

/// The app ends itself in its poll; one that gets no frames is ended here.
fn end_in_time() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs_f64(QUIT_FLUSH_SECS) + GRACE);
        log::warn!("[quit] the app did not end in time; ending it");
        if let Some(app) = APP.get() {
            app.quit();
        }
    });
}
