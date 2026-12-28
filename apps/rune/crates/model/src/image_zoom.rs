//! The image viewer's zoom and pan (OpenCode's `image-zoom.ts`): the picture is fitted inside
//! the stage, never upscaled, and the reader zooms from that fit up to 8 times its own pixels.
//!
//! All points are stage points measured from the stage's centre, so the picture at fit sits at
//! `[0, 0]`. `scale` is relative to the fitted size (1 is fit), `pan` moves the picture's centre.
//! The view keeps the picture covering the stage on an axis it overflows and centred on an axis
//! it fits.

/// The factor Zoom in and Zoom out step by (`STEP = Math.SQRT2`).
pub const STEP: f32 = std::f32::consts::SQRT_2;
/// The largest zoom, as a multiple of the picture's own pixels (800%).
pub const MAX_LEVEL: f32 = 8.0;
/// Room kept around the fitted picture inside the stage (`padding: 12px`).
pub const PAD: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageZoom {
    /// The picture's own size in pixels, once it has decoded.
    natural: [f32; 2],
    /// The stage's size in points, once it has been laid out.
    stage: [f32; 2],
    scale: f32,
    pan: [f32; 2],
}

impl Default for ImageZoom {
    fn default() -> Self {
        ImageZoom { natural: [0.0; 2], stage: [0.0; 2], scale: 1.0, pan: [0.0; 2] }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

impl ImageZoom {
    /// Notes the picture's own size; a different picture starts at fit.
    pub fn set_natural(&mut self, w: f32, h: f32) {
        let next = [finite(w).max(0.0), finite(h).max(0.0)];
        if next != self.natural {
            self.natural = next;
            self.fit();
        }
    }

    /// Notes the stage's size and keeps the view inside it.
    pub fn set_stage(&mut self, w: f32, h: f32) {
        self.stage = [finite(w).max(0.0), finite(h).max(0.0)];
        self.clamp();
    }

    #[must_use]
    pub fn stage(&self) -> [f32; 2] {
        self.stage
    }

    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale
    }

    #[must_use]
    pub fn pan(&self) -> [f32; 2] {
        self.pan
    }

    /// Whether both sizes are known, so the view can zoom.
    #[must_use]
    pub fn measured(&self) -> bool {
        self.natural.iter().chain(&self.stage).all(|v| *v > 0.0)
    }

    /// The fitted size as a share of the picture's own pixels, never above 1 (`fitRatio`).
    #[must_use]
    pub fn fit_ratio(&self) -> f32 {
        if !self.measured() {
            return 1.0;
        }
        let room = [(self.stage[0] - 2.0 * PAD).max(1.0), (self.stage[1] - 2.0 * PAD).max(1.0)];
        (room[0] / self.natural[0]).min(room[1] / self.natural[1]).min(1.0)
    }

    /// The picture's size at fit, in points.
    #[must_use]
    pub fn fitted(&self) -> [f32; 2] {
        let r = self.fit_ratio();
        [self.natural[0] * r, self.natural[1] * r]
    }

    /// The largest `scale`: 800% of the picture's own pixels, and never below fit.
    #[must_use]
    pub fn max_scale(&self) -> f32 {
        (MAX_LEVEL / self.fit_ratio()).max(1.0)
    }

    /// Zoomed past fit (the first Escape and the arrows act on the view then).
    #[must_use]
    pub fn is_zoomed(&self) -> bool {
        self.scale > 1.0 + 1e-3
    }

    #[must_use]
    pub fn can_zoom_in(&self) -> bool {
        self.measured() && self.scale < self.max_scale() - 1e-3
    }

    #[must_use]
    pub fn can_zoom_out(&self) -> bool {
        self.is_zoomed()
    }

    /// The zoom as a whole percentage of the picture's own pixels: a large picture fitted
    /// small reads "68%".
    #[must_use]
    pub fn level(&self) -> u32 {
        (self.scale * self.fit_ratio() * 100.0).round().max(0.0) as u32
    }

    #[must_use]
    pub fn label(&self) -> String {
        format!("{}%", self.level())
    }

    /// Back to fit, centred.
    pub fn fit(&mut self) {
        self.scale = 1.0;
        self.pan = [0.0; 2];
    }

    /// Zooms to `scale` (clamped) keeping the picture point under `at` where it is (`zoomAt`).
    pub fn zoom_at(&mut self, at: [f32; 2], scale: f32) {
        if !self.measured() || !scale.is_finite() {
            return;
        }
        let next = scale.clamp(1.0, self.max_scale());
        let k = next / self.scale;
        self.pan = [at[0] - (at[0] - self.pan[0]) * k, at[1] - (at[1] - self.pan[1]) * k];
        self.scale = next;
        self.clamp();
    }

    /// Zooms by `factor` about `at`.
    pub fn zoom_by(&mut self, at: [f32; 2], factor: f32) {
        self.zoom_at(at, self.scale * factor);
    }

    /// Zoom in (`true`) or out by one [`STEP`] about the stage's centre.
    pub fn step(&mut self, zoom_in: bool) {
        self.zoom_by([0.0; 2], if zoom_in { STEP } else { 1.0 / STEP });
    }

    /// The zoom a double-click goes to (`detailScale`): the picture's own pixels, or twice the
    /// fit when that is barely larger.
    #[must_use]
    pub fn detail_scale(&self) -> f32 {
        let actual = 1.0 / self.fit_ratio();
        if actual >= 1.5 { actual } else { 2.0 }
    }

    /// A double-click: back to fit when zoomed, else in to [`Self::detail_scale`] about `at`.
    pub fn toggle_at(&mut self, at: [f32; 2]) {
        if self.is_zoomed() {
            self.fit();
        } else {
            self.zoom_at(at, self.detail_scale());
        }
    }

    /// Moves the picture by `[dx, dy]`; true when it moved.
    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        self.set_pan([self.pan[0] + finite(dx), self.pan[1] + finite(dy)])
    }

    /// Moves the picture's centre to `pan` (kept inside the stage); true when it moved.
    pub fn set_pan(&mut self, pan: [f32; 2]) -> bool {
        let before = self.pan;
        self.pan = pan;
        self.clamp();
        self.pan != before
    }

    /// Whether `at` lands on the picture as drawn.
    #[must_use]
    pub fn contains(&self, at: [f32; 2]) -> bool {
        let [w, h] = self.fitted();
        let half = [w * self.scale / 2.0, h * self.scale / 2.0];
        (at[0] - self.pan[0]).abs() <= half[0] && (at[1] - self.pan[1]).abs() <= half[1]
    }

    /// `clampView`: centred on an axis the picture fits, covering the stage on one it overflows.
    fn clamp(&mut self) {
        if !self.measured() {
            self.scale = 1.0;
            self.pan = [0.0; 2];
            return;
        }
        self.scale = self.scale.clamp(1.0, self.max_scale());
        let fitted = self.fitted();
        for ((pan, fitted), stage) in self.pan.iter_mut().zip(fitted).zip(self.stage) {
            let slack = (fitted * self.scale - stage) / 2.0;
            *pan = if slack <= 0.0 { 0.0 } else { finite(*pan).clamp(-slack, slack) };
        }
    }
}

#[cfg(test)]
#[path = "image_zoom_tests.rs"]
mod tests;
