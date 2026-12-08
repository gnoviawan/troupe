//! The image viewer on a phone (#2468): a horizontal swipe pages through the set, as React's
//! scroll-snap track does, and Previous and Next show only from 640 points wide
//! (`NAV_BUTTON_CLASS`'s `hidden sm:flex`).

use std::rc::Rc;

use model::chat_media::{ChatImage, ImageSource, Lightbox};
use rune::{Cx, El, Env, Image, Runtime, col};

use super::super::lightbox;

/// A 1x1 PNG.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

thread_local! {
    static PICTURE: Image = {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(PNG.to_vec());
        assert_eq!(image.wait().ok(), Some([1, 1]), "the fixture decodes");
        image
    };
}

struct S {
    viewer: Option<Lightbox>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let mut layer = Vec::new();
    if let Some(viewer) = &s.viewer {
        let actions = lightbox::Actions::<S> {
            close: Rc::new(|s: &mut S| s.viewer = None),
            step: Rc::new(|s: &mut S, delta| {
                if let Some(v) = &mut s.viewer {
                    v.step(delta);
                }
            }),
            download: Rc::new(|_: &mut S, _: &mut rune::Tx| {}),
        };
        lightbox::view(theme::tokens("termul", true), viewer, Some(PICTURE.with(Clone::clone)), actions, &mut layer);
    }
    col().w_full().h_full().children(layer)
}

fn run(width: f32) -> Runtime<S> {
    let images = ["a", "b", "c"].map(|n| ChatImage { name: format!("{n}.png"), source: ImageSource::File(format!("/w/{n}.png")) }).to_vec();
    let mut rt = Runtime::new(S { viewer: Lightbox::open(images, 1) }, view, (width, 800.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(1.0 / 30.0);
    }
    rt
}

fn index(rt: &Runtime<S>) -> Option<usize> {
    rt.state.viewer.as_ref().map(Lightbox::index)
}

fn has(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key))
}

fn swipe(rt: &mut Runtime<S>, from: (f32, f32), dx: f32, dy: f32) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    for step in 1..=6 {
        let k = step as f32 / 6.0;
        rt.pointer_move(from.0 + dx * k, from.1 + dy * k);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(from.0 + dx, from.1 + dy);
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_phone_viewer_has_no_previous_or_next_buttons() {
    let rt = run(390.0);
    assert!(!has(&rt, "image-lightbox-prev") && !has(&rt, "image-lightbox-next"), "hidden below 640 points");
    let rt = run(760.0);
    assert!(has(&rt, "image-lightbox-prev") && has(&rt, "image-lightbox-next"), "shown from 640 points");
}

#[test]
fn a_horizontal_swipe_pages_through_the_set_and_does_not_close() {
    let mut rt = run(390.0);
    swipe(&mut rt, (195.0, 400.0), -120.0, 8.0);
    assert_eq!(index(&rt), Some(2), "a swipe left shows the next image");
    swipe(&mut rt, (195.0, 400.0), 120.0, -8.0);
    assert_eq!(index(&rt), Some(1), "a swipe right shows the previous image");
    // From the backdrop beside the image too, and without closing the viewer.
    swipe(&mut rt, (20.0, 300.0), 120.0, 0.0);
    assert_eq!(index(&rt), Some(0));
}

#[test]
fn a_short_or_vertical_drag_does_not_page() {
    let mut rt = run(390.0);
    swipe(&mut rt, (195.0, 400.0), -20.0, 0.0);
    assert_eq!(index(&rt), Some(1), "under the swipe distance");
    swipe(&mut rt, (195.0, 400.0), -60.0, 160.0);
    assert_eq!(index(&rt), Some(1), "mostly vertical");
}
