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
    assert!(matches!(clips.face(&file_video(), ""), ClipFace::Prompt));
    let (files, _) = clips.pump();
    assert!(files.is_empty(), "nothing is read before Play");
    clips.play("/tmp/demo.mp4");
    let (files, web) = clips.pump();
    assert_eq!(files, vec!["/tmp/demo.mp4".to_owned()]);
    assert!(web.is_empty());
    assert!(clips.deliver("/tmp/demo.mp4", &Err(("NOT_FOUND".into(), "gone".into()))));
    let ClipFace::Failed(text) = clips.face(&file_video(), "") else {
        panic!("expected the refusal")
    };
    assert_eq!(text, "demo.mp4 was not found");
}

#[test]
fn a_clip_that_cannot_start_says_it_could_not_be_read() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    let clip = file_video();
    clips.slots.borrow_mut().insert(
        clip.source.key().to_owned(),
        super::Slot {
            clip: clip.clone(),
            phase: super::Phase::Loading,
            seen: false,
            autoplay: false,
            started: true,
        },
    );
    super::report_open_failure(
        &clips.tx,
        &clips.wake,
        clip.source.key().to_owned(),
        &"thread limit",
    );
    let _ = clips.pump();
    let ClipFace::Failed(text) = clips.face(&clip, "") else {
        panic!("expected the failure")
    };
    assert_eq!(text, "demo.mp4 couldn't be read");
}

#[test]
fn audio_that_does_not_start_says_it_could_not_be_read() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    let clip = ChatClip {
        name: "tone.wav".into(),
        kind: ClipKind::Audio,
        source: ClipSource::Data("data:audio/wav,QQ==".into()),
    };
    clips.slots.borrow_mut().insert(
        clip.source.key().to_owned(),
        super::Slot {
            clip: clip.clone(),
            phase: super::Phase::Loading,
            seen: false,
            autoplay: false,
            started: true,
        },
    );
    {
        let mut slots = clips.slots.borrow_mut();
        let slot = slots.get_mut(clip.source.key()).expect("the slot");
        super::fail_audio(slot, "ffplay missing");
    }
    let ClipFace::Failed(text) = clips.face(&clip, "") else {
        panic!("expected the failure")
    };
    assert_eq!(text, "tone.wav couldn't be read");
    assert!(!clips.playback_tick());
}

#[test]
fn an_https_video_is_a_player_slot_before_it_is_fetched() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    let clip = ChatClip {
        name: "remote".into(),
        kind: ClipKind::Video,
        source: ClipSource::Web("https://cdn.example/a.mp4".into()),
    };
    assert!(matches!(clips.face(&clip, ""), ClipFace::Stage));
    let (files, web) = clips.pump();
    assert!(
        files.is_empty() && web.is_empty(),
        "preload none does not fetch"
    );
}

#[test]
fn two_messages_with_the_same_video_get_separate_players() {
    let clips = ChatClips::new(std::sync::Arc::new(|| {}));
    let clip = ChatClip {
        name: "remote".into(),
        kind: ClipKind::Video,
        source: ClipSource::Web("https://cdn.example/a.mp4".into()),
    };
    assert!(matches!(clips.face(&clip, "m1"), ClipFace::Stage));
    assert!(matches!(clips.face(&clip, "m2"), ClipFace::Stage));
    let keys: Vec<String> = clips.pages.borrow().keys().cloned().collect();
    assert_eq!(
        keys,
        vec![
            ui::chat::playable::page_key("m1", "https://cdn.example/a.mp4"),
            ui::chat::playable::page_key("m2", "https://cdn.example/a.mp4"),
        ]
    );
    clips.pump();
    assert!(clips.pages.borrow().values().all(|player| !player.parked));
    // Only the first message is on screen. The second player's element pauses on its own.
    assert!(matches!(clips.face(&clip, "m1"), ClipFace::Stage));
    clips.pump();
    let pages = clips.pages.borrow();
    assert!(!pages[&ui::chat::playable::page_key("m1", clip.source.key())].parked);
    assert!(pages[&ui::chat::playable::page_key("m2", clip.source.key())].parked);
    assert_eq!(pages.len(), 2);
}
