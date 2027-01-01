//! The native window of a chat popped out of the main one (`troupe_app::thread_window`): hidden
//! until its first frame is ready, where the last closed one was, and with the main window's
//! titlebar and macOS menu. The menu bar follows the focused window, so Reload and Close Tab act
//! on the chat in front. It has no shell compositor: a chat shows no canvas editor, and the
//! empty chat's glow, whose slots are the main window's, is left out here.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use model::thread_window::{CASCADE, DEFAULT_HEIGHT, DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH};
use rune::{Titlebar, WindowHandle, WindowOptions, WindowPlacement, WindowSpec};
use troupe_app::State;
use troupe_app::thread_window::native::{ThreadWindow, set_opener};

use crate::window::{self, Frame};
use crate::{menu, paths};

static FRAME_FILE: OnceLock<PathBuf> = OnceLock::new();

/// Lets the app pop chats out; `frame_file` keeps the last one's size and place.
pub fn install(frame_file: &Path) {
    let _ = FRAME_FILE.set(frame_file.to_path_buf());
    set_opener(open);
}

fn open(thread: ThreadWindow) -> WindowHandle {
    let ThreadWindow { key, app, others } = thread;
    let saved = FRAME_FILE.get().and_then(|path| window::load(path));
    let opener = window::handle().and_then(|w| w.placement());
    let taken: Vec<_> = others.iter().filter_map(|w| w.placement()).map(|p| p.position).collect();
    let mut app = app
        .window_options(options(saved.as_ref(), opener.as_ref(), &taken))
        .chrome(window::chrome())
        .on_ready(|w| {
            window::keep_on_screen(w);
            w.show();
            w.focus();
            log::info!("[thread-window] first frame ready; shown");
        })
        .on_close(|s, _| {
            save(s);
            s.thread_window_closed();
        })
        .on_quit(|s, _| save(s));
    if paths::Os::CURRENT == paths::Os::Mac {
        app = app.standard_menus();
        for item in menu::native_items() {
            app = app.menu_item(item);
        }
        app = app.titlebar(ui::shell::mac_titlebar());
    } else {
        app = app.titlebar(Titlebar::new(ui::shell::TOP_ROW));
    }
    rune::open_window(WindowSpec::from_app(key, app))
}

fn save(s: &State) {
    if let Some(path) = FRAME_FILE.get() {
        window::save_to(path, s.thread_window_handle().as_ref());
    }
}

/// Where the window opens: the saved frame, else the default size a step in from the main
/// window. It steps on past the places in `taken`, so it hides no open thread window.
fn options(saved: Option<&Frame>, opener: Option<&WindowPlacement>, taken: &[(i32, i32)]) -> WindowOptions {
    let mut options = WindowOptions::default()
        .visible(false)
        .min_size((MIN_WIDTH as f32, MIN_HEIGHT as f32))
        // As the main window's: Glass shows the desktop through it.
        .transparent(cfg!(target_os = "macos"));
    let scale = opener.map_or(1.0, |p| p.scale);
    let step = ((f64::from(CASCADE) * scale).round() as i32).max(1);
    let free = |(mut x, mut y): (i32, i32)| {
        // Each step leaves every place it passed behind, so this ends.
        while taken.iter().any(|(tx, ty)| (tx - x).abs() < step / 2 && (ty - y).abs() < step / 2) {
            (x, y) = (x + step, y + step);
        }
        (x, y)
    };
    if let Some(frame) = saved {
        options = options.position(free(frame.position)).physical_size(frame.size);
    } else if let Some(main) = opener {
        let (x, y) = main.position;
        let size = |points: i32| (f64::from(points) * scale).round() as u32;
        options = options
            .position(free((x + step, y + step)))
            .physical_size((size(DEFAULT_WIDTH), size(DEFAULT_HEIGHT)));
    }
    options
}

#[cfg(test)]
#[path = "thread_window_tests.rs"]
mod tests;
