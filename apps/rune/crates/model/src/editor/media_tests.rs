use super::{MediaKind, mime_for_path, unavailable, viewer_for_path};
use crate::editor::Unavailable;

#[test]
fn media_files_open_in_their_viewer_and_svg_and_text_open_as_text() {
    assert_eq!(viewer_for_path("/p/shot.PNG"), Some(MediaKind::Image));
    assert_eq!(viewer_for_path("/p/clip.mp4"), Some(MediaKind::Video));
    assert_eq!(viewer_for_path("C:\\p\\doc.pdf"), Some(MediaKind::Pdf));
    assert_eq!(viewer_for_path("/p/logo.svg"), None);
    assert_eq!(viewer_for_path("/p/.png"), None);
    assert_eq!(viewer_for_path("/p/main.rs"), None);
    assert_eq!(mime_for_path("/p/a.mov"), Some("video/quicktime"));
}

#[test]
fn raw_read_refusals_name_why_the_file_shows_no_preview() {
    assert_eq!(unavailable("NOT_FOUND", "gone"), Unavailable::Missing);
    assert_eq!(unavailable("UNSUPPORTED_MEDIA", "no"), Unavailable::Unreadable("no".into()));
    assert_eq!(MediaKind::Pdf.max_bytes(), 50 * 1024 * 1024);
}
