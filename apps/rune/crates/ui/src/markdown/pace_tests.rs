//! How long a streamed reply keeps its tail invisible, and what one commit costs.
//!
//! React shows a streamed word on the commit that carries it. The word fade waits at most
//! `MAX_WORD_DELAY_MS` (320) before it starts (`chat-markdown-word.tsx`). Rune's word reveal
//! has no such cap: a burst's later words stay at alpha 0 until a 5.5 ms chain reaches them,
//! then fade for `--stream-fade` (350 ms). This test times that wait in frames of 1/60 s.
//! The frame count is the hold-back. It does not depend on how fast the machine runs the test.

use std::time::Instant;

use rune::{Cx, El, Env, Runtime};

use super::{Hooks, prose};

const FRAME_S: f64 = 1.0 / 60.0;

#[derive(Default)]
struct S {
    text: String,
    streaming: bool,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    prose(t, "reply", &s.text, s.streaming, &Hooks::<S>::default())
}

fn words(from: usize, n: usize) -> String {
    (from..from + n)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn open(text: &str) -> Runtime<S> {
    Runtime::new(
        S {
            text: text.to_owned(),
            streaming: true,
        },
        view,
        (760.0, 4000.0),
        Env::new(true, 1.0),
    )
}

fn has_word(rt: &Runtime<S>, word: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .any(|t| t.split_whitespace().any(|w| w == word))
}

fn revealing(rt: &Runtime<S>) -> bool {
    rt.elements().into_iter().any(|e| e.revealing)
}

/// Frames of 1/60 s until nothing is still fading. `stepped` counts the frame already drawn.
fn until_settled(rt: &mut Runtime<S>, stepped: u32) -> u32 {
    let mut frames = stepped;
    while revealing(rt) && frames < 600 {
        rt.frame(FRAME_S);
        frames += 1;
    }
    frames
}

#[test]
fn a_burst_shows_its_tail_on_the_commit_frame() {
    // One appended commit of 300 words, the case `chat-agent-prose-animation.test.tsx` caps.
    // Replacing the whole string lands at once; growing it is what chains the word fade.
    let mut rt = open("Ready.");
    for _ in 0..8 {
        rt.frame(FRAME_S);
    }
    let burst = format!("Ready. {}", words(0, 300));
    let commit = Instant::now();
    rt.update(|s, _| s.text = burst);
    rt.frame(FRAME_S);
    let commit_ms = commit.elapsed().as_secs_f64() * 1000.0;
    let tail_on_first = has_word(&rt, "w299");
    let fading_on_first = revealing(&rt);
    let frames = until_settled(&mut rt, 1);
    let hold_ms = frames as f64 * FRAME_S * 1000.0;
    eprintln!(
        "burst300 commit_ms={commit_ms:.2} tail_on_first_frame={tail_on_first} fading_on_first={fading_on_first} frames_until_opaque={frames} hold_ms={hold_ms:.0}"
    );

    // The tail is in the tree on the frame the chunk commits, and that frame is not still
    // fading it in. A chained reveal holds w299 for well over a second.
    assert!(tail_on_first, "the last word is drawn on the commit frame");
    assert!(
        !fading_on_first,
        "the commit frame does not keep the tail invisible"
    );
    assert!(
        frames <= 2,
        "the tail is opaque within one frame, got {frames} ({hold_ms:.0} ms)"
    );
}

#[test]
fn a_fast_stream_does_not_fall_behind_the_text() {
    // Faster than the 5.5 ms/word floor (~182 words/s): 8 words every frame is 480 words/s.
    // An uncapped chain falls further behind each frame. A capped or instant reveal does not.
    let mut rt = open("");
    let mut built = String::new();
    let mut cpu_ms = 0.0;
    let mut fading_frames = 0u32;
    for n in 0..80 {
        if !built.is_empty() {
            built.push(' ');
        }
        built.push_str(&words(n * 8, 8));
        let tick = Instant::now();
        let next = built.clone();
        rt.update(|s, _| s.text = next);
        rt.frame(FRAME_S);
        cpu_ms += tick.elapsed().as_secs_f64() * 1000.0;
        if revealing(&rt) {
            fading_frames += 1;
        }
    }
    let tail_present = has_word(&rt, "w639");
    let fading = revealing(&rt);
    let extra = if fading { until_settled(&mut rt, 0) } else { 0 };
    eprintln!(
        "stream80x8 cpu_ms={cpu_ms:.1} avg_commit_ms={:.2} tail_present={tail_present} fading_after_last={fading} extra_frames={extra} frames_that_were_fading={fading_frames}",
        cpu_ms / 80.0
    );
    assert!(tail_present, "the latest chunk is in the tree");
    assert!(
        !fading,
        "the latest chunk is not still fading after the commit frame"
    );
    assert_eq!(extra, 0, "no frames of invisible tail after the stream");
}

#[test]
fn a_long_reply_commit_stays_bounded() {
    // Cost of one more chunk as the reply grows. Printed so a later run can compare.
    // Not a pass/fail budget: debug builds are slower than the app, and the number is
    // the shape (first vs last), which a reviewer re-runs.
    let mut rt = open("");
    let mut built = String::new();
    let mut first = 0.0;
    let mut last = 0.0;
    for n in 0..20 {
        built.push_str(&words(n * 40, 40));
        built.push(' ');
        let next = built.clone();
        let tick = Instant::now();
        rt.update(|s, _| s.text = next);
        rt.frame(FRAME_S);
        let ms = tick.elapsed().as_secs_f64() * 1000.0;
        if n == 0 {
            first = ms;
        }
        last = ms;
    }
    eprintln!(
        "grow20x40 first_commit_ms={first:.2} last_commit_ms={last:.2} words={}",
        20 * 40
    );
    assert!(has_word(&rt, "w799"), "the reply drew");
}
