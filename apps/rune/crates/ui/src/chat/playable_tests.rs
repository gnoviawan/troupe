use std::cell::RefCell;
use std::rc::Rc;

use model::chat_media::{ChatClip, ClipKind, ClipSource};
use rune::{col, Cx, El, Env, Runtime};

use super::{view, ClipFace, OnPlay};

struct S {
    played: Rc<RefCell<Vec<String>>>,
}

fn draw(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let play: OnPlay<S> = {
        let played = s.played.clone();
        Rc::new(move |_: &mut S, key| played.borrow_mut().push(key.to_owned()))
    };
    let item = ChatClip {
        name: "demo.mp4".into(),
        kind: ClipKind::Video,
        source: ClipSource::File("/tmp/demo.mp4".into()),
    };
    col().child(view(t, "clip", &item, ClipFace::Prompt, &play, false).expect("draws"))
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..5 {
        rt.frame(1.0 / 30.0);
    }
}

#[test]
fn a_local_video_is_a_play_button_until_it_is_asked() {
    let played = Rc::new(RefCell::new(Vec::new()));
    let seen = played.clone();
    let mut rt = Runtime::new(S { played }, draw, (760.0, 400.0), Env::new(true, 1.0));
    settle(&mut rt);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Play video: demo.mp4"))
        .expect("the play button");
    assert_eq!((button.rect[2], button.rect[3]), (192.0, 96.0));
    let (x, y) = (button.rect[0] + 10.0, button.rect[1] + 10.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(seen.borrow().as_slice(), ["/tmp/demo.mp4"]);
}

fn draw_audio(_s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let play: OnPlay<S> = Rc::new(|_, _| {});
    let item = ChatClip {
        name: "tone.wav".into(),
        kind: ClipKind::Audio,
        source: ClipSource::Data("data:audio/wav;base64,QQ".into()),
    };
    col().child(
        view(
            t,
            "tone",
            &item,
            ClipFace::Audio {
                playing: false,
                at: 0.0,
                end: 0.0,
            },
            &play,
            false,
        )
        .expect("draws"),
    )
}

#[test]
fn the_browser_audio_bar_is_a_300_by_54_slot() {
    let played = Rc::new(RefCell::new(Vec::new()));
    let mut rt = Runtime::new(S { played }, draw_audio, (760.0, 400.0), Env::new(true, 1.0));
    settle(&mut rt);
    let elements = rt.elements();
    let bar = elements
        .iter()
        .find(|e| e.label.as_deref() == Some("Play tone.wav"))
        .expect("the audio bar");
    assert_eq!((bar.rect[2], bar.rect[3]), (300.0, 54.0));
    let texts: Vec<String> = elements.into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Play"), "a play control");
    assert!(texts.iter().any(|t| t == "0:00 / 0:00"), "the time");
}

#[test]
fn audio_draws_nothing_while_it_loads() {
    let t = theme::tokens("termul", true);
    let play: OnPlay<S> = Rc::new(|_, _| {});
    let item = ChatClip {
        name: "tone.wav".into(),
        kind: ClipKind::Audio,
        source: ClipSource::Data("data:audio/wav;base64,QQ".into()),
    };
    assert!(view(t, "a", &item, ClipFace::Quiet, &play, false).is_none());
}
