//! The handle steps by keyboard, and takes the pointer across a strip wider than its line.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, row};

use super::{KEY_STEP, LABEL, ResizableDirection, key_step, resizable_handle_with, strip_width};
use crate::pointer::sync_coarse;

#[derive(Default)]
struct S {
    coarse: bool,
    width: f32,
    drags: usize,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_coarse(s.coarse);
    let t = theme::tokens("termul", true);
    let handle = resizable_handle_with(
        t,
        ResizableDirection::Horizontal,
        false,
        |s: &mut S, d: &mut rune::Drag, _: &mut rune::Tx| {
            if matches!(d.phase, rune::Phase::Down) {
                s.drags += 1;
            }
        },
        |s: &mut S, d| s.width += d,
    )
    .key("h");
    row().w(200.0).h(100.0).child(rune::el().w(100.0).h_full()).child(handle).child(rune::el().grow(1.0).h_full())
}

fn runtime(coarse: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { coarse, ..S::default() }, view, (200.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn line(rt: &Runtime<S>) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("h")).expect("the handle").rect
}

fn drags(rt: &mut Runtime<S>) -> usize {
    let mut n = 0;
    rt.update(|s, _| n = s.drags);
    n
}

/// Whether a drag from `dx` points right of the line's centre reaches the handle.
fn reaches(coarse: bool, dx: f32) -> bool {
    let mut rt = runtime(coarse);
    let r = line(&rt);
    assert_eq!(r[2], 1.0, "the line draws 1 px and keeps its footprint: {r:?}");
    let (x, y) = (r[0] + 0.5 + dx, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20.0, y);
    rt.pointer_up(x + 20.0, y);
    rt.frame(0.016);
    let hit = drags(&mut rt) == 1;
    sync_coarse(false);
    hit
}

#[test]
fn the_strip_is_8_points_wide_and_16_on_a_coarse_pointer() {
    sync_coarse(false);
    assert_eq!(strip_width(), 8.0);
    sync_coarse(true);
    assert_eq!(strip_width(), 16.0);
    sync_coarse(false);
    assert!(reaches(false, 3.0), "3 pt off the line is inside the 8 pt strip");
    assert!(!reaches(false, 6.0), "6 pt off is outside it");
    assert!(reaches(true, 6.0), "but inside the 16 pt strip on a coarse pointer");
    assert!(!reaches(true, 10.0), "and 10 pt off is outside that");
}

#[test]
fn arrow_keys_step_the_handle_10_points() {
    assert_eq!(key_step(ResizableDirection::Horizontal, &Key::Left), Some(-KEY_STEP));
    assert_eq!(key_step(ResizableDirection::Horizontal, &Key::Right), Some(KEY_STEP));
    assert_eq!(key_step(ResizableDirection::Horizontal, &Key::Up), None);
    assert_eq!(key_step(ResizableDirection::Vertical, &Key::Up), Some(-KEY_STEP));
    assert_eq!(key_step(ResizableDirection::Vertical, &Key::Down), Some(KEY_STEP));
    assert_eq!(key_step(ResizableDirection::Vertical, &Key::Right), None);

    let mut rt = runtime(false);
    rt.update(|_, tx| tx.focus("h".to_owned(), true));
    rt.frame(0.016);
    for k in [Key::Right, Key::Right, Key::Left, Key::Up] {
        rt.key(KeyEvent { key: k, mods: Mods::default() });
        rt.frame(0.016);
    }
    let mut w = 0.0;
    rt.update(|s, _| w = s.width);
    assert_eq!(w, 10.0, "two steps right, one left, ↑ ignored across columns");
}

#[test]
fn arrows_with_a_modifier_are_left_to_shortcuts() {
    let mut rt = runtime(false);
    rt.update(|_, tx| tx.focus("h".to_owned(), true));
    rt.frame(0.016);
    for mods in [Mods { cmd: true, ..Mods::default() }, Mods { shift: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() }, Mods { ctrl: true, ..Mods::default() }] {
        rt.key(KeyEvent { key: Key::Right, mods });
        rt.frame(0.016);
    }
    let mut w = 0.0;
    rt.update(|s, _| w = s.width);
    assert_eq!(w, 0.0, "no chord moves the handle");
}

/// The resize cursor shows over the line and across the strips either side of it, and the line
/// is a named separator.
#[test]
fn the_handle_shows_the_column_resize_cursor_across_its_strip() {
    let mut rt = runtime(false);
    let r = line(&rt);
    for dx in [0.0, 3.0, -3.0] {
        rt.pointer_move(r[0] + 0.5 + dx, r[1] + r[3] / 2.0);
        rt.frame(0.016);
        assert_eq!(rt.cursor(), rune::Cursor::ResizeColumn, "{dx} pt off the line");
    }
    let h = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("h")).expect("the handle");
    assert_eq!((h.role, h.label.as_deref()), ("separator", Some(LABEL)));
}
