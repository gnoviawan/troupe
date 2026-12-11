use super::*;
use image::ImageEncoder;

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]));
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            image.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
    out
}

#[test]
fn crop_source_rect_matches_viewport_width_scaling() {
    let rect = CaptureRect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
        viewport_width: Some(400.0),
        dpr: None,
    };
    assert_eq!(crop_source_rect(800, 600, rect, 1.0), (20, 40, 200, 100));
}

#[test]
fn crop_png_bytes_never_returns_the_full_viewport() {
    let bytes = png(100, 100);
    let rect = CaptureRect {
        x: 10.0,
        y: 10.0,
        width: 20.0,
        height: 20.0,
        viewport_width: Some(100.0),
        dpr: None,
    };
    let cropped = crop_png_bytes(&bytes, rect, 1.0).expect("crop");
    let decoded = rune::image::png_rgba8(&cropped).expect("png");
    assert_eq!((decoded.width(), decoded.height()), (20, 20));
    assert!(crop_png_bytes(b"not a png", rect, 1.0).is_none());
}
