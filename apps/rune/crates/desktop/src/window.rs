//! The window: 1200x800 by default, 800x600 at least, hidden until its first frame is ready,
//! the overlay title bar with the traffic lights centred on the top row on macOS, no native title bar on
//! Windows (the shell's top row is the titlebar, with the caption buttons over the tool strip's
//! top, `App::titlebar` in `main.rs`), and the frame saved on close and quit and restored at the
//! next launch (`window.json`, physical pixels). Wayland hides window placement, so nothing is
//! saved there.

use std::path::Path;
use std::sync::Mutex;

use rune::{Chrome, WindowHandle, WindowOptions};
use serde::{Deserialize, Serialize};

pub const DEFAULT_SIZE: (f32, f32) = (1200.0, 800.0);
pub const MIN_SIZE: (f32, f32) = (800.0, 600.0);
/// Where the traffic lights sit: Rune takes `y` as the close button's top, where the Tauri
/// app's `trafficLightPosition` y of 24 is tao's offset, so the two values differ.
pub const TRAFFIC_LIGHTS: (f32, f32) = ui::shell::TRAFFIC_LIGHTS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The frame's top-left.
    pub position: (i32, i32),
    /// The content size in physical pixels.
    pub size: (u32, u32),
    pub maximized: bool,
}

impl Frame {
    /// A frame worth restoring: positive, and not absurdly far off any display.
    fn sane(&self) -> bool {
        let (w, h) = self.size;
        let (x, y) = self.position;
        let on_desktop = x.abs() < 100_000 && y.abs() < 100_000;
        (100..=30_000).contains(&w) && (100..=30_000).contains(&h) && on_desktop
    }

    /// The frame to restore from the window's placement. A maximized, minimized or
    /// full-screen window reports that frame, not the one it returns to: the system's record
    /// of that (Windows) wins, else the frame saved before (`previous`) with the new state.
    pub fn of(placement: &rune::WindowPlacement, previous: Option<Frame>) -> Option<Frame> {
        let maximized = placement.maximized;
        if let Some((position, size)) = placement.restore {
            return Some(Frame { position, size, maximized });
        }
        if maximized || placement.minimized || placement.full_screen {
            return previous.map(|f| Frame { maximized, ..f });
        }
        Some(Frame { position: placement.position, size: placement.content_size, maximized })
    }
}

/// Whether a window at `placement` shows too little of itself on its display to be grabbed:
/// a frame saved on a monitor that is gone. The display is the one Rune reports the window
/// on, or the primary one when it overlaps none.
pub fn off_screen(placement: &rune::WindowPlacement) -> bool {
    const VISIBLE: i64 = 64;
    let Some(((dx, dy), (dw, dh))) = placement.display else { return false };
    let (x, y) = placement.position;
    let (w, h) = placement.content_size;
    let overlap = |a: i32, len_a: u32, b: i32, len_b: u32| {
        let start = i64::from(a.max(b));
        let end = (i64::from(a) + i64::from(len_a)).min(i64::from(b) + i64::from(len_b));
        end - start
    };
    overlap(x, w, dx, dw) < VISIBLE || overlap(y, h, dy, dh) < VISIBLE
}

/// Where `placement` has to go so all of it is in reach on its display: at most the work area's
/// size (without the taskbar and the Dock) and inside it, the title bar with its buttons too.
/// None when it fits already, or when the system placed it (maximized, full screen).
pub fn fitted(placement: &rune::WindowPlacement) -> Option<((i32, i32), (u32, u32))> {
    if placement.maximized || placement.minimized || placement.full_screen {
        return None;
    }
    let ((ax, ay), (aw, ah)) = placement.work_area.or(placement.display)?;
    let (x, y) = placement.position;
    // The frame around the content: Windows counts an unseen border at the sides, which may
    // stay outside; the title bar above may not.
    let (left, top) = (placement.content_position.0 - x, (placement.content_position.1 - y).max(0));
    let (aw, ah) = (i32::try_from(aw).ok()?, i32::try_from(ah).ok()?);
    let (w, h) = placement.content_size;
    let (w, h) = (i32::try_from(w).ok()?.min(aw), i32::try_from(h).ok()?.min(ah - top).max(1));
    let position = ((x + left).clamp(ax, ax + aw - w) - left, y.clamp(ay, (ay + ah - h - top).max(ay)));
    let size = (w.unsigned_abs(), h.unsigned_abs());
    (position != placement.position || size != placement.content_size).then_some((position, size))
}

/// Brings a window whose restored frame lies outside its display back: centred when next to
/// nothing of it shows, else moved and shrunk just enough. Call once it exists.
pub fn keep_on_screen(window: &WindowHandle) {
    let Some(placement) = window.placement() else { return };
    let Some((position, size)) = fitted(&placement) else { return };
    if size != placement.content_size {
        log::info!("[window] saved frame of {:?} is larger than the screen; shrinking to {size:?}", placement.content_size);
        window.resize_instant(((f64::from(size.0) / placement.scale) as f32, (f64::from(size.1) / placement.scale) as f32));
    }
    if off_screen(&placement) {
        log::info!("[window] saved frame at {:?} is off screen; centring", placement.position);
        window.center();
    } else {
        log::info!("[window] saved frame at {:?} reaches outside the screen; moving to {position:?}", placement.position);
        window.set_position(position);
    }
}

pub fn load(path: &Path) -> Option<Frame> {
    let text = std::fs::read_to_string(path).ok()?;
    let frame: Frame = serde_json::from_str(&text).ok()?;
    if frame.sane() {
        Some(frame)
    } else {
        log::warn!("[window] ignoring an unusable saved frame {frame:?}");
        None
    }
}

/// The options the window opens with: hidden, at its minimum, and where `saved` was.
pub fn options(saved: Option<&Frame>) -> WindowOptions {
    let mut options = WindowOptions::default()
        .visible(false)
        .min_size(MIN_SIZE)
        // The macOS window is transparent, as `tauri.macos.conf.json` is, so the sidebar
        // material can show the desktop. The shell paints an opaque fill everywhere else.
        .transparent(cfg!(target_os = "macos"));
    if let Some(f) = saved {
        options = options.position(f.position).physical_size(f.size);
    }
    options
}

pub fn chrome() -> Chrome {
    Chrome { full_size_content: true, traffic_lights: Some(TRAFFIC_LIGHTS), drag_regions: true }
}

/// The window, once it exists: the close and quit hooks read its placement from here.
static WINDOW: Mutex<Option<WindowHandle>> = Mutex::new(None);
static FRAME_FILE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

pub fn track(path: &Path) {
    *FRAME_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.to_path_buf());
}

pub fn created(window: &WindowHandle) {
    *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(window.clone());
}

pub fn handle() -> Option<WindowHandle> {
    WINDOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Saves where the window is. Call on the UI thread (the close and quit hooks).
pub fn save() {
    let Some(path) = FRAME_FILE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    save_to(&path, handle().as_ref());
}

/// Saves `window`'s frame at `path`.
pub fn save_to(path: &Path, window: Option<&WindowHandle>) {
    let Some(placement) = window.and_then(WindowHandle::placement) else {
        log::debug!("[window] no placement to save");
        return;
    };
    let Some(frame) = Frame::of(&placement, load(path)) else { return };
    match serde_json::to_vec_pretty(&frame).map_err(std::io::Error::other).and_then(|json| {
        crate::launcher::record::write_private(path, &json)
    }) {
        Ok(()) => log::info!("[window] saved frame {frame:?}"),
        Err(e) => log::warn!("[window] cannot save the frame: {e}"),
    }
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
