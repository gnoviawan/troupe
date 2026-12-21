use serde_json::Value;

use super::{ICON_PX, MAX_BYTES, TOO_LARGE, UNREADABLE, UNSUPPORTED, file_error, icon_data_uri};
use crate::tests::loaded;

#[test]
fn only_small_png_jpg_webp_svg_and_ico_files_are_taken() {
    for name in ["a.png", "a.JPG", "a.jpeg", "a.webp", "a.svg", "a.ico"] {
        assert_eq!(file_error(name, "", 10), None, "{name}");
    }
    assert_eq!(file_error("logo", "image/svg+xml", 10), None, "the browser's type counts");
    assert_eq!(file_error("a.gif", "image/gif", 10), Some(UNSUPPORTED));
    assert_eq!(file_error("a.png", "", MAX_BYTES + 1), Some(TOO_LARGE));
    assert_eq!(file_error("a.png", "", MAX_BYTES), None);
}

fn png(width: u32, height: u32) -> Vec<u8> {
    use image::ImageEncoder as _;
    let pixels = vec![200u8; (width * height * 4) as usize];
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(&pixels, width, height, image::ExtendedColorType::Rgba8).expect("png");
    out
}

fn decoded(uri: &str) -> (u32, u32) {
    use base64::Engine as _;
    let payload = uri.strip_prefix("data:image/png;base64,").expect("a PNG data URI");
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload).expect("base64");
    let image = image::load_from_memory(&bytes).expect("decodes");
    (image.width(), image.height())
}

#[test]
fn a_raster_is_cropped_to_a_128_px_png() {
    let uri = icon_data_uri("wide.png", &png(300, 200)).expect("resized");
    assert_eq!(decoded(&uri), (ICON_PX, ICON_PX));
}

#[test]
fn an_svg_is_rasterized_so_no_markup_is_stored() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><script>alert(1)</script><rect width="10" height="10" fill="red"/></svg>"#;
    let uri = icon_data_uri("logo.svg", svg).expect("rasterized");
    assert_eq!(decoded(&uri), (ICON_PX, ICON_PX));
    assert!(!uri.contains("svg"));
}

#[test]
fn bytes_that_do_not_decode_are_refused() {
    assert_eq!(icon_data_uri("broken.png", b"not a png"), Err(UNREADABLE));
    assert_eq!(icon_data_uri("big.png", &vec![0u8; (MAX_BYTES + 1) as usize]), Err(TOO_LARGE));
}

#[test]
fn a_refused_pick_shows_inline_and_saves_nothing() {
    let mut s = loaded();
    s.session.project_ui.inited = Some("p-a".into());
    s.project_icon_picked(Err(TOO_LARGE.to_owned()));
    assert_eq!(s.session.project_ui.icon_error.as_deref(), Some(TOO_LARGE));
    let icon = s.session.projects.store.projects.iter().find(|p| p.id == "p-a").and_then(|p| p.client.icon.clone());
    assert_eq!(icon, None::<Value>);
}

#[test]
fn the_browser_files_qa_picked_are_refused_before_any_decode_with_react_copy() {
    // What the web picker passes for each: the name, the browser's MIME type and the size.
    assert_eq!(file_error("big.png", "image/png", 5_900_000), Some(TOO_LARGE));
    assert_eq!(file_error("notes.txt", "text/plain", 12), Some(UNSUPPORTED));
    assert_eq!(file_error("anim.gif", "image/gif", 900), Some(UNSUPPORTED));
    assert_eq!(file_error("anim.gif", "", 900), Some(UNSUPPORTED));
    // Type is checked before size, as `customIconFileError` does.
    assert_eq!(file_error("huge.txt", "text/plain", MAX_BYTES * 6), Some(UNSUPPORTED));
    assert_eq!(UNSUPPORTED, "Unsupported image. Use a PNG, JPG, WebP, SVG or ICO file.");
    assert_eq!(TOO_LARGE, "Image is too large. Pick a file under 1 MB.");
    assert_eq!(UNREADABLE, "Could not read this image.");
}

#[test]
fn a_web_pick_error_in_the_inbox_repaints_the_field() {
    let mut s = loaded();
    s.session.project_ui.inited = Some("p-a".into());
    assert!(!s.project_icon_inbox_tick(), "an empty inbox changes nothing");
    for error in [TOO_LARGE, UNSUPPORTED] {
        s.session.project_ui.icon_inbox.borrow_mut().push(Err(error.to_owned()));
        // The poll must report a change: no store echo follows a refused pick, so without it
        // the inline error would wait for the next unrelated frame.
        assert!(s.project_icon_inbox_tick(), "{error}");
        assert_eq!(s.session.project_ui.icon_error.as_deref(), Some(error));
    }
}

/// QA's `star.svg`: a `viewBox` alone, a full-bleed rounded rect
/// (`project-icon-image.test.ts` reads the same file).
const STAR: &str = include_str!("../../../../../tools/parity/fixtures/project-icons/star-viewbox-only.svg");

fn root_size(markup: &str) -> (String, String) {
    let tag = &markup[markup.find("<svg").expect("an svg root")..];
    let tag = &tag[..tag.find('>').expect("a tag end")];
    let value = |name: &str| {
        let from = tag.find(&format!(" {name}=\"")).unwrap_or_else(|| panic!("{name} in {tag}")) + name.len() + 3;
        tag[from..from + tag[from..].find('"').expect("a closing quote")].to_owned()
    };
    (value("width"), value("height"))
}

#[test]
fn a_viewbox_only_svg_gets_the_icon_size_so_the_browser_fills_the_tile() {
    use super::svg_with_size;
    let sized = svg_with_size(STAR, ICON_PX).expect("sized");
    assert_eq!(root_size(&sized), ("128".to_owned(), "128".to_owned()));
    assert!(sized.contains(r#"viewBox="0 0 24 24""#) && sized.contains("<path"), "the drawing is untouched: {sized}");
    // The viewBox aspect, the short side 128, for the centre crop; any non-px size is replaced.
    let wide = r#"<?xml version="1.0"?><!-- logo --><svg xmlns="http://www.w3.org/2000/svg" viewBox="0,0,48,24"/>"#;
    let sized = svg_with_size(wide, ICON_PX).expect("sized");
    assert_eq!(root_size(&sized), ("256".to_owned(), "128".to_owned()));
    assert!(sized.starts_with(r#"<?xml version="1.0"?><!-- logo --><svg width="256""#) && sized.ends_with("/>"), "{sized}");
    let tall = r#"<svg width="100%" data-x='a>b' viewBox="0 0 10 40"><g/></svg>"#;
    assert_eq!(svg_with_size(tall, ICON_PX).as_deref(), Some(r#"<svg width="128" height="512" data-x='a>b' viewBox="0 0 10 40"><g/></svg>"#));
    assert_eq!(root_size(&svg_with_size("<svg>", ICON_PX).expect("sized")), ("128".to_owned(), "128".to_owned()));
    // A px size already, or no svg root: left as it is.
    assert_eq!(svg_with_size(r#"<svg width="64" height="32px"/>"#, ICON_PX), None);
    assert_eq!(svg_with_size("<html/>", ICON_PX), None);
    assert_eq!(svg_with_size("not markup", ICON_PX), None);
    assert_eq!(svg_with_size(r#"<svg " = '"#, ICON_PX), None, "an unterminated tag");
}

#[test]
fn a_viewbox_only_svg_fills_the_whole_desktop_icon() {
    use base64::Engine as _;
    let uri = icon_data_uri("star.svg", STAR.as_bytes()).expect("rasterized");
    let payload = uri.strip_prefix("data:image/png;base64,").expect("a PNG data URI");
    let image = image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(payload).expect("base64")).expect("decodes").to_rgba8();
    // The rect's rounded corners aside, every edge of the tile is painted.
    for (x, y) in [(127, 64), (64, 127), (0, 64), (64, 0)] {
        assert!(image.get_pixel(x, y)[3] > 128, "({x}, {y}) is painted");
    }
}
