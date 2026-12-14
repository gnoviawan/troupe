//! The outline footer's read progress, which follows the editor's scroll as `use-scroll-progress.ts`
//! does: `readScrollProgress` reads `scrollTop / (scrollHeight - clientHeight)`, rounded to a
//! percent, and the footer hides when the document fits (a range of 1 px or less).
//!
//! The scroll viewport reports its offset to [`Progress::observe`] (`El::on_scroll_offset`).
//! The percent text and the bar are live, so they move with the scroll without rebuilding the
//! view. Whether the footer shows at all is read when the view is built.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Color, LineCap, LiveShape, LiveText, ScrollPos, Shape};

/// The bar's size (`OutlineFooter`'s 56 x 3 track).
pub(super) const BAR_W: f32 = 56.0;
pub(super) const BAR_H: f32 = 3.0;

/// The viewport's last scroll offset, and the footer's live text and bar.
#[derive(Clone, Debug)]
pub struct Progress {
    seen: Rc<Cell<Option<(f32, f32)>>>,
    pub(super) label: LiveText,
    pub(super) bar: LiveShape,
}

impl Default for Progress {
    fn default() -> Self {
        Self { seen: Rc::new(Cell::new(None)), label: LiveText::new("0% read"), bar: LiveShape::default() }
    }
}

/// `readScrollProgress`: the percent read, or None when the document fits.
#[must_use]
pub fn percent(offset: f32, range: f32) -> Option<u32> {
    (range > 1.0).then(|| ((offset / range).clamp(0.0, 1.0) * 100.0).round() as u32)
}

impl Progress {
    /// A scroll viewport's offset and range (`ScrollPos::max`). Moves the footer's text and bar.
    pub fn observe(&self, offset: f32, range: f32, fill: Color) {
        self.seen.set(Some((offset, range)));
        self.paint(fill);
    }

    /// The hook to install on the scroll viewport with `El::on_scroll_offset`.
    pub(super) fn hook(&self, fill: Color) -> impl Fn(ScrollPos) + 'static {
        let progress = self.clone();
        move |at: ScrollPos| progress.observe(at.offset[1], at.max[1], fill)
    }

    /// The percent read, or None when the viewport has not reported yet or the document fits.
    #[must_use]
    pub fn read(&self) -> Option<u32> {
        self.seen.get().and_then(|(offset, range)| percent(offset, range))
    }

    /// Whether the footer shows: the document scrolls, or the viewport has not measured it yet.
    #[must_use]
    pub fn shows(&self) -> bool {
        self.seen.get().is_none() || self.read().is_some()
    }

    /// Puts the live text and bar at the last offset seen.
    pub(super) fn paint(&self, fill: Color) {
        let p = self.read().unwrap_or(0);
        self.label.set(format!("{p}% read"));
        let end = BAR_W * p as f32 / 100.0;
        self.bar.set(if p == 0 {
            Shape::new()
        } else {
            Shape::new().line([BAR_H / 2.0, BAR_H / 2.0], [end.max(BAR_H / 2.0), BAR_H / 2.0], BAR_H, LineCap::Round, fill)
        });
    }
}
