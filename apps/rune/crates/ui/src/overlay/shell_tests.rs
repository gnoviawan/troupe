//! The one dialog shell: its look, what a press outside does to a typed form, the phone's
//! confirm, and the contrast of what a finger has to find.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, col, text};

use super::*;
use crate::pointer::{TOUCH_TARGET, sync_coarse};
use crate::paint::contrast;

#[derive(Clone, Copy, PartialEq)]
enum Shell {
    Dialog,
    Modal,
    Confirm,
}

struct S {
    shell: Shell,
    typed: bool,
    loading: bool,
    secondary: bool,
    long: bool,
    closed: u32,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let close = |s: &mut S| s.closed += 1;
    match s.shell {
        Shell::Dialog => Dialog::new("d", "Title").child(text("Body")).keep_typed(s.typed).open(true).on_close(close).build(t, &mut layer),
        Shell::Modal => Modal::new("d", "Title").child(text("Body")).keep_typed(s.typed).open(true).on_close(close).build(t, &mut layer),
        Shell::Confirm => {
            let mut confirm = ConfirmDialog::new("d", "Delete it?", if s.long { "A long path. ".repeat(200) } else { "This cannot be undone.".into() }).variant(ConfirmVariant::Danger).confirm_label("Delete").loading(s.loading).loading_label("Deleting…").open(true).on_cancel(close).on_confirm(|_: &mut S| {});
            if s.secondary {
                confirm = confirm.secondary("Discard", |_: &mut S| {});
            }
            confirm.build(t, &mut layer);
        }
    }
    root(col(), layer)
}

fn open(shell: Shell, size: (f32, f32), set: impl FnOnce(&mut S)) -> Runtime<S> {
    let mut s = S { shell, typed: false, loading: false, secondary: false, long: false, closed: 0 };
    set(&mut s);
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    for at in [0.0, 0.5, 1.0] {
        rt.invalidate();
        rt.frame(at);
    }
    rt
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is drawn")).rect
}

fn press_outside(rt: &mut Runtime<S>) {
    rt.pointer_down(4.0, 4.0);
    rt.pointer_up(4.0, 4.0);
    rt.frame(1.1);
}

#[test]
fn every_dialog_has_one_corner_radius_and_no_header_band() {
    for shell in [Shell::Dialog, Shell::Modal, Shell::Confirm] {
        let rt = open(shell, (900.0, 600.0), |_| {});
        let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("d-dialog")).expect("the card");
        assert_eq!(card.radius, 16.0);
        let title = rect(&rt, "title");
        assert_eq!(title[0] - card.rect[0], 25.0, "the title starts at the card's padding");
        assert_eq!(title[3], 24.0, "a 16/24 title");
    }
}

#[test]
fn a_press_outside_keeps_a_form_the_user_typed_in_and_escape_still_closes_it() {
    for shell in [Shell::Dialog, Shell::Modal] {
        let mut rt = open(shell, (900.0, 600.0), |s| s.typed = true);
        press_outside(&mut rt);
        assert_eq!(rt.state.closed, 0, "typed work survives a slip of the pointer");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.2);
        assert_eq!(rt.state.closed, 1, "Escape is a choice");

        let mut rt = open(shell, (900.0, 600.0), |_| {});
        press_outside(&mut rt);
        assert_eq!(rt.state.closed, 1, "an untouched form closes as before");
    }
}

#[test]
fn a_filled_field_counts_as_typed_only_once_the_user_edits_it() {
    let (filled, mut edited) = (TextEdit::new("from the host"), TextEdit::new("from the host"));
    assert!(!typed([&filled]));
    edited.insert("x");
    assert!(typed([&filled, &edited]));
}

#[test]
fn a_running_confirm_says_what_it_does() {
    let rt = open(Shell::Confirm, (900.0, 600.0), |s| s.loading = true);
    let confirm = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("confirm")).expect("the confirm");
    assert_eq!(confirm.label.as_deref(), Some("Deleting…"));
}

#[test]
fn a_finger_on_a_phone_gets_44_point_confirm_buttons() {
    sync_coarse(true);
    let two = open(Shell::Confirm, (390.0, 844.0), |_| {});
    let three = open(Shell::Confirm, (390.0, 844.0), |s| s.secondary = true);
    let tablet = open(Shell::Confirm, (1024.0, 768.0), |_| {});
    sync_coarse(false);
    let (cancel, confirm) = (rect(&two, "cancel"), rect(&two, "confirm"));
    assert!(cancel[3] >= TOUCH_TARGET && confirm[3] >= TOUCH_TARGET, "{cancel:?} {confirm:?}");
    assert_eq!(cancel[1], confirm[1], "side by side");
    let [confirm, secondary, cancel] = ["confirm", "secondary", "cancel"].map(|k| rect(&three, k));
    assert!(confirm[1] < secondary[1] && secondary[1] < cancel[1], "three stack, the confirm on top");
    assert!([confirm, secondary, cancel].iter().all(|r| r[3] == TOUCH_TARGET), "{confirm:?} {secondary:?} {cancel:?}");
    assert!(rect(&tablet, "cancel")[3] < TOUCH_TARGET, "a wide window keeps the desktop's card");
}

#[test]
fn a_long_confirm_keeps_its_buttons_on_screen_and_scrolls_its_words() {
    for (width, phone) in [(900.0, false), (390.0, true)] {
        long_confirm(width, phone);
    }
}

fn long_confirm(width: f32, phone: bool) {
    sync_coarse(phone);
    let mut rt = open(Shell::Confirm, (width, 600.0), |s| s.long = true);
    let at = |rt: &Runtime<S>, key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0;
    let (card, confirm, before) = (at(&rt, "d-dialog"), at(&rt, "confirm"), at(&rt, "title")[1]);
    assert!(card[1] >= 16.0 && card[1] + card[3] <= 584.0, "phone {phone}: {card:?}");
    assert!(confirm[1] + confirm[3] <= card[1] + card[3], "phone {phone}: {confirm:?}");
    rt.wheel(width / 2.0, 300.0, -200.0);
    for n in 1..6 {
        rt.frame(1.0 + 0.2 * f64::from(n));
    }
    sync_coarse(false);
    assert!(at(&rt, "title")[1] < before, "phone {phone}: the words scroll");
    assert_eq!(at(&rt, "confirm"), confirm, "phone {phone}: the buttons stay");
    if phone {
        assert_eq!(card[0], 32.0, "32 in from the side");
    }
}

#[test]
fn the_red_button_and_the_grab_handle_can_be_seen_in_every_theme() {
    for t in theme::all() {
        let c = &t.colors;
        let red = contrast(c.destructive_foreground, c.destructive_fill);
        assert!(red >= 4.5, "{}: Delete reads at {red:.2}", t.id);
        let handle = contrast(c.field_border, c.popover);
        assert!(handle >= 3.0, "{}: the handle stands out at {handle:.2}", t.id);
    }
}
