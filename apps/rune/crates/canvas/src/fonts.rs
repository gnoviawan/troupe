//! The fonts document text is laid out with. FigCraft's web bundle embeds its own; a native build
//! starts with none, and then text is neither drawn nor measured (#2881).

use std::sync::{Once, PoisonError};
use std::time::Instant;

/// Adds Troupe's Inter, so text has a font on any machine before a document opens. It covers Latin
/// text; other scripts come from the installed fonts.
pub fn load_inter() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        let mut db = figcraft_text::db().write().unwrap_or_else(PoisonError::into_inner);
        let faces: usize = theme::INTER.iter().map(|file| db.add_bytes(file.to_vec()).len()).sum();
        if faces < theme::INTER.len() {
            log::error!("[canvas] only {faces} of {} Inter fonts loaded", theme::INTER.len());
        }
    });
}

/// Finds the installed fonts on a thread of its own, as FigCraft's desktop app does, then calls
/// `done` so open text is laid out again. FigCraft walks the folders once per process.
pub fn find_installed(done: impl FnOnce() + Send + 'static) {
    let started = Instant::now();
    let find = move || {
        figcraft_text::scan_system_fonts();
        log::info!("[canvas] {} font families after {} ms", figcraft_text::family_names().len(), started.elapsed().as_millis());
        done();
    };
    if let Err(e) = std::thread::Builder::new().name("canvas-fonts".into()).spawn(find) {
        log::error!("[canvas] installed fonts not searched: {e}");
    }
}
