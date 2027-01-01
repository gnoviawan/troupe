use super::{data_url_bytes, image_proxy_path};

#[test]
fn a_base64_data_url_decodes_and_other_sources_do_not() {
    assert_eq!(data_url_bytes("data:image/png;base64,iVBORw0KGgo="), Some(vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
    assert_eq!(data_url_bytes("data:image/svg+xml,<svg/>"), None);
    assert_eq!(data_url_bytes("docs/chart.png"), None);
}

#[test]
fn a_web_image_is_fetched_through_the_same_origin_route() {
    assert_eq!(image_proxy_path("https://cdn.example/a b.png"), "/chat/image?url=https%3A%2F%2Fcdn.example%2Fa%20b.png");
}

#[test]
fn a_picture_that_could_not_be_read_is_asked_for_again_when_somebody_wants_it() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let key = "/w/shot.png";
    assert!(images.get(key).is_none() && !images.has_failed(key), "on its way");
    assert_eq!(images.take_wanted().files, [key]);
    images.loaded(key, None);
    assert!(images.get(key).is_none() && images.has_failed(key));
    assert!(images.take_wanted().files.is_empty(), "nobody asked");

    images.ask_again(key);
    assert!(images.get(key).is_none() && !images.has_failed(key));
    assert_eq!(images.take_wanted().files, [key]);
    images.loaded(key, Some(include_bytes!("../../ui/src/viewers/fixtures/red-4x3.png").to_vec()));
    let here = images.get(key).expect("a picture");
    here.wait().expect("it decodes");
    images.ask_again(key);
    assert!(images.get(key).is_some(), "one that is here stays");
}

#[test]
fn a_malformed_image_data_url_fails_decoding_without_a_panic() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let image = images.get("data:image/png;base64,AAAA").expect("the malformed bytes still make a pending image");
    assert!(image.wait().is_err(), "the decoder reports the malformed favicon");
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn oversized_png_data_url() -> String {
    let mut png = include_bytes!("../../ui/src/viewers/fixtures/red-4x3.png").to_vec();
    png[16..20].copy_from_slice(&9000u32.to_be_bytes());
    png[20..24].copy_from_slice(&9000u32.to_be_bytes());
    let crc = crc32(&png[12..29]).to_be_bytes();
    png[29..33].copy_from_slice(&crc);
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    for chunk in png.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, &b| (n << 8) | u32::from(b));
        encoded.push(DIGITS[(n >> 18) as usize & 63] as char);
        encoded.push(DIGITS[(n >> 12) as usize & 63] as char);
        encoded.push(if chunk.len() > 1 { DIGITS[(n >> 6) as usize & 63] as char } else { '=' });
        encoded.push(if chunk.len() > 2 { DIGITS[n as usize & 63] as char } else { '=' });
    }
    format!("data:image/png;base64,{encoded}")
}

#[test]
fn an_oversized_image_fails_decoding_without_a_panic() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let image = images.get(&oversized_png_data_url()).expect("the oversized bytes still make a pending image");
    assert!(image.wait().is_err(), "the decoder refuses the oversized favicon");
}

/// A 4×3 PNG as a `data:` URL; `variant` changes a byte after IEND so each URL is its own key.
fn small_png_data_url(variant: u8) -> String {
    let mut png = include_bytes!("../../ui/src/viewers/fixtures/red-4x3.png").to_vec();
    png.push(variant);
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    for chunk in png.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        encoded.push(DIGITS[(n >> 18) as usize & 63] as char);
        encoded.push(DIGITS[(n >> 12) as usize & 63] as char);
        encoded.push(if chunk.len() > 1 { DIGITS[(n >> 6) as usize & 63] as char } else { '=' });
        encoded.push(if chunk.len() > 2 { DIGITS[n as usize & 63] as char } else { '=' });
    }
    format!("data:image/png;base64,{encoded}")
}

/// #2468: past the budget the least recently used pictures go; one shown since the last poll
/// stays, and a read picture goes with its bytes.
#[test]
fn the_store_lets_the_least_recently_used_pictures_go_past_its_budget() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    // One 4x3 picture is 48 bytes of pixels: the budget holds two.
    images.set_budget(100);
    let [a, b, c] = [0, 1, 2].map(small_png_data_url);
    for key in [&a, &b] {
        images.get(key).expect("a data URL decodes in process").wait().expect("it decodes");
        images.take_wanted();
    }
    images.get(&c).expect("c").wait().expect("it decodes");
    images.get(&b);
    images.take_wanted();
    let kept = |key: &str| images.seen.borrow().contains_key(key);
    assert!(!kept(&a), "the picture used longest ago goes");
    assert!(kept(&b) && kept(&c), "the recent ones stay");

    // A file picture's read bytes count, and go with it.
    images.get("/w/shot.png");
    images.take_wanted();
    assert!(images.loaded("/w/shot.png", Some(vec![0; 200])));
    // The chat scrolled on: the next frames draw only b and c.
    images.get(&b);
    images.get(&c);
    images.take_wanted();
    assert!(images.seen.borrow().contains_key("/w/shot.png"), "a picture that landed since the last poll is not let go before it draws");
    images.get(&b);
    images.get(&c);
    images.take_wanted();
    assert!(!kept("/w/shot.png") && images.bytes_for("/w/shot.png").is_none(), "the read picture goes with its bytes");
    assert!(kept(&b) && kept(&c), "pictures asked for since the last poll stay");
    // Shown again, it is read again.
    images.get("/w/shot.png");
    assert_eq!(images.take_wanted().files, ["/w/shot.png"]);
}

#[test]
fn a_store_within_its_budget_keeps_everything() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let keys: Vec<String> = (0..20).map(small_png_data_url).collect();
    for key in &keys {
        images.get(key).expect("decodes").wait().expect("it decodes");
        images.take_wanted();
    }
    assert_eq!(images.seen.borrow().len(), 20);
}
