//! A Mermaid diagram's pan and zoom (Streamdown's `PanZoom`, as `chat-agent-prose.tsx` turns it
//! on with `controls.mermaid.panZoom`): Zoom in and Zoom out step by 0.1 between the smaller of
//! 0.1 and the fit and 3; a wheel turn steps the same way; a drag pans; Reset zoom and pan
//! goes back to the fit, centred. Until the reader touches it, the view follows its fit.

/// The smallest zoom the controls reach, unless the fit is smaller still (`minZoom: 0.1`).
pub const MIN_ZOOM: f32 = 0.1;
/// The largest zoom (`maxZoom: 3`).
pub const MAX_ZOOM: f32 = 3.0;
/// One press of Zoom in or Zoom out, or one wheel event (`zoomStep: 0.1`).
pub const ZOOM_STEP: f32 = 0.1;

/// What the reader did to a diagram's view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ZoomIn,
    ZoomOut,
    /// Reset zoom and pan.
    Reset,
    /// A wheel event: `dy` is how far it moves content down (Rune's sign, the browser's
    /// `deltaY` turned around).
    Wheel { dy: f32 },
    /// A press on the diagram that may become a pan.
    Grab,
    /// The pointer's travel since the press.
    Drag { dx: f32, dy: f32 },
    /// The press let go (or was cancelled).
    Release,
}

/// One diagram's view: `zoom` scales it about its centre, `pan` moves it in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanZoom {
    pub zoom: f32,
    pub pan: [f32; 2],
    /// The zoom that fits the diagram in its viewport.
    fit: f32,
    /// The reader zoomed or panned: a new fit no longer moves the view.
    touched: bool,
    /// The pan when the current press began.
    grab: Option<[f32; 2]>,
}

impl Default for PanZoom {
    fn default() -> PanZoom {
        PanZoom::fitted(1.0)
    }
}

impl PanZoom {
    /// A view at `fit`, centred.
    #[must_use]
    pub fn fitted(fit: f32) -> PanZoom {
        let fit = sane_fit(fit);
        PanZoom { zoom: fit, pan: [0.0, 0.0], fit, touched: false, grab: None }
    }

    #[must_use]
    pub fn fit(&self) -> f32 {
        self.fit
    }

    /// The lower bound: 0.1, or the fit when the fit is smaller.
    #[must_use]
    pub fn min_zoom(&self) -> f32 {
        MIN_ZOOM.min(self.fit)
    }

    /// Zoom in is enabled below the largest zoom.
    #[must_use]
    pub fn can_zoom_in(&self) -> bool {
        self.zoom < MAX_ZOOM
    }

    /// Zoom out is enabled above the lower bound.
    #[must_use]
    pub fn can_zoom_out(&self) -> bool {
        self.zoom > self.min_zoom()
    }

    /// Whether a press holds the diagram (the cursor is `grabbing`).
    #[must_use]
    pub fn panning(&self) -> bool {
        self.grab.is_some()
    }

    /// A new fit (the viewport or the diagram changed size): an untouched view follows it.
    pub fn set_fit(&mut self, fit: f32) {
        self.fit = sane_fit(fit);
        if !self.touched {
            self.zoom = self.fit;
            self.pan = [0.0, 0.0];
        }
    }

    /// Applies `action`; true when the view changed.
    pub fn apply(&mut self, action: Action) -> bool {
        let before = *self;
        match action {
            Action::ZoomIn => self.zoom_by(ZOOM_STEP),
            Action::ZoomOut => self.zoom_by(-ZOOM_STEP),
            // `deltaY > 0 ? -step : step`: content moving up (a browser's positive deltaY)
            // zooms out; anything else zooms in.
            Action::Wheel { dy } => self.zoom_by(if dy < 0.0 { -ZOOM_STEP } else { ZOOM_STEP }),
            Action::Reset => {
                self.zoom = self.fit;
                self.pan = [0.0, 0.0];
                self.touched = false;
            }
            Action::Grab => {
                self.grab = Some(self.pan);
                // A press is a touch even if the hand never moves: the view stops following
                // a new fit, as Streamdown's `onPointerDown` marks it touched.
                self.touched = true;
            }
            Action::Drag { dx, dy } => {
                if let Some([x, y]) = self.grab
                    && dx.is_finite()
                    && dy.is_finite()
                {
                    self.pan = [x + dx, y + dy];
                    self.touched |= dx != 0.0 || dy != 0.0;
                }
            }
            Action::Release => self.grab = None,
        }
        *self != before
    }

    fn zoom_by(&mut self, delta: f32) {
        // A fit that grew past a reader's zoom leaves it under the floor: Zoom out stays put
        // rather than clamp it up.
        if delta < 0.0 && !self.can_zoom_out() {
            return;
        }
        // Snap only at the bound we are approaching, so accumulated f32 error does not
        // leave a zoom button enabled for one more step. Intermediate zoom stays unrounded.
        const BOUND_TOLERANCE: f32 = 16.0 * f32::EPSILON;
        let min = self.min_zoom();
        let next = self.zoom + delta;
        self.zoom = if delta > 0.0 && next >= MAX_ZOOM - BOUND_TOLERANCE {
            MAX_ZOOM
        } else if delta < 0.0 && next <= min + BOUND_TOLERANCE {
            min
        } else {
            next.clamp(min, MAX_ZOOM)
        };
        self.touched = true;
    }
}

/// The fit as `PanZoom` takes it: positive and at most 1 (a diagram never grows past its
/// size to fit); anything else is 1.
fn sane_fit(fit: f32) -> f32 {
    if fit.is_finite() && fit > 0.0 { fit.min(1.0) } else { 1.0 }
}

#[cfg(test)]
#[path = "diagram_view_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "diagram_view_props_tests.rs"]
mod props_tests;
