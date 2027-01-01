//! Decoded pictures for tests that draw one.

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
    decoded(PNG.to_vec(), [1, 1])
}

/// A grey `w`×`h` PNG, decoded and ready to draw: a picture larger than the view around it.
pub(crate) fn png_sized(w: u32, h: u32) -> Image {
    decoded(grey_png(w, h), [w, h])
}

/// A 1×1 PNG that is not ready before the function beside it is called, which returns when it is.
pub(crate) fn late_png() -> (Image, impl FnOnce()) {
    let (go, gate) = mpsc::channel::<()>();
    let (woke, wakes) = mpsc::channel();
    let cache = rune::ImageCache::new(Arc::new(move || {
        let _ = woke.send(());
    }));
    let image = cache.fetch_keyed([1; 32], move |_| {
        let _ = gate.recv();
        Ok(Arc::from(PNG.as_slice()))
    });
    let late = image.clone();
    let release = move || {
        go.send(()).expect("somebody waits for it");
        while !late.is_ready() {
            wakes.recv_timeout(Duration::from_secs(30)).expect("the decode worker wakes the cache");
        }
    };
    (image, release)
}

fn decoded(bytes: Vec<u8>, size: [u32; 2]) -> Image {
    let (woke, wakes) = mpsc::channel();
    let cache = rune::ImageCache::new(Arc::new(move || {
        let _ = woke.send(());
    }));
    let image = cache.load(bytes);
    while !image.is_ready() {
        wakes.recv_timeout(Duration::from_secs(30)).expect("the decode worker wakes the cache");
    }
    assert_eq!(image.size(), Some(size), "the fixture decodes");
    image
}

/// An 8-bit greyscale PNG with its pixels in stored (uncompressed) deflate blocks.
fn grey_png(w: u32, h: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w + 1) * h) as usize);
    for _ in 0..h {
        raw.push(0);
        raw.extend(std::iter::repeat_n(128u8, w as usize));
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (n, block) in blocks.iter().enumerate() {
        z.push(u8::from(n + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 0, 0, 0, 0]);
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    for (kind, data) in [(*b"IHDR", ihdr), (*b"IDAT", z), (*b"IEND", Vec::new())] {
        out.extend((data.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend(&data);
        out.extend(&chunk);
        out.extend(crc32(&chunk).to_be_bytes());
    }
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
