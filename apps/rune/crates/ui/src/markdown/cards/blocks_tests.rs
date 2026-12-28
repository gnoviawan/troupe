use super::*;

#[test]
fn a_video_is_named_by_its_id_or_any_of_its_addresses() {
    let id = Some("dQw4w9WgXcQ".to_owned());
    for written in [
        "dQw4w9WgXcQ",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42",
        "https://www.youtube.com/watch?list=PL1&v=dQw4w9WgXcQ",
        "https://youtu.be/dQw4w9WgXcQ?si=x",
        "https://m.youtube.com/shorts/dQw4w9WgXcQ",
        "youtube.com/embed/dQw4w9WgXcQ",
    ] {
        assert_eq!(video_id(written), id, "{written}");
    }
    for other in ["", "a video", "https://example.com/watch?v=dQw4w9WgXcQ", "https://youtube.com/watch?v=<script>"] {
        assert_eq!(video_id(other), None, "{other}");
    }
}
