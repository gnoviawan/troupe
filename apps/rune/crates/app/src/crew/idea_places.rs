//! Where the rows of "Ideas from your crew" stand. Start asks nothing and has no Undo, so a row
//! must not slide under a finger or a pointer that aimed at another one: an answered row keeps
//! its height, rows leave only while nobody is at the list, and Start takes no press from a row
//! that has only just come to its place.

use std::collections::BTreeMap;

/// How long after the last touch in the list its rows stay, in seconds. A finger has no hover.
pub(crate) const TOUCH_SECS: f64 = 10.0;
/// How long after its row moved Start takes no press, in seconds.
pub(crate) const MOVED_SECS: f64 = 0.5;
/// Layout reports a move of half a point, so two readings of one still row differ by less.
const STILL: f32 = 2.0;

struct Spot {
    /// From the page's date line, which scrolls with the row: a scroll moves nothing.
    top: f32,
    height: f32,
    /// When the row came to this place.
    at: f64,
}

/// Every time is on the app's clock.
#[derive(Default)]
pub(crate) struct IdeaPlaces {
    page: f32,
    rows: BTreeMap<String, Spot>,
    hovered: bool,
    /// The keyboard's focus is in the list.
    focused: bool,
    /// When the last press on the page went down.
    pressed: Option<f64>,
    /// The last press on the page was a finger's. Its place stays behind as a hover.
    finger: bool,
    touched: Option<f64>,
}

impl IdeaPlaces {
    /// The page's date line was laid out at `y`. When it moves after a touch, the finger or the
    /// throw it ended with is scrolling.
    pub fn page_at(&mut self, y: f32, now: f64) {
        if self.touched.is_some() && (self.page - y).abs() > STILL {
            self.touched = Some(now);
        }
        self.page = y;
    }

    /// An idea's row was laid out at `y`.
    pub fn row_at(&mut self, id: &str, y: f32, height: f32, now: f64) {
        let top = y - self.page;
        match self.rows.get_mut(id) {
            Some(spot) => {
                spot.height = height;
                if (spot.top - top).abs() > STILL {
                    spot.top = top;
                    spot.at = now;
                }
            }
            None => {
                self.rows.insert(id.to_owned(), Spot { top, height, at: now });
            }
        }
    }

    /// Whether this idea had a row on screen since Today was opened.
    pub fn seen(&self, id: &str) -> bool {
        self.rows.contains_key(id)
    }

    /// The height its row had.
    pub fn height(&self, id: &str) -> Option<f32> {
        self.rows.get(id).map(|spot| spot.height)
    }

    /// An idea's row stands again where a line stood, with other buttons under the pointer.
    pub fn back(&mut self, id: &str, now: f64) {
        if let Some(spot) = self.rows.get_mut(id) {
            spot.at = now;
        }
    }

    /// Whether the last press went down before its row had stood there for half a second, so
    /// that it may be meant for something else.
    pub fn just_moved(&self, id: &str) -> bool {
        let spot = self.rows.get(id).zip(self.pressed);
        spot.is_some_and(|(spot, pressed)| pressed < spot.at + MOVED_SECS)
    }

    /// Whether the pointer rests on the list, and whether the keyboard's focus is in it.
    pub fn at_list(&mut self, hovered: bool, focused: bool) {
        self.hovered = hovered;
        self.focused = focused;
    }

    /// A press went down on the page, `inside` the list or not.
    pub fn press(&mut self, finger: bool, inside: bool, now: f64) {
        self.finger = finger;
        self.pressed = Some(now);
        if finger && inside {
            self.touched = Some(now);
        }
    }

    /// Whether someone is at the list, so no row may leave its place.
    pub fn held(&self, now: f64) -> bool {
        self.focused || (self.hovered && !self.finger) || self.touch_ends(now).is_some()
    }

    /// When the last touch stops holding the rows, if it still does.
    pub fn touch_ends(&self, now: f64) -> Option<f64> {
        self.touched.map(|at| at + TOUCH_SECS).filter(|end| *end > now)
    }

    pub fn forget(&mut self, id: &str) {
        self.rows.remove(id);
    }

    /// Keep the places of these ideas only.
    pub fn keep(&mut self, ids: &[String]) {
        self.rows.retain(|id, _| ids.contains(id));
    }
}
