use super::data_url_bytes;

#[test]
fn a_base64_data_url_decodes_and_other_sources_do_not() {
    assert_eq!(
        data_url_bytes("data:image/png;base64,iVBORw0KGgo="),
        Some(vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
    );
    assert_eq!(data_url_bytes("data:image/svg+xml,<svg/>"), None);
    assert_eq!(data_url_bytes("docs/chart.png"), None);
}

#[test]
fn a_malformed_image_data_url_fails_decoding_without_a_panic() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let image = images
        .get("data:image/png;base64,AAAA")
        .expect("the malformed bytes still make a pending image");
    assert!(
        image.wait().is_err(),
        "the decoder reports the malformed favicon"
    );
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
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
        encoded.push(if chunk.len() > 1 {
            DIGITS[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            DIGITS[n as usize & 63] as char
        } else {
            '='
        });
    }
    format!("data:image/png;base64,{encoded}")
}

#[test]
fn an_oversized_image_fails_decoding_without_a_panic() {
    let images = super::ChatImages::new(std::sync::Arc::new(|| {}));
    let image = images
        .get(&oversized_png_data_url())
        .expect("the oversized bytes still make a pending image");
    assert!(
        image.wait().is_err(),
        "the decoder refuses the oversized favicon"
    );
}
