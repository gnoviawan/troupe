//! Motion: one tile per duration and easing pair the product uses, named after what uses it
//! (`docs/design/motion.md`). A press moves the dot to the other end on that curve; nothing
//! loops, so the page can be judged, and a press still plays under reduced motion.

use rune::{Anim, Curve, El, Easing, Tx, col, el, row, text};
use theme::Tokens;
use ui::type_::{MONO_XS, TEXT_XS};

use super::caption;
use crate::{Ctx, State};

const TRACK: f32 = 220.0;
const DOT: f32 = 16.0;

/// (who uses it, duration token, its ms, easing token, its curve)
fn pairs(t: &Tokens) -> [(&'static str, &'static str, f32, &'static str, [f32; 4]); 6] {
    let n = &t.numbers;
    let e = &t.easings;
    [
        ("Hover, press, closes", "duration-quick", n.duration_quick, "ease-out", e.ease_out),
        ("Menu and popover opens", "duration-fast", n.duration_fast, "ease-smooth-out", e.ease_smooth_out),
        ("Chat collapse", "acc-expand", n.acc_expand, "acc-ease", e.acc_ease),
        ("Something on screen moving", "duration-slow", n.duration_slow, "ease-in-out", e.ease_in_out),
        ("Sheets (they run 300 ms; no token)", "duration-medium", n.duration_medium, "ease-drawer", e.ease_drawer),
        ("Blue dot pop", "duration-fast", n.duration_fast, "ease-bounce", e.ease_bounce),
    ]
}

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let mut grid = row().w_full().flex_wrap().gap(16.0);
    for (i, (who, dur_name, ms, ease_name, curve)) in pairs(t).into_iter().enumerate() {
        let bit = 1u32 << i;
        let at_end = c.s.motion_tiles & bit != 0;
        let [x1, y1, x2, y2] = curve;
        let track = row()
            .w(TRACK)
            .h(28.0)
            .px(6.0)
            .items_center()
            .radius(14.0)
            .fill(k.muted)
            .child(el().key(format!("motion-dot-{i}")).w(DOT).h(DOT).ml(if at_end { TRACK - DOT - 12.0 } else { 0.0 }).radius(DOT / 2.0).fill(k.primary_fill));
        grid = grid.child(
            col()
                .key(format!("motion-tile-{i}"))
                .role("button")
                .label(format!("Play {who}"))
                .w(TRACK + 32.0)
                .padding(16.0)
                .gap(10.0)
                .radius(12.0)
                .border(1.0, k.border)
                .hover(k.row_hover)
                .focusable(true)
                .child(text(who).font(TEXT_XS).color(k.foreground).wrap())
                .child(track)
                .child(text(format!("{dur_name} {ms} ms · {ease_name}")).font(MONO_XS).color(k.muted_foreground).wrap())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.motion_curve(Anim::new(Curve::tween((ms / 1000.0).max(0.001), Easing::cubic(x1, y1, x2, y2))));
                    s.motion_tiles ^= bit;
                }),
        );
    }
    col().w_full().gap(12.0).child(grid).child(caption(
        t,
        "Each press runs the dot's layout change on the tile's curve, as plan.rs runs a disclosure. Exits are faster than entrances in the product; a tile plays the same curve both ways.",
    ))
}
