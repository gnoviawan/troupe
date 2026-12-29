//! The toast stack's placement, close button and lifetimes.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;

const W: f32 = 1280.0;
const H: f32 = 800.0;

struct S {
    toasts: Toasts,
    /// `[right, bottom]` for `build_stacked_at`; None builds with `build_stacked`.
    inset: Option<[f32; 2]>,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let close = |id: u64| -> Box<dyn Fn(&mut S)> { Box::new(move |s: &mut S| s.toasts.dismiss(id)) };
    let region = match s.inset {
        Some(inset) => s.toasts.build_stacked_at(t, true, inset, close, |_| None, |_| None),
        None => s.toasts.build_stacked(t, true, close, |_| None, |_| None),
    };
    crate::overlay::root(col(), vec![region])
}

fn runtime(inset: Option<[f32; 2]>, kind: ToastKind) -> Runtime<S> {
    let mut toasts = Toasts::default();
    toasts.push(0.0, kind, "Failed to push: Error: Not on a branch (detached HEAD); cannot push", None);
    let mut rt = Runtime::new(S { toasts, inset }, view, (W, H), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);
    rt
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn the_stack_sits_inside_the_window_one_inset_from_its_corner() {
    let rt = runtime(None, ToastKind::Error);
    let [x, y, w, h] = rect(&rt, "toaster");
    assert!(x >= 0.0 && y >= 0.0, "inside the window: {:?}", [x, y, w, h]);
    assert!((W - (x + w) - INSET).abs() < 0.5, "16 in from the right edge: {:?}", [x, y, w, h]);
    assert!((H - (y + h) - INSET).abs() < 0.5, "16 up from the bottom edge: {:?}", [x, y, w, h]);
    let [cx, cy, cw, ch] = rect(&rt, "toast1");
    assert!(cx >= x && cy >= y && cx + cw <= x + w + 0.5 && cy + ch <= y + h + 0.5, "the card stays in the region");
}

#[test]
fn an_inset_moves_the_stack_by_exactly_that_much() {
    // The app clears the 44 px tool strip and a docked composer this way.
    let rt = runtime(Some([60.0, 140.0]), ToastKind::Message);
    let [x, y, w, h] = rect(&rt, "toaster");
    assert!((W - (x + w) - 60.0).abs() < 0.5, "{:?}", [x, y, w, h]);
    assert!((H - (y + h) - 140.0).abs() < 0.5, "{:?}", [x, y, w, h]);
}

#[test]
fn the_close_button_is_a_28_point_focusable_ghost_button_in_the_card() {
    let mut rt = runtime(None, ToastKind::Message);
    let close = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("close") && !e.exiting).expect("the close button");
    assert!(close.rect[2] >= 28.0 && close.rect[3] >= 28.0, "at least 28 points: {:?}", close.rect);
    assert!(close.focusable, "Tab reaches it");
    assert_eq!(close.role, "button");
    assert_eq!(close.label.as_deref(), Some("Close toast"));
    let [cx, cy, cw, ch] = rect(&rt, "toast1");
    let [bx, by, bw, bh] = close.rect;
    assert!(bx >= cx && by >= cy && bx + bw <= cx + cw && by + bh <= cy + ch, "inside the card, not hanging off its corner");
    let (x, y) = rt.find("close").expect("the close button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.1);
    assert!(rt.state.toasts.visible().is_empty(), "a press closes the toast");
}

#[test]
fn errors_and_toasts_with_an_action_stay_long_enough_to_read() {
    let mut toasts = Toasts::default();
    let plain = toasts.push(0.0, ToastKind::Message, "Copied", None);
    let error = toasts.push(0.0, ToastKind::Error, "Failed to push", Some("Not on a branch (detached HEAD); cannot push"));
    let undo = toasts.push(0.0, ToastKind::Message, "Chat archived", None);
    toasts.action(undo, "Undo");
    let custom = toasts.push(0.0, ToastKind::Message, "Saved to Notes", None);
    toasts.lasts(custom, 2.0, 0.0);
    toasts.action(custom, "Open");
    assert!(toasts.expire(DURATION + 0.1));
    let left: Vec<u64> = toasts.visible().iter().map(|t| t.id).collect();
    assert_eq!(left, [error, undo], "the plain toast leaves at four seconds, the error and the action stay");
    assert!(!toasts.contains(plain) && !toasts.contains(custom), "a time set with lasts stands");
    assert!(!toasts.expire(LONG_DURATION - 0.1));
    assert!(toasts.expire(LONG_DURATION + 0.1));
    assert!(toasts.visible().is_empty());
}

#[test]
fn the_stack_clears_the_tool_strip_and_rises_above_a_docked_composer() {
    let right = INSET + 44.0;
    assert_eq!(inset_clear_of([W, H], right, &[]), [right, INSET], "no composer: the plain inset");
    // The chat composer docked at the bottom of the main column, under the stack.
    let docked = [300.0, 640.0, 900.0, 140.0];
    assert_eq!(inset_clear_of([W, H], right, &[docked]), [right, H - 640.0 + 8.0], "above its top edge");
    // A composer in the middle of an empty chat, or left of the stack's column, stays uncovered
    // without moving it.
    let centred = [300.0, 300.0, 600.0, 120.0];
    let left = [0.0, 640.0, 500.0, 140.0];
    assert_eq!(inset_clear_of([W, H], right, &[centred, left]), [right, INSET]);
    // One that fills the window lifts the stack no higher than the middle.
    assert_eq!(inset_clear_of([W, H], right, &[[0.0, 0.0, W, H]]), [right, H / 2.0]);
}

/// A dialog that a press beside it closes, and a toast with an Undo over it.
struct OverDialog {
    toasts: Toasts,
    open: bool,
    undone: u32,
}

fn over_dialog(s: &OverDialog, _: &mut Cx<OverDialog>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    if s.open {
        let inside = crate::Button::new("Search").build(t).key("inside").on_press(|_: &mut OverDialog| {});
        let dialog = col().key("dialog").absolute(100.0, 100.0).size(300.0, 200.0).child(inside);
        layer.push(crate::overlay::modal(dialog, true, |s: &mut OverDialog| s.open = false));
    }
    let close = |id: u64| -> Box<dyn Fn(&mut OverDialog)> { Box::new(move |s: &mut OverDialog| s.toasts.dismiss(id)) };
    let undo = |_: u64| Some(Box::new(|s: &mut OverDialog| s.undone += 1) as Box<dyn Fn(&mut OverDialog)>);
    layer.push(s.toasts.build_stacked(t, true, close, undo, |_| None).paint_order(1));
    crate::overlay::root(col(), layer)
}

#[test]
fn a_toast_works_over_a_dialog_and_leaves_it_as_it_is() {
    let mut toasts = Toasts::default();
    let id = toasts.push(0.0, ToastKind::Message, "Removed", None);
    toasts.action(id, "Undo");
    let mut rt = Runtime::new(OverDialog { toasts, open: true, undone: 0 }, over_dialog, (W, H), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);
    let press = |rt: &mut Runtime<OverDialog>, (x, y): (f32, f32)| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.1);
    };
    let focused = |rt: &Runtime<OverDialog>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(1.05);
    assert_eq!(focused(&rt).as_deref(), Some("inside"), "Tab stays in the dialog");

    let undo = rt.find("action").expect("the toast's button");
    press(&mut rt, undo);
    assert_eq!((rt.state.undone, rt.state.open), (1, true), "a press on a toast is none beside the dialog");
    assert_eq!(focused(&rt).as_deref(), Some("inside"), "what somebody types still goes there");
    let close = rt.find("close").expect("the cross");
    press(&mut rt, close);
    assert!(rt.state.toasts.visible().is_empty() && rt.state.open);
    press(&mut rt, (20.0, 20.0));
    assert!(!rt.state.open, "beside it, the dialog closes as before");
}
