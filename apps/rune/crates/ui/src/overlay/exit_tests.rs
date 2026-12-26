//! A closing overlay leaves on its own preset, not on Rune's default fade.

use rune::{Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;

#[derive(Default)]
struct S {
    overlays: Overlays,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    Dialog::new("rename", "Rename session")
        .open(s.overlays.is_open("rename"))
        .on_close(|s: &mut S| {
            s.overlays.close("rename");
        })
        .build(t, &mut layer);
    Sheet::new("details", "Details")
        .open(s.overlays.is_open("details"))
        .on_close(|s: &mut S| {
            s.overlays.close("details");
        })
        .build(t, &mut layer);
    Sheet::new("pane", "Pane")
        .pane(384.0)
        .open(s.overlays.is_open("pane"))
        .on_close(|s: &mut S| {
            s.overlays.close("pane");
        })
        .build(t, &mut layer);
    root(col(), layer)
}

/// `name` open and at rest.
fn open(name: &'static str) -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| s.overlays.open(name));
    for _ in 0..40 {
        rt.frame(0.016);
    }
    rt
}

/// The element keyed `key`, leaving or not.
fn drawn(rt: &Runtime<S>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
}

fn escape(rt: &mut Runtime<S>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

#[test]
fn a_dialog_shrinks_away_in_140_ms() {
    let mut rt = open("rename");
    assert_eq!(drawn(&rt, "rename-layer").expect("the dialog is open").scale, 1.0);
    escape(&mut rt);
    let leaving = drawn(&rt, "rename-layer").expect("it is still leaving after 64 ms");
    assert!(leaving.exiting);
    assert!(leaving.scale < 1.0, "it shrinks as it fades, at {}", leaving.scale);
    for _ in 0..7 {
        rt.frame(0.016);
    }
    assert!(drawn(&rt, "rename-layer").is_none(), "gone by 176 ms");
}

#[test]
fn a_side_sheet_slides_back_out_of_its_edge() {
    for name in ["details", "pane"] {
        slides_back_out(name);
    }
}

fn slides_back_out(name: &'static str) {
    let key = format!("{name}-dialog");
    let mut rt = open(name);
    let rest = drawn(&rt, &key).expect("the sheet is open").rect;
    assert_eq!(rest[0] + rest[2], 800.0, "it sits on the right edge");
    assert_eq!(rest[3], 600.0, "it is as tall as the window");
    escape(&mut rt);
    let leaving = drawn(&rt, &key).expect("it is still leaving after 64 ms");
    assert!(leaving.exiting);
    assert!(leaving.rect[0] > rest[0], "it moves right, from {} to {}", rest[0], leaving.rect[0]);
}
