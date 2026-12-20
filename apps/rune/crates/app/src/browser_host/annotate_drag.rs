//! The box a box-drawing annotation tool drags, drawn by the pane itself so it follows the
//! pointer. The page overlay's box only moves once a forwarded move has gone through the host,
//! Chromium and a screencast frame, so the pane tells the overlay to hide it
//! (`set_host_drag_box`) and keeps the overlay's gesture and this one in step.

use model::browser::{AnnotateTool, BrowserTab};
use serde_json::Value;

use crate::State;

/// A box tool's drag in the surface's own points: where the press landed and where the
/// pointer is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnnotateDrag {
    pub start: (f32, f32),
    pub now: (f32, f32),
}

impl AnnotateDrag {
    /// `[x, y, w, h]` of the box between the two corners, whichever way the drag went.
    pub fn rect(self) -> [f32; 4] {
        let ((x0, y0), (x1, y1)) = (self.start, self.now);
        [x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()]
    }
}

/// Whether a drag on `tab` draws a box, as the page overlay decides: the screenshot-area tool
/// always does, the rectangle tool unless pins are hidden.
pub(super) fn draws_drag_box(tab: &BrowserTab) -> bool {
    tab.annotate_mode
        && match tab.annotate_tool {
            AnnotateTool::ScreenshotArea => true,
            AnnotateTool::Rectangle => !tab.pins_hidden,
            AnnotateTool::Comment | AnnotateTool::Ruler => false,
        }
}

enum DragStep {
    Press((f32, f32)),
    Move((f32, f32)),
    Release,
}

/// What a forwarded pointer or touch event does to a drag. Only the primary button starts
/// one, as in the page overlay.
fn drag_step(event: &Value) -> Option<DragStep> {
    let at = |p: &Value| Some((p.get("x")?.as_f64()? as f32, p.get("y")?.as_f64()? as f32));
    let touch = || event.get("points")?.get(0);
    let kind = event.get("kind")?.as_str()?;
    let action = event.get("action")?.as_str()?;
    match (kind, action) {
        ("pointer", "down") if event.get("button").and_then(Value::as_str) == Some("left") => {
            at(event).map(DragStep::Press)
        }
        ("pointer", "move") => at(event).map(DragStep::Move),
        ("touch", "start") => at(touch()?).map(DragStep::Press),
        ("touch", "move") => at(touch()?).map(DragStep::Move),
        ("pointer", "up") | ("touch", "end" | "cancel") => Some(DragStep::Release),
        _ => None,
    }
}

impl State {
    /// Moves the pane's drag box with an event forwarded to the page.
    pub(super) fn browser_track_annotate_drag(&mut self, tab_id: &str, event: &Value) {
        let Some(step) = drag_step(event) else {
            return;
        };
        let draws = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(draws_drag_box);
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        rt.annotate_drag = match (step, rt.annotate_drag) {
            (DragStep::Press(at), _) if draws => Some(AnnotateDrag { start: at, now: at }),
            (DragStep::Move(at), Some(drag)) => Some(AnnotateDrag { now: at, ..drag }),
            _ => None,
        };
        if let Some(drag) = rt.annotate_drag {
            rt.drag_box.set(drag.rect());
        }
    }

    /// Drops the pane's drag box when the page's own gesture ends without a release: a tool
    /// change, leaving annotate mode, or the document going away.
    pub(super) fn browser_cancel_annotate_drag(&mut self, tab_id: &str) {
        if let Some(rt) = self.browser.panes.get_mut(tab_id) {
            rt.annotate_drag = None;
        }
    }
}
