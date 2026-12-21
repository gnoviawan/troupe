use model::chat_media::{ChatClip, ChatImage, ClipKind, ClipSource, ImageSource};
use ui::chat::playable::ClipFace;

use crate::State;
use crate::chat_images::{ChatImages, Wanted};

fn store() -> std::rc::Rc<ChatImages> {
    ChatImages::new(std::sync::Arc::new(|| {}))
}

/// A 1x1 PNG.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn a_file_image_is_read_once_through_the_host_and_then_shows() {
    let images = store();
    assert!(images.get("/w/out/plot.png").is_none(), "nothing until the read lands");
    assert!(images.get("/w/out/plot.png").is_none());
    assert_eq!(images.take_wanted(), Wanted { files: vec!["/w/out/plot.png".into()], web: Vec::new() }, "asked twice, read once");
    assert_eq!(images.take_wanted(), Wanted::default(), "a read on its way is not asked again");
    assert!(images.get("/w/out/plot.png").is_none());
    assert_eq!(images.take_wanted(), Wanted::default());
    assert!(images.loaded("/w/out/plot.png", Some(PNG.to_vec())));
    let picture = images.get("/w/out/plot.png").expect("the read decodes");
    assert_eq!(picture.wait().ok(), Some([1, 1]));
    assert_eq!(images.bytes_for("/w/out/plot.png").as_deref(), Some(&PNG[..]), "Download saves the bytes read");
    assert!(!images.loaded("/w/other.png", None), "a read the chat never asked for is not its");
}

#[test]
fn a_refused_read_shows_nothing_and_other_sources_are_not_read() {
    let images = store();
    let _ = images.get("/w/missing.png");
    let _ = images.get("relative.png");
    let _ = images.get("/w/notes.txt");
    assert_eq!(images.take_wanted().files, vec!["/w/missing.png".to_owned()], "only an absolute image path is read");
    assert!(images.loaded("/w/missing.png", None));
    assert!(images.get("/w/missing.png").is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_web_image_is_fetched_by_the_desktop_app() {
    let images = store();
    assert!(images.get("https://x.dev/a.png").is_none());
    assert_eq!(images.take_wanted(), Wanted { files: Vec::new(), web: vec!["https://x.dev/a.png".into()] });
}

#[test]
fn a_data_image_decodes_in_process_and_its_bytes_save() {
    let images = store();
    let url = "data:image/png;base64,iVBORw0KGgo=";
    assert!(images.get(url).is_some());
    assert_eq!(images.take_wanted(), Wanted::default());
    assert_eq!(images.bytes_for(url), Some(vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
}

#[test]
fn the_viewer_opens_pages_and_closes_with_its_overlay() {
    let mut s = State::default();
    let image = |n: &str| ChatImage { name: n.into(), source: ImageSource::File(format!("/w/{n}")) };
    s.open_lightbox(Vec::new(), 0);
    assert!(s.session.chat.lightbox.is_none(), "no images, no viewer");
    s.open_lightbox(vec![image("a.png"), image("b.png")], 1);
    assert!(s.overlays.is_open(ui::chat::lightbox::LIGHTBOX));
    assert_eq!(s.session.chat.lightbox.as_ref().map(|v| v.index()), Some(1));
    s.lightbox_step(-1);
    assert_eq!(s.session.chat.lightbox.as_ref().map(|v| v.index()), Some(0));
    s.close_lightbox();
    assert!(s.session.chat.lightbox.is_none() && !s.overlays.is_open(ui::chat::lightbox::LIGHTBOX));
}

#[test]
fn a_file_with_a_literal_percent_is_read_and_shows() {
    let images = store();
    let _ = images.get("/w/100%.png");
    assert_eq!(images.take_wanted().files, vec!["/w/100%.png".to_owned()], "the resolved key is not decoded again");
    assert!(images.loaded("/w/100%.png", Some(PNG.to_vec())));
    assert!(images.get("/w/100%.png").is_some());
}

#[test]
fn a_clip_with_no_host_says_it_could_not_be_read() {
    let mut s = State::default();
    let file = ChatClip {
        name: "demo.mp4".into(),
        kind: ClipKind::Video,
        source: ClipSource::File("/tmp/demo.mp4".into()),
    };
    let web = ChatClip {
        name: "remote.mp4".into(),
        kind: ClipKind::Video,
        source: ClipSource::Web("https://cdn.example/a.mp4".into()),
    };
    assert!(matches!(s.session.chat.clips.face(&file, ""), ClipFace::Prompt));
    let _ = s.session.chat.clips.face(&web, "");
    s.session.chat.clips.play("/tmp/demo.mp4");
    s.session.chat.clips.play("https://cdn.example/a.mp4");
    s.pump_chat_images();
    let ClipFace::Failed(file_text) = s.session.chat.clips.face(&file, "") else {
        panic!("the file clip stays on Loading")
    };
    let ClipFace::Failed(web_text) = s.session.chat.clips.face(&web, "") else {
        panic!("the web clip stays on Loading")
    };
    assert_eq!(file_text, "demo.mp4 couldn't be read");
    assert_eq!(web_text, "remote.mp4 couldn't be read");
}

/// While the viewer is open, the whole-UI zoom keys (whatever they are bound to) zoom the picture.
#[test]
fn the_ui_zoom_shortcuts_name_the_viewers_zoom() {
    use rune::{Key, KeyEvent, Mods};
    use ui::chat::lightbox::ZoomKey;
    let s = State::default();
    let mac = crate::keys::platform().mac;
    let chord = |c: char| KeyEvent { key: Key::Command(c), mods: Mods { ctrl: !mac, cmd: true, ..Mods::default() } };
    assert_eq!(crate::chat_lightbox::zoom_shortcut(&s, &chord('=')), Some(ZoomKey::In));
    assert_eq!(crate::chat_lightbox::zoom_shortcut(&s, &chord('-')), Some(ZoomKey::Out));
    assert_eq!(crate::chat_lightbox::zoom_shortcut(&s, &chord('0')), Some(ZoomKey::Fit));
    assert_eq!(crate::chat_lightbox::zoom_shortcut(&s, &chord('l')), None, "other shortcuts stay the app's");
}
