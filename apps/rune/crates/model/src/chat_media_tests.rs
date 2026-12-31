use serde_json::json;

use super::{Attachment, ChatClip, ChatImage, ClipKind, ClipSource, ImageSource, Lightbox, MarkdownKind, attachments, block_clip, block_image_source, block_raw_name, image_file_name, markdown_clip, markdown_image, markdown_kind, media_file_name, play_failure};

fn file(path: &str) -> Option<ImageSource> {
    Some(ImageSource::File(path.to_owned()))
}

#[test]
fn a_markdown_image_reads_paths_and_web_addresses() {
    let cwd = Some("/root/game");
    assert_eq!(markdown_image("shots/a.png", cwd), file("/root/game/shots/a.png"));
    assert_eq!(markdown_image("./shots/a b.png", cwd), file("/root/game/shots/a b.png"));
    assert_eq!(markdown_image("/tmp/x.JPG", None), file("/tmp/x.JPG"));
    assert_eq!(markdown_image("file:///tmp/y.webp", None), file("/tmp/y.webp"));
    assert_eq!(markdown_image("C:\\work\\z.png", None), file("C:/work/z.png"));
    assert_eq!(markdown_image("https://x.dev/pic?id=3", None), Some(ImageSource::Web("https://x.dev/pic?id=3".into())));
    assert_eq!(markdown_image("data:image/png;base64,QUJD", None), Some(ImageSource::Data("data:image/png;base64,QUJD".into())));
}

#[test]
fn a_markdown_image_that_cannot_show_is_none() {
    // A relative path without the chat's folder, no image extension, a video, plain http,
    // other schemes and remote shares draw the alt text.
    assert_eq!(markdown_image("shots/a.png", None), None);
    assert_eq!(markdown_image("/tmp/notes.txt", None), None);
    assert_eq!(markdown_image("/tmp/clip.mp4", None), None);
    assert_eq!(markdown_image("https://x.dev/clip.webm", None), None);
    assert_eq!(markdown_image("http://x.dev/a.png", None), None);
    assert_eq!(markdown_image("blob:https://x.dev/1", None), None);
    assert_eq!(markdown_image("//server/share/a.png", None), None);
    assert_eq!(markdown_image("data:video/mp4;base64,AA", None), None);
    assert_eq!(markdown_image("  ", Some("/x")), None);
}

#[test]
fn a_resolved_source_resolves_to_itself() {
    // The cache resolves every key again: an absolute path, a data URL and an address keep theirs.
    for src in ["/root/game/a.png", "data:image/gif;base64,R0lG", "https://x.dev/a"] {
        assert_eq!(markdown_image(src, None).as_ref().map(ImageSource::key), Some(src));
    }
}

#[test]
fn image_blocks_and_image_resources_show_pictures() {
    let inline = json!({ "type": "image", "data": "QUJD", "mimeType": "image/jpeg" });
    assert_eq!(block_image_source(&inline), Some(ImageSource::Data("data:image/jpeg;base64,QUJD".into())));
    let by_uri = json!({ "type": "image", "uri": "file:///tmp/s.png" });
    assert_eq!(block_image_source(&by_uri), file("/tmp/s.png"));
    let blob = json!({ "type": "resource", "resource": { "uri": "file:///tmp/r.webp", "blob": "UklG" } });
    assert_eq!(block_image_source(&blob), Some(ImageSource::Data("data:image/webp;base64,UklG".into())));
    let link = json!({ "type": "resource_link", "uri": "file:///tmp/l.png", "name": "l.png" });
    assert_eq!(block_image_source(&link), file("/tmp/l.png"));
    let web = json!({ "type": "resource_link", "uri": "https://x.dev/a.png?x=1", "mimeType": "image/png" });
    assert_eq!(block_image_source(&web), Some(ImageSource::Web("https://x.dev/a.png?x=1".into())));
}

#[test]
fn files_text_and_video_resources_are_not_pictures() {
    assert_eq!(block_image_source(&json!({ "type": "resource_link", "uri": "file:///tmp/a.rs" })), None);
    assert_eq!(block_image_source(&json!({ "type": "resource", "resource": { "uri": "file:///a.png", "text": "x" } })), None);
    assert_eq!(block_image_source(&json!({ "type": "resource_link", "uri": "file:///a.png", "mimeType": "video/mp4" })), None);
    assert_eq!(block_image_source(&json!({ "type": "audio", "data": "AA" })), None);
    let huge = "A".repeat(super::IMAGE_MAX_BYTES / 3 * 4 + 8);
    assert_eq!(block_image_source(&json!({ "type": "image", "data": huge })), None, "past the inline cap");
}

#[test]
fn a_message_lists_its_attachments_in_order() {
    let blocks = vec![
        json!({ "type": "text", "text": "look" }),
        json!({ "type": "image", "data": "QUJD", "mimeType": "image/png" }),
        json!({ "type": "resource_link", "uri": "file:///w/src/main.rs", "mimeType": "text/x-rust" }),
        json!({ "type": "resource", "resource": { "uri": "file:///w/notes.md", "text": "# hi" } }),
    ];
    assert_eq!(
        attachments(&blocks),
        vec![
            Attachment::Image(ChatImage { name: "Image".into(), source: ImageSource::Data("data:image/png;base64,QUJD".into()) }),
            Attachment::File { name: "main.rs".into(), mime: Some("text/x-rust".into()) },
            Attachment::Text { name: "notes.md".into(), text: "# hi".into() },
        ]
    );
    let long = "x".repeat(super::MAX_INLINE_RESOURCE_TEXT + 5);
    let cut = attachments(&[json!({ "type": "resource", "resource": { "text": long } })]);
    let Attachment::Text { text, .. } = &cut[0] else { panic!("{cut:?}") };
    assert!(text.ends_with("\n…") && text.chars().count() == super::MAX_INLINE_RESOURCE_TEXT + 2);
}

#[test]
fn block_names_follow_the_renderer() {
    assert_eq!(block_raw_name(&json!({ "type": "image", "name": "shot.png" })), "shot.png");
    assert_eq!(block_raw_name(&json!({ "type": "resource_link", "uri": "file:///a/my%20file.txt?x#y" })), "my file.txt");
    assert_eq!(block_raw_name(&json!({ "type": "image" })), "Image");
    assert_eq!(block_raw_name(&json!({ "type": "audio" })), "audio");
}

#[test]
fn saved_image_names_are_safe_and_keep_an_image_extension() {
    assert_eq!(image_file_name("shot.png", ""), "shot.png");
    assert_eq!(image_file_name("a/b:c", "image/jpeg"), "a_b_c.jpg");
    assert_eq!(image_file_name("Screenshot. ", "image/webp"), "Screenshot.webp");
    assert_eq!(image_file_name("", ""), "image.png");
    assert_eq!(image_file_name("x\u{7}y", "image/svg+xml"), "xy.svg");
    let named = |name: &str, source: ImageSource| media_file_name(&ChatImage { name: name.into(), source });
    assert_eq!(named("Image", ImageSource::File("/w/out/plot.png".into())), "plot.png");
    assert_eq!(named("Chart", ImageSource::Web("https://x.dev/i/pic%201.webp?s=2".into())), "pic 1.webp");
    assert_eq!(named("Chart", ImageSource::Web("https://x.dev/render".into())), "Chart.png");
    assert_eq!(named("Image", ImageSource::Data("data:image/gif;base64,R0lG".into())), "Image.gif");
}

#[test]
fn the_viewer_pages_between_the_ends() {
    let image = |n: &str| ChatImage { name: n.into(), source: ImageSource::File(format!("/{n}.png")) };
    assert_eq!(Lightbox::open(Vec::new(), 0), None);
    let mut lb = Lightbox::open(vec![image("a"), image("b"), image("c")], 9).expect("open");
    assert_eq!((lb.index(), lb.counter().as_deref()), (2, Some("3 of 3")), "the start index clamps");
    assert!(lb.has_prev() && !lb.has_next());
    assert!(!lb.step(1), "next stops at the last image");
    assert!(lb.step(-1) && lb.step(-1));
    assert_eq!((lb.current().name.as_str(), lb.counter().as_deref()), ("a", Some("1 of 3")));
    assert!(!lb.step(-1));
    let single = Lightbox::open(vec![image("a")], 0).expect("open");
    assert_eq!(single.counter(), None, "one image shows no counter");
}

#[test]
fn a_cache_key_is_not_decoded_again() {
    // `![x](/w/100%25.png)` resolves to the key `/w/100%.png`; the key names that file as is.
    assert_eq!(markdown_image("/w/100%25.png", None), file("/w/100%.png"));
    assert_eq!(ImageSource::from_key("/w/100%.png"), file("/w/100%.png"));
    assert_eq!(ImageSource::from_key("C:/w/a.png"), file("C:/w/a.png"));
    assert_eq!(ImageSource::from_key("https://x.dev/a"), Some(ImageSource::Web("https://x.dev/a".into())));
    assert_eq!(ImageSource::from_key("relative.png"), None);
    assert_eq!(ImageSource::from_key("//server/a.png"), None);
    assert_eq!(ImageSource::from_key("/w/notes.txt"), None);
}

#[test]
fn an_extreme_step_stops_at_the_ends() {
    let image = |n: &str| ChatImage { name: n.into(), source: ImageSource::File(format!("/{n}.png")) };
    let mut lb = Lightbox::open(vec![image("a"), image("b"), image("c")], 2).expect("open");
    assert!(!lb.step(isize::MAX));
    assert!(lb.step(isize::MIN) && lb.index() == 0);
}

#[test]
fn a_markdown_video_or_audio_is_a_clip_and_a_still_image_is_not() {
    assert_eq!(markdown_kind("https://x.dev/clip.webm"), MarkdownKind::Video);
    assert_eq!(markdown_kind("data:audio/mpeg;base64,QQ"), MarkdownKind::Audio);
    assert_eq!(markdown_kind("https://x.dev/pic"), MarkdownKind::Image);
    assert_eq!(markdown_kind("song.mp3"), MarkdownKind::Image, "an audio extension is not a media kind");
    let video = markdown_clip("https://cdn.example/demo.mp4", "demo", None).expect("https video");
    assert_eq!(video.kind, ClipKind::Video);
    assert_eq!(video.source, ClipSource::Web("https://cdn.example/demo.mp4".into()));
    assert!(!video.source.waits_for_play());
    let local = markdown_clip("out/demo.mp4", "demo", Some("/proj")).expect("local video");
    assert_eq!(local.source, ClipSource::File("/proj/out/demo.mp4".into()));
    assert!(local.source.waits_for_play());
    let audio = markdown_clip("data:audio/wav;base64,QQ", "tone", None).expect("audio data");
    assert_eq!(audio.kind, ClipKind::Audio);
    assert!(matches!(audio.source, ClipSource::Data(_)));
    assert_eq!(markdown_clip("https://x.dev/song.mp3", "song", None), None, "https audio is a card");
    assert_eq!(markdown_clip("data:video/mp4,AAAA", "raw", None), None, "a video data URL must be base64");
    assert_eq!(markdown_clip("https://x.dev/a.png", "a", None), None);
}

#[test]
fn video_and_audio_blocks_play_inline_and_the_rest_stay_cards() {
    let video = json!({ "type": "resource_link", "uri": "https://cdn.example/demo.mp4", "name": "demo.mp4" });
    let clip = block_clip(&video).expect("https video");
    assert_eq!(clip, ChatClip { name: "demo.mp4".into(), kind: ClipKind::Video, source: ClipSource::Web("https://cdn.example/demo.mp4".into()) });
    let local = json!({ "type": "resource_link", "uri": "file:///tmp/demo.mp4", "name": "demo.mp4" });
    assert!(block_clip(&local).is_some_and(|c| c.source.waits_for_play()));
    let audio = json!({ "type": "audio", "data": "QUJD", "mimeType": "audio/wav", "name": "tone.wav" });
    assert!(block_clip(&audio).is_some_and(|c| c.kind == ClipKind::Audio && matches!(c.source, ClipSource::Data(_))));
    assert_eq!(block_clip(&json!({ "type": "audio", "mimeType": "audio/wav" })), None, "audio without bytes");
    assert_eq!(block_clip(&json!({ "type": "resource_link", "uri": "https://x.dev/song.mp3", "mimeType": "audio/mpeg" })), None);
    assert_eq!(block_clip(&json!({ "type": "image", "data": "QUJD", "mimeType": "image/png" })), None);
    let blocks = vec![video, audio, json!({ "type": "resource_link", "uri": "file:///w/src/main.rs", "mimeType": "text/x-rust" })];
    let listed = attachments(&blocks);
    assert!(matches!(listed[0], Attachment::Video(_)));
    assert!(matches!(listed[1], Attachment::Audio(_)));
    assert!(matches!(listed[2], Attachment::File { .. }));
    assert_eq!(play_failure("demo.mp4", "NOT_FOUND"), "demo.mp4 was not found");
    assert_eq!(play_failure("demo.mp4", "FILE_TOO_LARGE"), "demo.mp4 is too large to play inline");
    assert_eq!(play_failure("demo.mp4", "READ_ERROR"), "demo.mp4 couldn't be read");
}

#[test]
fn a_tilde_is_a_folder_name_as_in_react() {
    // React's `resolveLocalImagePath` (chat and editor preview) has no home expansion: `~` is
    // an ordinary path segment, joined to the chat's folder like any relative path.
    assert_eq!(markdown_image("~/shots/a.png", Some("/work/project")), file("/work/project/~/shots/a.png"));
    assert_eq!(markdown_image("~/x.png", None), None);
}

/// An agent can write a broken link. The message must still draw, with the file shown as a plain attachment.
#[test]
fn a_file_link_with_a_broken_escape_is_not_an_image_and_breaks_nothing() {
    for uri in ["file:///%", "file:///w/50%.png", "file:///w/%zz.png", "file:///w/%e0%a4.png"] {
        assert_eq!(markdown_image(uri, None), None, "{uri} in Markdown");
        let link = json!({ "type": "resource_link", "uri": uri, "name": "bad" });
        assert_eq!(block_image_source(&link), None, "{uri} as an attachment");
    }
    assert_eq!(markdown_image("file:///w/50%25.png", None), file("/w/50%.png"), "the same name, escaped as it should be, shows");
}
