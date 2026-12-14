//! A decoded picture for tests that draw one.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use rune::Image;

/// A 1×1 PNG.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3,
    134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// A 1×1 PNG, decoded and ready to draw.
///
/// Views draw only an image whose `is_ready` is true. `Image::wait` returns once the pixels are
/// stored, and the decode worker flips `is_ready` a moment later, so a view built right after
/// `wait` can still see a pending image. The cache wakes its app after that flip, so this waits
/// for the wake instead.
pub(crate) fn png() -> Image {
    let (woke, wakes) = mpsc::channel();
    let cache = rune::ImageCache::new(Arc::new(move || {
        let _ = woke.send(());
    }));
    let image = cache.load(PNG.to_vec());
    while !image.is_ready() {
        wakes.recv_timeout(Duration::from_secs(30)).expect("the decode worker wakes the cache");
    }
    assert_eq!(image.size(), Some([1, 1]), "the fixture decodes");
    image
}
