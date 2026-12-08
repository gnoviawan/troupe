use model::chat_media::{ChatClip, ClipKind, ClipSource};
use ui::chat::playable::ClipFace;

use super::ChatClips;

fn file_video() -> ChatClip {
    ChatClip {
        name: "demo.mp4".into(),
        kind: ClipKind::Video,
        source: ClipSource::File("/tmp/demo.mp4".into()),
    }
}

#[test]
fn a_local_video_waits_for_play_then_asks_for_its_bytes() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    assert!(matches!(clips.face(&file_video()), ClipFace::Prompt));
    let (files, _) = clips.pump();
    assert!(files.is_empty(), "nothing is read before Play");
    clips.play("/tmp/demo.mp4");
    let (files, web) = clips.pump();
    assert_eq!(files, vec!["/tmp/demo.mp4".to_owned()]);
    assert!(web.is_empty());
    assert!(clips.deliver("/tmp/demo.mp4", &Err(("NOT_FOUND".into(), "gone".into()))));
    let ClipFace::Failed(text) = clips.face(&file_video()) else {
        panic!("expected the refusal")
    };
    assert_eq!(text, "demo.mp4 was not found");
}

#[test]
fn an_https_video_is_a_player_slot_before_it_is_fetched() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    let clip = ChatClip {
        name: "remote".into(),
        kind: ClipKind::Video,
        source: ClipSource::Web("https://cdn.example/a.mp4".into()),
    };
    assert!(matches!(clips.face(&clip), ClipFace::Stage));
    let (files, web) = clips.pump();
    assert!(
        files.is_empty() && web.is_empty(),
        "preload none does not fetch"
    );
}
