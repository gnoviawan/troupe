//! A sheet whose child scrolls itself, with buttons under it, and no height of its own.

use rune::{Cx, El, Env, Runtime, ScrollSpec, col, el};

use super::MobileSheet;
use crate::ThinBar as _;

const WINDOW: (f32, f32) = (390.0, 800.0);

/// A form as many points high as the state says.
fn view(tall: &f32, _cx: &mut Cx<f32>) -> El {
    let t = theme::tokens("termul", true);
    let form = col()
        .key("form")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().h(*tall))
        .thin_bar(t);
    let mut layer = Vec::new();
    MobileSheet::new("job", "Job")
        .open(true)
        .fill()
        .child(col().w_full().shrink().min_h(0.0).child(form).child(el().key("buttons").w_full().h(44.0)))
        .on_close(|_: &mut f32| {})
        .build(t, WINDOW, &mut layer);
    crate::overlay::root(col(), layer)
}

/// The sheet and its buttons, as `[x, y, w, h]`.
fn rects(tall: f32) -> [[f32; 4]; 2] {
    let mut rt = Runtime::new(tall, view, WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.016);
    ["job-sheet", "buttons"].map(|key| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect)
}

#[test]
fn a_filling_sheet_is_as_tall_as_its_child() {
    let [[_, top, _, h], [_, y, _, buttons]] = rects(200.0);
    assert!(h > 200.0 + 44.0 && h < WINDOW.1 * 0.85, "{h} pt for a 200 pt form");
    assert!((top + h - WINDOW.1).abs() < 0.5, "it stands on the window's edge");
    assert!(y >= top + 200.0 && y + buttons <= WINDOW.1, "the buttons are under the whole form, at {y}");
}

#[test]
fn a_filling_sheets_buttons_stay_in_the_window_under_a_long_child() {
    let [[_, top, _, h], [_, y, _, buttons]] = rects(2000.0);
    assert!((h - WINDOW.1 * 0.85).abs() < 0.5, "it stops at its tallest, {h}");
    assert!(y > top && y + buttons <= WINDOW.1, "the buttons are at {y}");
}
