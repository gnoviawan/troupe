//! Faces V2: the generator against the approved design's own output, the layers, the raster
//! cache, and which faces move.

use std::sync::Arc;
use std::time::{Duration, Instant};

use model::crew_face::{Face, FaceState};
use rune::{Cx, El, Env, Runtime, col};
use sha1::{Digest, Sha1};

use super::{Faces, Layer, Look, Motion, SCALE, Size, size_for, svg};
use crate::base::shimmer_text::sync_reduced_motion;
use crate::markdown::{Hooks, probe};
use crate::test_image::{late_png, png, png_sized};

/// `portraitFace(face, state, mini)` from the design file (`crew-faces-v2.html`), run in Node
/// with its clip-path counter at zero: `kind.tone.mood.mark.gear state mini length sha1`.
const DESIGN: &str = "\
0.0.0.1.1 0 0 2943 a41c85b2118c8cd7570addba8cc2893df91d1b20
1.3.1.0.4 0 0 1774 329fdbc6bced52e31b05d2ab6dc58444efa23d0e
2.6.0.0.3 0 0 1795 e4c6362ae7cc62d5f322de9d72e635a038d0fb1a
3.2.2.2.0 0 0 2195 3f796046847e86a63b119cc35fc9bad06152acbd
4.4.1.0.2 0 0 2262 d415da6f80aa42ca9737f712139cbedb773a4292
5.5.0.0.5 0 0 1592 c52b9fb1d40bbcf6598777c273052267c1abe84a
0.0.0.1.1 1 0 2946 e5dc470544965e642d4943e3ead433e4197b6c48
0.0.0.1.1 2 0 2952 6a5d852a3c3bf81b5105328818f447ca87c62b5b
0.0.0.1.1 0 1 2657 c7d4ae8498f89c810a765a41bd935006fd7a904d
1.3.1.0.4 1 1 1578 6dd5c8183512b13253eef125ececff6816c76116
2.6.0.0.3 2 1 1939 fa228282be55f4ac99a14e5d3b180938a797b985
3.2.3.2.0 0 0 2178 466c5235f919b02363c06b07ff13a1cd0207c292
4.4.1.0.2 1 1 2144 fc0681f28cb2a99d7aad72bfaf32735caa80d97e
5.5.1.1.5 0 0 1760 1a69a4888177c0f11f169b3178e00651e723e234
1.7.3.1.2 0 1 2400 3c0df26f2d7e1cde7b08c42d1b5f7cd9d337d1ef
2.1.2.1.4 1 0 1859 0fa0e7ac367141bd32f7c8b31f4a8417e2d805fc
3.4.0.1.3 2 0 2532 6a7c463741b3d32548d871927f165e7b3644e999
5.0.2.2.1 2 1 2601 c4b7be48290776eb552687e62bfd810ac9f4a645";

fn sha1(text: &str) -> String {
    Sha1::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn state(n: &str) -> FaceState {
    FaceState::ALL[n.parse::<usize>().expect("state")]
}

#[test]
fn a_whole_face_is_the_design_s_own_svg() {
    for line in DESIGN.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let face = Face::parse(&format!("face2:{}", f[0])).expect("face");
        let size = if f[2] == "1" {
            Size::Mini
        } else {
            Size::Normal
        };
        let drawn = svg(face, state(f[1]), size, Layer::Whole);
        assert_eq!(
            (drawn.len().to_string(), sha1(&drawn)),
            (f[3].to_owned(), f[4].to_owned()),
            "{line}\n{drawn}"
        );
    }
}

#[test]
fn the_same_face_always_draws_the_same_svg() {
    for seed in 0..60 {
        let face = Face::from_seed(seed);
        for st in FaceState::ALL {
            for size in [Size::Mini, Size::Normal, Size::Preview] {
                for layer in [
                    Layer::Whole,
                    Layer::Body,
                    Layer::Eyes,
                    Layer::Shut,
                    Layer::Loved,
                    Layer::Hearts,
                ] {
                    let a = svg(face, st, size, layer);
                    assert_eq!(a, svg(face, st, size, layer));
                    assert!(a.starts_with("<svg ") && a.ends_with("</svg>"));
                    assert_eq!(a.matches("<g").count(), a.matches("</g>").count(), "{a}");
                }
            }
        }
    }
}

#[test]
fn the_layers_split_the_eyes_from_the_body() {
    let face = Face::new(0, 0, 0, 0, 0);
    let eye = r##"<ellipse cx="79" cy="129" rx="12" ry="17" fill="#10141d"/>"##;
    let fur = r##"fill="#83baff""##;
    let whole = svg(face, FaceState::Idle, Size::Normal, Layer::Whole);
    let body = svg(face, FaceState::Idle, Size::Normal, Layer::Body);
    let eyes = svg(face, FaceState::Idle, Size::Normal, Layer::Eyes);
    let shut = svg(face, FaceState::Idle, Size::Normal, Layer::Shut);
    assert!(whole.contains(eye) && whole.contains(fur));
    assert!(
        !body.contains(eye) && body.contains(fur),
        "the body has no eyes"
    );
    assert!(
        eyes.contains(eye) && !eyes.contains(fur),
        "the eyes have no body"
    );
    assert!(!shut.contains(eye) && shut.contains("M67 130h24") && shut.contains(fur));
    let loved = svg(face, FaceState::Idle, Size::Preview, Layer::Loved);
    assert!(loved.contains("affection") && !loved.contains(eye));
    assert_eq!(
        svg(face, FaceState::Idle, Size::Preview, Layer::Hearts)
            .matches("class=\"heart\"")
            .count(),
        3
    );
    let done = svg(face, FaceState::Done, Size::Normal, Layer::Body);
    assert_eq!(done.matches("twinkle").count(), 3, "done sparkles");
    assert!(!svg(face, FaceState::Done, Size::Mini, Layer::Body).contains("twinkle"));
    assert!(
        !svg(face, FaceState::Idle, Size::Mini, Layer::Eyes).contains("fill=\"#fffbf0\""),
        "a mini face has no eye lights"
    );
}

#[test]
fn the_edge_is_the_head_and_the_ears_with_a_line_of_one_point() {
    let face = Face::new(0, 0, 2, 0, 4);
    let edge = svg(face, FaceState::Idle, Size::Mini, Layer::Edge(16));
    let whole = svg(face, FaceState::Idle, Size::Mini, Layer::Whole);
    let shapes = |of: &str| of.split("<path d=\"").skip(1).filter_map(|p| p.split('"').next().map(str::to_owned)).collect::<Vec<_>>();
    assert!(edge.contains(r#"stroke-width="16""#));
    assert!(shapes(&edge).iter().all(|d| whole.contains(d.as_str())), "it follows the drawing");
    assert!(!edge.contains("#fffbf0"), "none of the light parts");
    let view_box = |of: &str| of.split("viewBox=").nth(1).and_then(|v| v.split(" role").next()).map(str::to_owned);
    assert_eq!(view_box(&edge), view_box(&whole), "it lies exactly under the face");

    let faces = faces();
    let _ = faces.view(face, FaceState::Idle, 28.0, Motion::Still);
    assert_eq!(faces.built(), 1);
    let _ = faces.view_edged(face, FaceState::Idle, 28.0, Motion::Still);
    assert_eq!(faces.built(), 2, "the same face, and its line");
    let key = |k: &super::Key| k.layer == Layer::Edge(16);
    assert!(faces.images.borrow().keys().any(key), "1 pt outside a face of 28 pt");
}

fn faces() -> Faces {
    Faces::new(Arc::new(|| {}))
}

#[test]
fn a_repeat_frame_draws_no_svg() {
    let faces = faces();
    let face = Face::new(1, 3, 1, 0, 4);
    for motion in [Motion::Ambient, Motion::Still, Motion::Preview { taps: 2 }] {
        for st in FaceState::ALL {
            let _ = faces.view(face, st, 32.0, motion);
            let _ = faces.view(face, st, 120.0, motion);
        }
    }
    let first = faces.built();
    assert!(first > 0);
    for _ in 0..3 {
        for motion in [Motion::Ambient, Motion::Still, Motion::Preview { taps: 2 }] {
            for st in FaceState::ALL {
                let _ = faces.view(face, st, 32.0, motion);
                let _ = faces.view(face, st, 120.0, motion);
            }
        }
    }
    assert_eq!(faces.built(), first, "every later frame is a cache hit");
    let _ = faces.view(face, FaceState::Idle, 48.0, Motion::Ambient);
    assert!(faces.built() > first, "a new size is a new raster");
}

struct S {
    face: Face,
    state: FaceState,
    side: f32,
    motion: Motion,
    reduced: bool,
    faces: Faces,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_reduced_motion(s.reduced);
    col().child(s.faces.view(s.face, s.state, s.side, s.motion))
}

/// A frame as the app has it: its poll builds the page again only when a face arrived.
fn polled(rt: &mut Runtime<S>) {
    if rt.state.faces.arrived() {
        rt.update(|_, _| ());
    }
    rt.frame(0.0);
}

/// The kind the library gives a picture among the things it paints.
const PICTURE: f32 = 7.0;

/// The pictures a person sees, and of each whether it is one of [`was_there`]. None may be half
/// there.
fn shown(rt: &Runtime<S>) -> Vec<bool> {
    let painted = rt.instances().iter().filter(|i| i.fill[3] > 0.0);
    painted
        .inspect(|i| assert_eq!(i.fill[3], 1.0, "nothing fades"))
        .filter(|i| i.params[1] == PICTURE)
        .map(|i| i.rect[2] > i.rect[3] * 1.5)
        .collect()
}

const SIDE: f32 = 64.0;

fn look(face: Face, state: FaceState, side: f32, base: Layer) -> Look {
    let px = (side * SCALE).round() as u32;
    Look { face, state, size: size_for(side, Motion::Ambient), px, base, edged: false }
}

/// Gives `faces` every picture of `look`, but `late` only once what this returns is called.
fn arrives(faces: &Faces, look: Look, late: Option<Layer>) -> impl FnOnce() + use<> {
    let mut release = None;
    for layer in look.layers() {
        let image = if Some(layer) == late {
            let (image, ready) = late_png();
            release = Some(ready);
            image
        } else {
            png()
        };
        faces.images.borrow_mut().insert(look.key(layer), image);
    }
    move || {
        if let Some(ready) = release {
            ready();
        }
    }
}

/// Gives `faces` every picture of `look`, ready and wider than high, so that a test knows them
/// from the square ones of [`arrives`].
fn was_there(faces: &Faces, look: Look) {
    for layer in look.layers() {
        faces.images.borrow_mut().insert(look.key(layer), png_sized(2, 1));
    }
}

fn page(faces: Faces, face: Face, state: FaceState, motion: Motion) -> Runtime<S> {
    let s = S { face, state, side: SIDE, motion, reduced: false, faces };
    let mut rt = Runtime::new(s, view, (300.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn a_face_comes_whole_or_not_at_all() {
    let face = Face::new(0, 0, 0, 0, 1);
    let cases = [
        (Motion::Ambient, Layer::Body, Layer::Body),
        (Motion::Ambient, Layer::Body, Layer::Eyes),
        (Motion::Ambient, Layer::Body, Layer::Shut),
        (Motion::Still, Layer::Whole, Layer::Whole),
        (Motion::Asleep, Layer::Shut, Layer::Shut),
    ];
    for (motion, base, late) in cases {
        let faces = faces();
        let ready = arrives(&faces, look(face, FaceState::Idle, SIDE, base), Some(late));
        let mut rt = page(faces, face, FaceState::Idle, motion);
        polled(&mut rt);
        assert_eq!(shown(&rt), Vec::<bool>::new(), "{late:?} is missing, so nothing of the face is there");
        ready();
        assert!(!rt.state.faces.settled(), "the page was built without it: too early for a picture of it");
        polled(&mut rt);
        assert!(!shown(&rt).is_empty(), "{late:?} is there, and so is the face");
        assert!(rt.state.faces.settled());
        assert!(!rt.state.faces.arrived(), "nothing more to build");
    }
}

#[test]
fn a_face_stays_until_its_next_one_is_whole() {
    // With closed happy eyes it does not blink, so its sleeping picture is new as well.
    let face = Face::new(0, 0, 2, 0, 1);
    let cases = [
        (FaceState::Working, SIDE, Motion::Ambient, Layer::Body),
        (FaceState::Done, SIDE, Motion::Ambient, Layer::Body),
        (FaceState::Idle, SIDE, Motion::Asleep, Layer::Shut),
        (FaceState::Idle, SIDE, Motion::Still, Layer::Whole),
        (FaceState::Idle, 96.0, Motion::Ambient, Layer::Body),
    ];
    for (state, side, motion, base) in cases {
        let faces = faces();
        was_there(&faces, look(face, FaceState::Idle, SIDE, Layer::Body));
        let ready = arrives(&faces, look(face, state, side, base), Some(base));
        let mut rt = page(faces, face, FaceState::Idle, Motion::Ambient);
        let before = shown(&rt);
        assert_eq!(before, [true, true], "the body and its eyes");
        rt.update(move |s, _| (s.state, s.side, s.motion) = (state, side, motion));
        rt.frame(0.0);
        assert_eq!(shown(&rt), before, "{state:?} {side} {motion:?}: the face that was there");
        ready();
        polled(&mut rt);
        assert!(!shown(&rt).is_empty());
        assert!(!shown(&rt).contains(&true), "{state:?} {side} {motion:?}: all of the new one");
    }
}

#[test]
fn a_tap_waits_for_its_whole_reaction() {
    let face = Face::new(0, 0, 0, 0, 1);
    let faces = faces();
    let still = Look { size: Size::Preview, ..look(face, FaceState::Idle, SIDE, Layer::Body) };
    arrives(&faces, still, None)();
    let ready = arrives(&faces, Look { base: Layer::Loved, ..still }, Some(Layer::Loved));
    let mut rt = page(faces, face, FaceState::Idle, Motion::Preview { taps: 1 });
    assert!(!shown(&rt).is_empty(), "the face is there");
    assert!(rt.find("crew-face-hop-1").is_none());
    ready();
    polled(&mut rt);
    assert!(rt.find("crew-face-hop-1").is_some());
}

/// A row of Code's talk is kept as it was drawn. It must not keep a face that was missing.
#[test]
fn a_kept_row_is_built_again_when_its_face_is_whole() {
    fn kept(s: &S, _: &mut Cx<S>) -> El {
        let row = || col().key("row").child(s.faces.view(s.face, s.state, s.side, s.motion));
        col().child(probe::cached("row".to_owned(), "row".to_owned(), 0, &Hooks::<S>::default(), row))
    }
    let face = Face::new(0, 0, 0, 0, 1);
    let faces = faces();
    let ready = arrives(&faces, look(face, FaceState::Idle, SIDE, Layer::Body), Some(Layer::Body));
    let s = S { face, state: FaceState::Idle, side: SIDE, motion: Motion::Ambient, reduced: false, faces };
    let mut rt = Runtime::new(s, kept, (300.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(shown(&rt).is_empty());
    ready();
    polled(&mut rt);
    assert!(!shown(&rt).is_empty());
}

/// How many of the face's parts loop after a few frames.
fn moving(state: FaceState, side: f32, motion: Motion, reduced: bool, face: Face) -> usize {
    let s = S {
        face,
        state,
        side,
        motion,
        reduced,
        faces: faces(),
    };
    let mut rt = Runtime::new(s, view, (300.0, 300.0), Env::new(true, 1.0));
    let late = Instant::now() + Duration::from_secs(30);
    rt.frame(0.0);
    while !rt.state.faces.settled() {
        assert!(Instant::now() < late, "the face was never drawn");
        std::thread::sleep(Duration::from_millis(5));
        polled(&mut rt);
    }
    rt.frame(0.5);
    let n = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.loop_phase.is_some())
        .count();
    sync_reduced_motion(false);
    n
}

#[test]
fn a_face_is_awake_on_its_first_frames() {
    for seed in 0..400 {
        let blink = super::motion::blink(Face::from_seed(seed).phase());
        for at in [0.0, 0.016, 0.1] {
            assert_eq!(blink.sample(at), 0.0, "seed {seed} at {at}s");
        }
    }
}

#[test]
fn faces_move_by_state_and_size() {
    let sweet = Face::new(0, 0, 0, 0, 1);
    let happy = Face::new(0, 0, 2, 0, 1);
    use FaceState::{Done, Idle, Working};
    assert_eq!(
        moving(Idle, 96.0, Motion::Ambient, false, sweet),
        3,
        "a bob, a glance and a blink"
    );
    assert_eq!(
        moving(Idle, 32.0, Motion::Ambient, false, sweet),
        1,
        "a rail face only blinks"
    );
    assert_eq!(
        moving(Idle, 32.0, Motion::Ambient, false, happy),
        0,
        "closed happy eyes do not blink"
    );
    assert_eq!(
        moving(Working, 32.0, Motion::Ambient, false, sweet),
        3,
        "a nod, reading eyes and a blink"
    );
    assert_eq!(
        moving(Done, 32.0, Motion::Ambient, false, sweet),
        1,
        "a hop, eyes closed in a smile"
    );
    for st in [Idle, Working, Done] {
        assert_eq!(moving(st, 96.0, Motion::Still, false, sweet), 0);
        assert_eq!(moving(st, 96.0, Motion::Asleep, false, sweet), 0, "a sleeper holds still");
        assert_eq!(
            moving(st, 96.0, Motion::Ambient, true, sweet),
            0,
            "reduced motion holds every face still"
        );
    }
    assert_eq!(
        moving(Idle, 120.0, Motion::Preview { taps: 1 }, false, sweet),
        6,
        "a tap adds the hop, the loved frame and the hearts"
    );
    assert_eq!(
        moving(Idle, 120.0, Motion::Preview { taps: 1 }, true, sweet),
        0
    );
}
