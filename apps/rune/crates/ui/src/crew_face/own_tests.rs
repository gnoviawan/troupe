use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rune::image::encode_png_rgba8;

use super::*;

fn png(w: u32, h: u32) -> Vec<u8> {
    encode_png_rgba8(w, h, &[200, 90, 40, 255].repeat((w * h) as usize)).expect("a PNG")
}

fn cache() -> ImageCache {
    ImageCache::new(Arc::new(|| {}))
}

fn wait_for(pictures: &Pictures, mark: &str) {
    if let State::Here(picture) = &pictures.marks.borrow()[mark].state {
        picture.image.as_ref().expect("a cache").wait().expect("pixels");
    }
}

fn taken_over(other: Pictures, cache: &ImageCache) -> Pictures {
    let mut pictures = Pictures::default();
    pictures.take_over(other, Some(cache));
    pictures
}

#[test]
fn a_picture_that_is_drawn_first_while_the_app_rests_wakes_it() {
    let woke = Arc::new(AtomicUsize::new(0));
    let wakes = woke.clone();
    let pictures = Pictures::new(Arc::new(move || {
        wakes.fetch_add(1, Ordering::Relaxed);
    }));
    pictures.get("a1");
    assert_eq!(woke.load(Ordering::Relaxed), 1, "nothing else would have it fetched");
    pictures.get("a1");
    pictures.take_wanted();
    pictures.get("a1");
    assert_eq!(woke.load(Ordering::Relaxed), 1, "once for a picture");
}

#[test]
fn a_picture_is_asked_for_once_and_kept() {
    let (pictures, cache) = (Pictures::default(), cache());
    assert!(pictures.get("a1").is_none());
    assert!(pictures.get("a1").is_none());
    assert_eq!(pictures.take_wanted(), ["a1"]);
    assert!(pictures.get("a1").is_none() && pictures.take_wanted().is_empty(), "it is on its way");
    pictures.landed("a1", Some(png(256, 256)), Some(&cache));
    wait_for(&pictures, "a1");
    assert!(pictures.arrived(), "the page is built again once");
    assert!(!pictures.arrived() && pictures.settled());
    assert!(pictures.get("a1").is_some() && pictures.take_wanted().is_empty());
}

#[test]
fn what_cannot_be_had_is_asked_for_again_on_a_new_link() {
    let (pictures, cache) = (Pictures::default(), cache());
    for mark in ["gone", "broken", "lost", "here"] {
        assert!(pictures.get(mark).is_none());
    }
    pictures.take_wanted();
    pictures.landed("gone", None, Some(&cache));
    pictures.landed("broken", Some(b"no picture".to_vec()), Some(&cache));
    pictures.landed("here", Some(png(64, 64)), Some(&cache));
    for mark in ["gone", "broken"] {
        assert!(pictures.has_failed(mark) && pictures.get(mark).is_none(), "{mark}");
    }
    assert!(pictures.take_wanted().is_empty(), "not again and again");
    pictures.ask_again();
    assert_eq!(pictures.take_wanted(), ["broken", "gone", "lost"]);
    pictures.landed("gone", None, Some(&cache));
    pictures.ask_failed_again();
    assert_eq!(pictures.take_wanted(), ["gone"], "the others are on their way");
}

#[test]
fn a_picture_is_round() {
    let (side, pixels) = round(&png(64, 64)).expect("pixels");
    let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
    assert_eq!(side, 64);
    assert_eq!((alpha(0, 0), alpha(63, 0), alpha(0, 63), alpha(63, 63)), (0, 0, 0, 0), "nothing in the corners");
    assert_eq!((alpha(32, 32), alpha(32, 1), alpha(1, 32)), (255, 255, 255), "and all of it up to the edges");
    assert!(round(&png(64, 32)).is_none(), "the computer stores squares");
}

#[test]
fn another_computer_s_cache_takes_over_what_was_read() {
    let (pictures, cache) = (Pictures::default(), cache());
    pictures.get("lost");
    pictures.landed("here", Some(png(64, 64)), None);
    assert!(pictures.get("here").is_none() && pictures.settled(), "nothing draws without a cache");
    let pictures = taken_over(pictures, &cache);
    wait_for(&pictures, "here");
    assert!(!pictures.settled(), "the page was not built with it yet");
    assert!(pictures.arrived() && pictures.get("here").is_some() && pictures.settled());
    assert!(pictures.take_wanted().is_empty(), "what never came is asked for when it is drawn");
}
