//! The empty-chat ASCII glow (`AsciiGlow`).
//!
//! React draws it with WebGPU on a canvas. Rune draws the same two WGSL passes
//! into an `El::effect` slot. The window's compositor paints the slot. Where the
//! GPU path cannot be built, the slot stays empty, as the canvas stays empty
//! when WebGPU is missing.
//!
//! The glow moves while it can be seen ([`Show`]): what hides it stops its pictures and its frames,
//! and a software GPU gets one still picture, as reduced motion does.
//!
//! The slot does not take pointer hits and is hidden from assistive tech.
//! Glyph alpha is [`GLYPH_ALPHA`]. Reduced motion draws one still frame.
//! The slot fades out over 200 ms when it leaves, and at once when motion is reduced.

mod atlas;
mod gpu;
mod shaders;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use rune::{Color, Cycle, El, RenderTier, Spring, SpringPair, Transition, el};

pub use gpu::{Gpu, Prep};

/// Glyph alpha (`GLOW_OPACITY`). The field stays a quiet texture.
pub const GLYPH_ALPHA: f32 = 0.07;
/// About 30 fps. The field moves slowly (`FRAME_MS`).
pub const FRAME_SEC: f32 = 1.0 / 30.0;
/// A time step longer than this is clamped (`createAsciiGlow`).
pub const DT_CAP: f32 = 0.1;
/// Wakes the window for each picture and changes nothing itself: a steady full opacity. The
/// compositor would otherwise have to ask for every frame the screen can show.
const WAKE: Cycle = Cycle { period: 1.0, phase: 0.0, stops: &[(0.0, 1.0), (1.0, 1.0)], still: 1.0, fps: 1.0 / FRAME_SEC };
/// The field texture is this fraction of the slot (`SCENE_SCALE`).
pub const SCENE_SCALE: f32 = 0.25;
/// Device pixels kept under this (`MAX_PIXELS`).
pub const MAX_PIXELS: f32 = 2_400_000.0;
/// Device pixels per point, at most (`Math.min(dpr, 2, …)`).
pub const MAX_DPR: f32 = 2.0;
pub const GLYPHS: &str = " .:;+*oO8@";
pub const CELL_W: u32 = 48;
pub const CELL_H: u32 = 80;
pub const MIPS: usize = 5;

/// Effect marks for glow slots. The canvas editor uses `0x00ca_0000` and up.
const FIRST_MARK: u32 = 0x00c1_0000;

/// How much of the glow there is to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Moving,
    /// One still picture.
    Still,
    /// Something opaque lies over all of it: no new picture and no frames, and it goes on where
    /// it was once it shows again.
    Hidden,
}

struct Slot {
    mark: u32,
    ink: [f32; 3],
    show: Show,
    /// The frame counter when the view last built this slot.
    built: u64,
}

thread_local! {
    static SLOTS: RefCell<BTreeMap<String, Slot>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT: Cell<u32> = const { Cell::new(FIRST_MARK) };
    static FRAME: Cell<u64> = const { Cell::new(1) };
    static TIER: Cell<Option<RenderTier>> = const { Cell::new(None) };
}

/// Notes what draws the window. The app calls it once per build, as it does for reduced motion.
pub fn sync_tier(tier: Option<RenderTier>) {
    TIER.with(|c| c.set(tier));
}

/// What a glow shows that nothing covers: one still picture where the processor draws the window,
/// since a moving one takes whole cores of it (and the web client's CPU canvas shows none).
pub fn uncovered(reduced: bool) -> Show {
    if reduced || TIER.with(Cell::get).is_some_and(RenderTier::is_software) { Show::Still } else { Show::Moving }
}

/// Whether moving glows wake the window with a timer of their own. Until Rune knows what draws the
/// window (and in tests, whose clock plays every wake) they ask for frames instead
/// ([`Gpu::animating`]).
fn timed() -> bool {
    TIER.with(Cell::get) == Some(RenderTier::HardwareGpu)
}

/// One glow the view built this frame, with the rect it was given (`x, y, w, h` points).
pub struct Place {
    pub mark: u32,
    pub rect: [f32; 4],
    pub ink: [f32; 3],
    pub show: Show,
}

/// The backdrop element. `key` is stable for one chat or one launcher.
pub fn backdrop(key: impl Into<String>, ink: Color, show: Show) -> El {
    let key = key.into();
    let mark = retain(&key, [ink.r, ink.g, ink.b], show);
    let exit = if show != Show::Moving {
        Transition::none()
    } else {
        // Enter at full opacity (`initial={false}`). Leave on `--duration-quick`, the close
        // duration (`motion.md`; React's `GLOW_EXIT` is 200 ms, which has no token). A
        // `Transition` runs on springs only, so a critically damped spring of that duration.
        // The motion tokens are the same in every theme, so the default theme's serve.
        let exit = theme::tokens(theme::DEFAULT_FAMILY, false).numbers.duration_quick;
        Transition::asymmetric(Transition::identity(), Transition::opacity())
            .springs(SpringPair::new(Spring::NONE, Spring::new((exit / 1000.0).max(0.001), 0.0)))
    };
    let slot = el()
        .key(key)
        .effect(mark)
        .a11y_hidden()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .transition(exit);
    if show == Show::Moving && timed() { slot.cycle(WAKE) } else { slot }
}

fn retain(key: &str, ink: [f32; 3], show: Show) -> u32 {
    let built = FRAME.with(Cell::get);
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(slot) = slots.get_mut(key) {
            slot.ink = ink;
            slot.show = show;
            slot.built = built;
            return slot.mark;
        }
        let mark = NEXT.with(|n| {
            let mark = n.get();
            n.set(mark.wrapping_add(1).max(FIRST_MARK));
            mark
        });
        slots.insert(
            key.to_owned(),
            Slot {
                mark,
                ink,
                show,
                built,
            },
        );
        mark
    })
}

/// Slots the view built, with the rects `presented` returns. A missing or tiny rect is left out.
pub fn placed(mut presented: impl FnMut(&str) -> Option<[f32; 4]>) -> Vec<Place> {
    SLOTS.with(|slots| {
        slots
            .borrow()
            .iter()
            .filter_map(|(key, slot)| {
                let rect = presented(key)?;
                (rect[2] >= 1.0 && rect[3] >= 1.0).then_some(Place {
                    mark: slot.mark,
                    rect,
                    ink: slot.ink,
                    show: slot.show,
                })
            })
            .collect()
    })
}

/// Drops slots the view no longer builds and that this frame did not paint.
/// Call it at the end of the frame, after the effect hook.
pub fn end_frame(painted: &[u32]) {
    let frame = FRAME.with(Cell::get);
    SLOTS.with(|slots| {
        slots
            .borrow_mut()
            .retain(|_, slot| slot.built == frame || painted.contains(&slot.mark));
    });
    FRAME.with(|c| c.set(frame.wrapping_add(1)));
}

/// Marks still held after [`end_frame`]. The GPU map drops the rest.
pub fn live_marks() -> Vec<u32> {
    SLOTS.with(|slots| slots.borrow().values().map(|s| s.mark).collect())
}

/// Device-pixel size of a slot `css_w` by `css_h` points, at `ppp` device pixels per point.
/// `None` when the slot is empty or the device allows no texture.
pub fn pixel_size(
    css_w: f32,
    css_h: f32,
    ppp: f32,
    max_tex: u32,
) -> Option<([u32; 2], [u32; 2], f32)> {
    if css_w < 1.0 || css_h < 1.0 || max_tex < 1 {
        return None;
    }
    let dpr = if ppp.is_finite() && ppp > 0.0 {
        ppp
    } else {
        1.0
    };
    let fit = (MAX_PIXELS / (css_w * css_h)).sqrt();
    let tex = (max_tex as f32 / css_w).min(max_tex as f32 / css_h);
    let scale = dpr.min(MAX_DPR).min(fit).min(tex);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let w = (css_w * scale).floor().max(1.0) as u32;
    let h = (css_h * scale).floor().max(1.0) as u32;
    let scene = [
        ((w as f32) * SCENE_SCALE).round().max(1.0) as u32,
        ((h as f32) * SCENE_SCALE).round().max(1.0) as u32,
    ];
    Some(([w, h], scene, scale))
}

#[cfg(test)]
mod tests;
