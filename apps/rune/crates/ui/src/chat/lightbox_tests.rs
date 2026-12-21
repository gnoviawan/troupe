//! The image viewer's zoom: the pill, the keys, a double-click, the wheel, a pinch, a drag and
//! a swipe, on a 1600×800 picture in a 1000×700 window.

use std::rc::Rc;

use model::chat_media::{ChatImage, ImageSource, Lightbox};
use rune::{Cx, El, Env, Image, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent, col};

use super::{self as lightbox, ZoomKey};

thread_local! {
    static PICTURE: Image = crate::test_image::png_sized(1600, 800);
}

#[derive(Default)]
struct S {
    viewer: Option<Lightbox>,
    phone: bool,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    if let Some(viewer) = &s.viewer {
        let actions = lightbox::Actions::<S> {
            close: Rc::new(|s: &mut S| s.viewer = None),
            lens: |s: &mut S| s.viewer.as_mut(),
            // The app's whole-UI zoom binding, here Alt+Z.
            zoom_key: Rc::new(|_: &S, k: &KeyEvent| (k.key == Key::Text("z".into()) && k.mods.alt).then_some(ZoomKey::In)),
            download: Rc::new(|_: &mut S, _: &mut rune::Tx| {}),
        };
        lightbox::view(t, viewer, Some(PICTURE.with(Clone::clone)), s.phone, actions, &mut layer);
    }
    col().key("root").w_full().h_full().children(layer)
}

fn open(n: usize) -> Runtime<S> {
    open_on(n, false, (1000.0, 700.0))
}

fn open_on(n: usize, phone: bool, size: (f32, f32)) -> Runtime<S> {
    let set = (0..n).map(|i| ChatImage { name: format!("{i}.png"), source: ImageSource::File(format!("/{i}.png")) }).collect();
    let mut rt = Runtime::new(S { viewer: Lightbox::open(set, 0), phone }, view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..20 {
        rt.frame(1.0 / 30.0);
    }
}

fn viewer(rt: &Runtime<S>) -> &Lightbox {
    rt.state.viewer.as_ref().expect("the viewer is open")
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn press_label(rt: &mut Runtime<S>, label: &str) {
    let e = rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label} drawn"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn key(rt: &mut Runtime<S>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn bare(rt: &mut Runtime<S>, k: Key) {
    key(rt, k, Mods::default());
}

/// The stage's centre in window points.
fn centre(rt: &Runtime<S>) -> (f32, f32) {
    let stage = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("image-lightbox-stage"))).expect("the stage");
    (stage.rect[0] + stage.rect[2] / 2.0, stage.rect[1] + stage.rect[3] / 2.0)
}

fn drag(rt: &mut Runtime<S>, from: (f32, f32), by: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    for step in 1..=5 {
        let k = step as f32 / 5.0;
        rt.pointer_move(from.0 + by.0 * k, from.1 + by.1 * k);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(from.0 + by.0, from.1 + by.1);
    settle(rt);
}

#[test]
fn the_picture_fits_the_stage_and_the_pill_reads_its_share_of_its_pixels() {
    let rt = open(1);
    let z = viewer(&rt).zoom;
    // The stage is 928×612 (36 and 44 in); 904×588 inside its padding fits 1600×800 at 56.5%.
    assert_eq!(z.stage(), [928.0, 612.0]);
    assert_eq!(z.label(), "57%");
    assert!(texts(&rt).contains(&"57%".to_owned()), "{:?}", texts(&rt));
    let image = rt.elements().into_iter().find(|e| e.role == "image").expect("the picture");
    assert!(close(image.rect[2], 904.0) && close(image.rect[3], 452.0), "{:?}", image.rect);
    for label in ["Zoom out", "Zoom to fit", "Zoom in", "Download 0.png", "Close image"] {
        assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some(label)), "{label} in the pill");
    }
}

#[test]
fn the_pill_zooms_in_steps_and_the_percentage_goes_back_to_fit() {
    let mut rt = open(1);
    press_label(&mut rt, "Zoom out");
    assert!(close(viewer(&rt).zoom.scale(), 1.0), "never below fit");
    press_label(&mut rt, "Zoom in");
    assert!(close(viewer(&rt).zoom.scale(), std::f32::consts::SQRT_2));
    assert!(texts(&rt).contains(&"80%".to_owned()), "{:?}", texts(&rt));
    let image = rt.elements().into_iter().find(|e| e.role == "image").expect("the picture");
    assert!((image.rect[2] - 904.0 * std::f32::consts::SQRT_2).abs() < 0.5, "drawn at the new zoom: {:?}", image.rect);
    press_label(&mut rt, "Zoom to fit");
    assert!(!viewer(&rt).zoom.is_zoomed());
}

#[test]
fn keys_zoom_and_escape_steps_back_to_fit_before_it_closes() {
    let mut rt = open(1);
    bare(&mut rt, Key::Text("+".into()));
    assert!(viewer(&rt).zoom.is_zoomed(), "+ zooms in");
    bare(&mut rt, Key::Text("0".into()));
    assert!(!viewer(&rt).zoom.is_zoomed(), "0 fits");
    key(&mut rt, Key::Text("z".into()), Mods { alt: true, ..Mods::default() });
    assert!(viewer(&rt).zoom.is_zoomed(), "the app's zoom shortcut zooms the picture");
    bare(&mut rt, Key::Text("-".into()));
    assert!(!viewer(&rt).zoom.is_zoomed(), "- zooms out");
    rt.key(KeyEvent { key: Key::Command('='), mods: Mods { ctrl: true, ..Mods::default() } });
    settle(&mut rt);
    assert!(viewer(&rt).zoom.is_zoomed(), "Ctrl/Cmd + = zooms in");
    bare(&mut rt, Key::Escape);
    assert!(rt.state.viewer.as_ref().is_some_and(|v| !v.zoom.is_zoomed()), "the first Escape fits");
    bare(&mut rt, Key::Escape);
    assert!(rt.state.viewer.is_none(), "the next one closes");
}

#[test]
fn arrows_page_at_fit_and_move_a_zoomed_picture() {
    let mut rt = open(2);
    assert!(texts(&rt).contains(&"1 / 2".to_owned()), "{:?}", texts(&rt));
    bare(&mut rt, Key::Right);
    assert_eq!(viewer(&rt).index(), 1);
    bare(&mut rt, Key::Text("+".into()));
    bare(&mut rt, Key::Left);
    assert_eq!(viewer(&rt).index(), 1, "zoomed, the arrows stay on the picture");
    assert!(close(viewer(&rt).zoom.pan()[0], 48.0), "{:?}", viewer(&rt).zoom.pan());
    press_label(&mut rt, "Previous image");
    assert_eq!(viewer(&rt).index(), 0);
    assert!(!viewer(&rt).zoom.is_zoomed(), "the next picture opens at fit");
}

#[test]
fn a_double_click_on_the_picture_zooms_to_its_pixels_and_back() {
    let mut rt = open(1);
    let (x, y) = centre(&rt);
    let double = |rt: &mut Runtime<S>| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };
    double(&mut rt);
    assert!(rt.state.viewer.is_some(), "a press on the picture does not close it");
    assert_eq!(viewer(&rt).zoom.label(), "100%");
    double(&mut rt);
    assert!(!viewer(&rt).zoom.is_zoomed());
}

#[test]
fn a_drag_and_the_wheel_move_a_zoomed_picture() {
    let mut rt = open(1);
    let c = centre(&rt);
    rt.wheel_event(WheelEvent::new(-30.0, 0.0).at(c.0, c.1));
    settle(&mut rt);
    assert_eq!(viewer(&rt).zoom.pan(), [0.0, 0.0], "nothing moves at fit");
    press_label(&mut rt, "Zoom in");
    drag(&mut rt, c, (100.0, 0.0));
    assert!(rt.state.viewer.is_some(), "a drag does not close the viewer");
    assert!(close(viewer(&rt).zoom.pan()[0], 100.0), "{:?}", viewer(&rt).zoom.pan());
    rt.wheel_event(WheelEvent::new(-30.0, 0.0).at(c.0, c.1));
    settle(&mut rt);
    assert!(close(viewer(&rt).zoom.pan()[0], 70.0), "{:?}", viewer(&rt).zoom.pan());
}

#[test]
fn a_pinch_zooms_about_the_fingers() {
    let mut rt = open(1);
    let c = centre(&rt);
    rt.magnify_event(MagnifyEvent::new(1.0).at(c.0 + 100.0, c.1));
    settle(&mut rt);
    let z = viewer(&rt).zoom;
    assert!(close(z.scale(), 2.0) && close(z.pan()[0], -100.0), "{:?} {:?}", z.scale(), z.pan());
}

#[test]
fn a_swipe_at_fit_pages() {
    let mut rt = open(2);
    let c = centre(&rt);
    drag(&mut rt, c, (-120.0, 0.0));
    assert_eq!(viewer(&rt).index(), 1);
    drag(&mut rt, c, (30.0, 0.0));
    assert_eq!(viewer(&rt).index(), 1, "a short swipe springs back");
    assert_eq!(viewer(&rt).swipe, 0.0);
}

#[test]
fn a_phones_pill_fits_its_window_with_touch_sized_buttons() {
    let rt = open_on(3, true, (390.0, 844.0));
    let pill = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("image-lightbox-controls")).expect("the pill");
    assert!(pill.rect[0] >= 8.0 && pill.rect[0] + pill.rect[2] <= 382.0, "inside the window: {:?}", pill.rect);
    for label in ["Previous image", "Next image", "Zoom to fit", "Download 0.png", "Close image"] {
        let e = rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label}"));
        assert!(e.rect[3] >= 44.0, "{label} is a 44 point target: {:?}", e.rect);
    }
    assert!(!rt.elements().iter().any(|e| e.label.as_deref() == Some("Zoom in")), "a pinch zooms on a phone");
}

#[test]
fn a_swipe_that_turns_away_does_not_page() {
    let mut rt = open(2);
    let c = centre(&rt);
    rt.pointer_move(c.0, c.1);
    rt.pointer_down(c.0, c.1);
    rt.pointer_move(c.0 - 80.0, c.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(c.0, c.1 + 100.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(c.0, c.1 + 100.0);
    settle(&mut rt);
    assert_eq!(viewer(&rt).index(), 0, "the last move was no swipe");
}

#[test]
fn a_press_in_the_margin_beside_the_stage_closes() {
    let mut rt = open(1);
    let (_, y) = centre(&rt);
    rt.pointer_move(18.0, y);
    rt.pointer_down(18.0, y);
    rt.pointer_up(18.0, y);
    settle(&mut rt);
    assert!(rt.state.viewer.is_none());
}

#[test]
fn cmd_and_the_wheel_zoom_about_the_pointer() {
    let mut rt = open(1);
    let c = centre(&rt);
    rt.wheel_event(WheelEvent::new(0.0, 30.0).at(c.0, c.1).mods(Mods { cmd: true, ..Mods::default() }));
    settle(&mut rt);
    assert!(close(viewer(&rt).zoom.scale(), 0.3f32.exp()), "{}", viewer(&rt).zoom.scale());
}

fn a11y_find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node.get("key").and_then(serde_json::Value::as_str) == Some(key) {
        return Some(node);
    }
    node.get("children")?.as_array()?.iter().find_map(|child| a11y_find(child, key))
}

#[test]
fn the_picture_stays_in_the_accessibility_tree() {
    let rt = open(1);
    let tree = rt.accessibility_json();
    assert!(a11y_find(&tree, "image-lightbox-image-0").is_some(), "a screen reader reaches the picture: {tree}");
}

#[test]
fn a_swipe_released_back_near_its_start_does_not_page() {
    let mut rt = open(2);
    let c = centre(&rt);
    rt.pointer_move(c.0, c.1);
    rt.pointer_down(c.0, c.1);
    rt.pointer_move(c.0 - 80.0, c.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(c.0 - 10.0, c.1);
    settle(&mut rt);
    assert_eq!(viewer(&rt).index(), 0, "the release point decides, not the last move");
    assert_eq!(viewer(&rt).swipe, 0.0);
}
