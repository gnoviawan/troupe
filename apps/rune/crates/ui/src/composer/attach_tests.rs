//! `chat-attachments.test.ts` and `use-composer-attachments.test.ts`, as rules.

use super::Attachment;
use super::attach::*;

const ALL: Caps = Caps { image: true, embed: true, temp_files: false, claude: false, opencode: false };

fn file(name: &str, mime: Option<&str>, size: usize) -> Incoming {
    Incoming { name: name.into(), mime: mime.map(str::to_owned), size, path: None }
}

#[test]
fn text_like_follows_the_mime_then_the_extension_then_known_names() {
    assert!(is_text_like("a.bin", Some("text/plain")));
    assert!(is_text_like("a", Some("application/json")));
    assert!(!is_text_like("a.bin", Some("application/octet-stream")));
    assert!(is_text_like("main.rs", None));
    assert!(is_text_like("logo.svg", None));
    assert!(is_text_like("Dockerfile", None));
    assert!(is_text_like("dir/.gitignore", None));
    assert!(!is_text_like("archive.zip", None));
    assert!(!is_text_like("notes", None));
}

#[test]
fn file_extension_is_lower_case_and_ignores_dot_files() {
    assert_eq!(file_extension("A.PNG"), "png");
    assert_eq!(file_extension(".env"), "");
    assert_eq!(file_extension("trailing."), "");
    assert_eq!(file_extension("/x/y.tar.gz"), "gz");
}

#[test]
fn an_image_attaches_inline_when_the_agent_takes_images_up_to_10_mb() {
    assert_eq!(plan_file(&file("a.png", Some("image/png"), MAX_IMAGE_BYTES), ALL), Plan::Image { mime: "image/png".into() });
    assert_eq!(plan_file(&file("a.png", Some("image/png"), MAX_IMAGE_BYTES + 1), ALL), Plan::Refuse(TOO_LARGE));
    // No browser type: guessed from the name.
    assert_eq!(plan_file(&file("a.jpg", None, 10), ALL), Plan::Image { mime: "image/jpeg".into() });
}

#[test]
fn an_image_the_agent_cannot_take_is_linked_by_path_where_there_is_one() {
    let caps = Caps { image: false, ..ALL };
    assert_eq!(plan_file(&file("a.png", Some("image/png"), 10), caps), Plan::Refuse(NO_IMAGES));
    let dropped = Incoming { path: Some("/tmp/a.png".into()), ..file("a.png", None, MAX_IMAGE_BYTES * 2) };
    assert_eq!(plan_file(&dropped, caps), Plan::Link { mime: "image/png".into(), path: "/tmp/a.png".into() });
    let desktop = Caps { temp_files: true, ..caps };
    assert_eq!(plan_file(&file("a.png", Some("image/png"), MAX_IMAGE_BYTES * 2), desktop), Plan::TempLink { mime: "image/png".into() });
}

#[test]
fn text_embeds_only_for_an_agent_that_embeds_up_to_512_kb() {
    assert_eq!(plan_file(&file("a.md", None, MAX_EMBED_BYTES), ALL), Plan::Embed { mime: "text/markdown".into() });
    assert_eq!(plan_file(&file("a.md", None, MAX_EMBED_BYTES + 1), ALL), Plan::Refuse(TOO_LARGE));
    assert_eq!(plan_file(&file("a.md", None, 1), Caps { embed: false, ..ALL }), Plan::Refuse(NO_EMBED));
    assert_eq!(plan_file(&file("a.zip", Some("application/zip"), 1), ALL), Plan::Refuse(UNSUPPORTED));
}

#[test]
fn a_picked_path_is_read_inline_linked_with_a_thumbnail_or_refused() {
    assert_eq!(plan_path("/x/shot.png", true), PathPlan::Inline { mime: "image/png".into() });
    assert_eq!(plan_path("/x/shot.png", false), PathPlan::Link { mime: "image/png".into(), thumb: true });
    assert_eq!(plan_path("C:\\x\\main.rs", false), PathPlan::Link { mime: "text/x-rust".into(), thumb: false });
    assert_eq!(plan_path("/x/a.zip", true), PathPlan::Unsupported);
}

#[test]
fn refusals_toast_once_each_in_order() {
    assert_eq!(refusal_toasts(&[UNSUPPORTED, TOO_LARGE, TOO_LARGE]), [TOO_LARGE, UNSUPPORTED]);
    assert!(refusal_toasts(&[]).is_empty());
}

#[test]
fn temp_names_keep_only_safe_characters() {
    assert_eq!(safe_temp_name(""), "pasted-image.png");
    assert_eq!(safe_temp_name("my shot (1).png"), "my_shot_1_.png");
}

#[test]
fn opaque_names_read_as_image_or_screenshot() {
    assert_eq!(humanize_name("pasted-image.png"), "Screenshot");
    assert_eq!(humanize_name("image.png"), "Image");
    assert_eq!(humanize_name("3F2504E0-4F89-11D3-9A0C-0305E82C3301.png"), "Image");
    assert_eq!(humanize_name("{3f2504e0-4f89-whatever}.jpg"), "Image");
    assert_eq!(humanize_name("/tmp/faizui-0a1b-2c3d-screenshot.png"), "Screenshot");
    assert_eq!(humanize_name("faizui-0a1b-x.png"), "Image");
    assert_eq!(humanize_name("diagram.png"), "diagram.png");
    // A multi-byte character where the GUID's dashes would be is no GUID, and no panic.
    assert_eq!(humanize_name("diagramé-final.png"), "diagramé-final.png");
    assert_eq!(humanize_name("abcdefgé-1234-x.png"), "abcdefgé-1234-x.png");
    assert_eq!(humanize_name("a-very-long-file-name-for-the-chip.png"), "a-very-long-file-name-f…");
}

#[test]
fn aria_labels_add_the_real_name_when_the_chip_cuts_it() {
    assert_eq!(aria_label("diagram.png"), "diagram.png");
    assert_eq!(aria_label("pasted-image.png"), "Screenshot");
    assert_eq!(aria_label("a-very-long-file-name-for-the-chip.png"), "a-very-long-file-name-f… (a-very-long-file-name-for-the-chip.png)");
}

#[test]
fn sizes_read_in_kb_under_a_megabyte() {
    assert_eq!(format_size(10), "1 KB");
    assert_eq!(format_size(1536), "2 KB");
    assert_eq!(format_size(1024 * 1024), "1.0 MB");
    assert_eq!(format_size(5 * 1024 * 1024 / 2), "2.5 MB");
    assert_eq!(base64_bytes("AAAA"), 3);
    assert_eq!(base64_bytes("AA=="), 1);
}

#[test]
fn a_linked_image_keeps_its_thumbnail_and_a_temp_file_its_owner() {
    let linked = Attachment::FileRef {
        id: "a".into(),
        name: "pasted-image.png".into(),
        mime_type: "image/png".into(),
        path: "/tmp/faizui-1-pasted-image.png".into(),
        preview_url: Some("data:image/png;base64,AAAA".into()),
        app_owned_temp: true,
    };
    assert_eq!(linked.chip_name(), "Screenshot");
    assert_eq!(linked.owned_temp(), Some("/tmp/faizui-1-pasted-image.png"));
    // The wire block is React's: no thumbnail, no owner flag.
    assert_eq!(
        linked.block(),
        serde_json::json!({ "type": "resource_link", "uri": "file:///tmp/faizui-1-pasted-image.png", "name": "pasted-image.png", "mimeType": "image/png" })
    );
    let image = Attachment::Image { id: "b".into(), name: "x.png".into(), mime_type: "image/png".into(), base64: "AAAA".into() };
    assert!(image.has_preview() && linked.has_preview());
    assert_eq!(image.owned_temp(), None);
    let embed = Attachment::FileEmbed { id: "c".into(), name: "a.md".into(), mime_type: "text/markdown".into(), text: "hi".into(), size: 2 };
    let unthumbed = Attachment::FileRef { id: "d".into(), name: "big.png".into(), mime_type: "image/png".into(), path: "/big.png".into(), preview_url: None, app_owned_temp: false };
    assert!(!embed.has_preview() && !unthumbed.has_preview(), "no picture: a file glyph and the real name");
    assert_eq!(unthumbed.chip_name(), "big.png");
}

#[test]
fn react_attachments_still_read_with_their_extra_fields() {
    let read: Attachment = serde_json::from_value(serde_json::json!({
        "kind": "file-ref", "id": "a", "name": "a.png", "mimeType": "image/png", "path": "/a.png",
        "previewUrl": "data:image/png;base64,AA", "appOwnedTemp": true
    }))
    .expect("a file-ref");
    assert_eq!(read.owned_temp(), Some("/a.png"));
    let embed: Attachment = serde_json::from_value(serde_json::json!({
        "kind": "file-embed", "id": "e", "name": "a.md", "mimeType": "text/markdown", "text": "hi", "size": 2
    }))
    .expect("a file-embed");
    assert_eq!(embed.name(), "a.md");
}

#[test]
fn base64_decodes_what_it_encodes() {
    for len in 0..8 {
        let bytes: Vec<u8> = (0..len).map(|n| (n * 37 + 200) as u8).collect();
        assert_eq!(crate::composer::base64_decode(&crate::composer::base64(&bytes)).as_deref(), Some(&bytes[..]));
    }
    assert_eq!(crate::composer::base64_decode("AQID"), Some(vec![1, 2, 3]));
    assert_eq!(crate::composer::base64_decode("A*=="), None);
}

#[test]
fn the_web_reads_each_file_only_up_to_its_kinds_limit() {
    assert_eq!(read_limit("shot.png", Some("image/png")), MAX_IMAGE_BYTES);
    assert_eq!(read_limit("shot.webp", None), MAX_IMAGE_BYTES, "the type guessed from the name");
    assert_eq!(read_limit("notes.md", None), MAX_EMBED_BYTES);
    assert_eq!(read_limit("data", Some("application/json")), MAX_EMBED_BYTES);
    assert_eq!(read_limit("Makefile", None), MAX_EMBED_BYTES);
    assert_eq!(read_limit("movie.mp4", Some("video/mp4")), 0, "refused by type: never read");
    assert_eq!(read_limit("a.zip", None), 0);
}
