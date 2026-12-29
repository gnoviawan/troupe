//! A picture that was opened here: one that is not drawn says why, and one that is another one by now
//! says so.

use super::*;

const LABEL: &[u8] = include_bytes!("scene-label.png");
const COPY: &str = "crew-viewer-save";

/// The storefront of Mia, pressed, once its `bytes` were read and decoded.
fn storefront(size: (f32, f32), bytes: &[u8]) -> Runtime<State> {
    let mut s = about();
    s.session.chat.images = Some(crate::chat_images::ChatImages::new(std::sync::Arc::new(|| {})));
    let mut rt = at_row(s, size, STOREFRONT);
    tap(&mut rt, STOREFRONT);
    let images = rt.state.session.chat.images.clone().expect("a store");
    let key = path("Storefront.png");
    images.take_wanted();
    assert!(images.loaded(&key, Some(bytes.to_vec())), "it was asked for");
    let _ = images.kept(&key).expect("a picture").wait();
    tick(&mut rt, 1.0);
    rt
}

/// The start of a PNG that says it is so wide.
fn png(wide: u32) -> Vec<u8> {
    let sides = [wide.to_be_bytes(), 10_u32.to_be_bytes()].concat();
    [&b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR"[..], &sides, &[8, 6, 0, 0, 0, 0, 0, 0, 0]].concat()
}

#[test]
fn a_picture_that_is_not_drawn_here_is_not_called_damaged() {
    let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    for size in [DESKTOP, PHONE] {
        for bytes in [&heic, &png(20_000)] {
            let rt = storefront(size, bytes);
            assert!(!rt.state.overlays.is_open(LIGHTBOX));
            assert!(says(&rt, "Troupe can't show this kind of file. It is in Mia's folder on your computer."), "{size:?}");
            assert!(present(&rt, COPY), "a copy helps at {size:?}");
        }
        assert!(says(&storefront(size, &LABEL[..60]), "This file is damaged. Troupe can't show it."), "{size:?}");
        assert!(storefront(size, LABEL).state.overlays.is_open(LIGHTBOX), "{size:?}");
    }
}
