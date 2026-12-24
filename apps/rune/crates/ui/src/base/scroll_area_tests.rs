//! The thin bar: there while the content overflows, wider under the pointer, over the content
//! rather than beside it, and out of the way of what lies under its edge.

use rune::{Cx, El, Env, Runtime, ScrollSpec, col, el, row};

use super::scroll_area::{THUMB, THUMB_HOVER, ThinBar};

struct S {
    rows: usize,
    pressed: Vec<usize>,
}

/// Rows of 32 in a 340 by 120 viewport, each with a button at the end edge.
fn view(s: &S, _: &mut Cx<S>) -> El {
    let rows = (0..s.rows).map(|n| {
        let button = el().key(format!("button-{n}")).size(20.0, 32.0).on_press(move |s: &mut S| s.pressed.push(n));
        row().key(format!("row-{n}")).w_full().h(32.0).child(el().grow(1.0).h(32.0)).child(button)
    });
    let list = col().key("list").w_full().h(120.0).scroll(ScrollSpec { stick_bottom: false }).child(col().w_full().children(rows));
    col().size(340.0, 120.0).child(list.thin_bar(theme::tokens("termul", true)))
}

fn open(rows: usize) -> Runtime<S> {
    let mut rt = Runtime::new(S { rows, pressed: Vec::new() }, view, (340.0, 120.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

#[test]
fn the_thumb_shows_at_rest_and_widens_under_the_pointer() {
    let mut rt = open(20);
    let near = |a: f32, b: f32| (a - b).abs() < 0.1;
    let [x, y, w, h] = rect(&rt, "thumb");
    assert!(near(w, THUMB) && h >= 24.0, "thin at rest: {w} by {h}");
    assert!(near(x + w, 339.0), "a point in from the edge: {x}");
    assert!(near(rect(&rt, "row-0")[2], 340.0), "the bar takes no room from the rows");

    rt.pointer_move(335.0, y + h / 2.0);
    settle(&mut rt);
    assert!(near(rect(&rt, "thumb")[2], THUMB_HOVER), "wider under the pointer");

    rt.pointer_move(100.0, 60.0);
    settle(&mut rt);
    assert!(near(rect(&rt, "thumb")[2], THUMB), "thin again once the pointer leaves");
}

#[test]
fn a_press_beside_the_thumb_reaches_the_row_under_it() {
    let mut rt = open(20);
    rt.pointer_move(335.0, 110.0);
    settle(&mut rt);
    rt.pointer_down(335.0, 110.0);
    rt.pointer_up(335.0, 110.0);
    settle(&mut rt);
    assert_eq!(rt.state.pressed, vec![3], "the row's own button takes it");
}

#[test]
fn a_list_that_fits_shows_no_thumb() {
    let rt = open(3);
    assert!(rt.presented("thumb").is_none_or(|(r, ..)| r[3] < 0.1), "nothing to scroll, no thumb");
}
