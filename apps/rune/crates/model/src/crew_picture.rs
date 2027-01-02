//! Where a picture of the user's own stands in the square that becomes a teammate's face. The
//! picture can be moved and zoomed, and it always covers the whole square.

/// The side of the square on screen, in points. Every place of a [`Crop`] is in these.
pub const BOX: f32 = 240.0;
pub const MAX_ZOOM: f32 = 4.0;
/// How far an arrow key moves the picture.
pub const ARROW: f32 = 6.0;
/// The largest file that is opened.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    /// The size of the picture, in pixels.
    w: u32,
    h: u32,
    /// 1 when its short side is as long as the square.
    zoom: f32,
    /// The picture's top left corner, from the square's.
    at: [f32; 2],
}

impl Crop {
    /// The middle of the picture, as much of it as the square holds.
    #[must_use]
    pub fn new(w: u32, h: u32) -> Self {
        let mut crop = Self { w: w.max(1), h: h.max(1), zoom: 1.0, at: [0.0; 2] };
        let [drawn_w, drawn_h] = crop.size();
        crop.move_to([(BOX - drawn_w) / 2.0, (BOX - drawn_h) / 2.0]);
        crop
    }

    #[must_use]
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    #[must_use]
    pub fn at(&self) -> [f32; 2] {
        self.at
    }

    /// Points for one pixel of the picture.
    fn scale(&self) -> f32 {
        BOX / self.w.min(self.h) as f32 * self.zoom
    }

    fn size(&self) -> [f32; 2] {
        [self.w as f32 * self.scale(), self.h as f32 * self.scale()]
    }

    /// As near to `at` as the picture still covers the square.
    pub fn move_to(&mut self, at: [f32; 2]) {
        let size = self.size();
        self.at = [0, 1].map(|n| at[n].max(BOX - size[n]).min(0.0));
    }

    pub fn move_by(&mut self, by: [f32; 2]) {
        self.move_to([self.at[0] + by[0], self.at[1] + by[1]]);
    }

    /// Zooms, and what is at `point` of the square stays there as far as it can.
    pub fn zoom_to(&mut self, zoom: f32, point: [f32; 2]) {
        if !zoom.is_finite() {
            return;
        }
        let before = self.scale();
        let under = [0, 1].map(|n| (point[n] - self.at[n]) / before);
        self.zoom = zoom.clamp(1.0, MAX_ZOOM);
        let scale = self.scale();
        self.move_to([0, 1].map(|n| point[n] - under[n] * scale));
    }

    /// The same, about the middle of the square.
    pub fn zoom_in_place(&mut self, zoom: f32) {
        self.zoom_to(zoom, [BOX / 2.0; 2]);
    }

    /// The picture's left, top, width and height in a square of `side` points.
    #[must_use]
    pub fn drawn(&self, side: f32) -> [f32; 4] {
        let [w, h] = self.size();
        [self.at[0], self.at[1], w, h].map(|n| n * side / BOX)
    }

    /// What is in the square: its left, its top and its side, in pixels of the picture.
    #[must_use]
    pub fn square(&self) -> [u32; 3] {
        let short = self.w.min(self.h);
        let side = ((short as f32 / self.zoom).round() as u32).clamp(1, short);
        let from = |at: f32, all: u32| ((-at / self.scale()).round() as u32).min(all - side);
        [from(self.at[0], self.w), from(self.at[1], self.h), side]
    }
}

#[cfg(test)]
#[path = "crew_picture_tests.rs"]
mod tests;
