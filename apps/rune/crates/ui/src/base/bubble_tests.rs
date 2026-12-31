//! `BubbleReactions` hangs `-bottom-2.5 right-2`: 8 px in from the bubble's trailing edge, its
//! bottom 10 px below the bubble's.

use rune::{Cx, El, Env, Runtime, col};

use super::{Bubble, BubbleAlign, BubbleVariant, bubble_reactions};

struct S {
    align: BubbleAlign,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let bubble = Bubble::new("Ship it.")
        .variant(BubbleVariant::Secondary)
        .align(s.align)
        .reactions(bubble_reactions(t, "2").key("r"))
        .build(t)
        .key("b");
    col().w(400.0).padding(20.0).child(bubble)
}

fn rects(align: BubbleAlign) -> ([f32; 4], [f32; 4]) {
    let mut rt = Runtime::new(S { align }, view, (440.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let find = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("{k}")).rect;
    (find("b"), find("r"))
}

#[test]
fn reactions_hang_8_px_in_from_the_trailing_edge_and_10_px_below() {
    for align in [BubbleAlign::Start, BubbleAlign::End] {
        let (b, r) = rects(align);
        assert!(b[2] < 200.0, "the bubble fits its text: {b:?}");
        assert!((b[0] + b[2] - 8.0 - (r[0] + r[2])).abs() < 0.5, "{align:?}: 8 px from the trailing edge: {b:?} {r:?}");
        assert!((b[1] + b[3] + 10.0 - (r[1] + r[3])).abs() < 0.5, "{align:?}: 10 px below: {b:?} {r:?}");
    }
}

/// A path, a key or a hash has no place to break.
#[test]
fn a_long_word_breaks_inside_the_bubble() {
    let view = |_: &(), _: &mut Cx<()>| {
        let t = theme::tokens("termul", true);
        col().w(300.0).child(Bubble::new("a1b2c3d4".repeat(40)).variant(BubbleVariant::Secondary).build(t).key("b"))
    };
    let mut rt = Runtime::new((), view, (300.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let found = rt.elements();
    let bubble = found.iter().find(|e| e.key.as_deref() == Some("b")).expect("the bubble").rect;
    assert!(bubble[0] >= 0.0 && bubble[2] <= 300.0, "{bubble:?}");
    assert!(bubble[3] > 60.0, "on several lines: {bubble:?}");
}
