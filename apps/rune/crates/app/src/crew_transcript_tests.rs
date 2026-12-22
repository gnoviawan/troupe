//! The Crew transcript while a reply streams: nothing below the words covers them, on any frame
//! of the motion a new line sets off.
use rune::{Cx, El, Env, Runtime, col, text};
use serde_json::json;

use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::tests::{present, runtime_with};
use crate::{State, crew};

const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (820.0, 900.0), (390.0, 844.0)];
const FRAME: f64 = 1.0 / 60.0;

fn words(count: usize) -> String {
    const SOME: [&str; 8] = [
        "the", "parcel", "left", "Bandung", "this", "morning", "and", "arrives",
    ];
    (0..count)
        .map(|n| SOME[n % SOME.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// How far down the text under `part` of the tree is drawn, and its laid-out height. A text's
/// box can lag its words while it moves, so this reads the words' own height, cut where a clip
/// cuts them.
fn drawn<S: 'static>(rt: &Runtime<S>, part: &str) -> (f32, f32) {
    let (mut end, mut height) = (f32::MIN, 0.0);
    for e in rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.path.contains(part))
    {
        let Some([_, h]) = e.text_size else { continue };
        let mut bottom = e.rect[1] + e.inset[1] + h;
        if e.visible[3] + 0.5 < e.rect[3] {
            bottom = bottom.min(e.visible[1] + e.visible[3]);
        }
        end = end.max(bottom);
        height += h;
    }
    assert!(height > 0.0, "no text under {part}");
    (end, height)
}

fn top<S: 'static>(rt: &Runtime<S>, key: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is on screen"))
        .rect[1]
}

fn reply(s: &mut State, count: usize, streaming: bool) {
    let messages = s
        .session
        .chat
        .acp
        .messages
        .get_mut("crew-mia")
        .expect("the chat");
    *messages.last_mut().expect("the reply") = serde_json::from_value(json!({
        "id": "a2", "role": "agent", "blocks": [{"type": "text", "text": words(count)}],
        "streaming": streaming, "timestamp": 4.0
    }))
    .expect("a message");
}

/// Streams the last reply longer, then settles it, checking every frame that `next` starts at or
/// below the end of the drawn words.
fn stream_above(scene: fn(&mut State), next: &str) {
    for size in SIZES {
        for start in [3, 40, 110] {
            let mut s = State::default();
            scene(&mut s);
            reply(&mut s, start, true);
            let mut rt = runtime_with(s, size);
            rt.settle_all();
            rt.frame(FRAME);
            let before = drawn(&rt, "md-a2").1;
            let check = |rt: &Runtime<State>, when: &str| {
                let (end, top) = (drawn(rt, "md-a2").0, top(rt, next));
                assert!(
                    top >= end - 0.5,
                    "{next} at {top} covers words that end at {end}: {size:?}, {start} words, {when}"
                );
            };
            check(&rt, "at rest");
            for chunk in 1..=4 {
                rt.update(|s, _| reply(s, start + chunk * 12, true));
                rt.frame(0.0);
                check(&rt, "as the chunk lands");
                for n in 0..8 {
                    rt.frame(FRAME);
                    check(&rt, &format!("chunk {chunk}, frame {n}"));
                }
            }
            assert!(drawn(&rt, "md-a2").1 > before, "the chunks added a line");
            rt.update(|s, _| reply(s, start + 60, false));
            for n in 0..60 {
                rt.frame(FRAME);
                check(&rt, &format!("settling, frame {n}"));
            }
            rt.settle_all();
            rt.frame(FRAME);
            check(&rt, "settled");
        }
    }
}

#[test]
fn a_streaming_reply_is_never_covered_by_the_working_row() {
    stream_above(crew::working_scene, "crew-working-crew-mia");
}

fn answered_scene(s: &mut State) {
    crew::approval_chat_scene(s);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    let mut list = ledger(s);
    list[0]["state"] = json!("answered");
    // After the reply on screen (timestamp 4), so the result sits right under its text.
    list[0]["answer"] = json!({"optionId": "allow", "at": 5, "edited": false});
    s.apply(requests_frame(list));
}

#[test]
fn a_streaming_reply_is_never_covered_by_an_approvals_result() {
    stream_above(answered_scene, "crew-approval-result-perm-mia");
}

/// The reply is followed by one tool call.
fn steps_scene(s: &mut State) {
    crew::simple_scene(s);
    let step = serde_json::from_value(
        json!({"toolCallId": "send", "title": "Send the reply", "status": "completed", "timestamp": 5.0}),
    );
    let tools = s
        .session
        .chat
        .acp
        .tool_calls
        .get_mut("crew-mia")
        .expect("the tools");
    tools.push(step.expect("a tool"));
}

#[test]
fn a_streaming_reply_is_never_covered_by_its_steps() {
    stream_above(steps_scene, "crew-steps-crew-mia-send");
}

#[test]
fn one_step_reads_as_one_step() {
    let mut s = State::default();
    steps_scene(&mut s);
    let rt = runtime_with(s, SIZES[0]);
    assert!(present(&rt, "crew-steps-crew-mia-send"));
    let label = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.label)
    };
    assert_eq!(
        label("crew-steps-crew-mia-send").as_deref(),
        Some("What I did, 1 step")
    );
    assert_eq!(
        label("crew-steps-crew-mia-search").as_deref(),
        Some("What I did, 2 steps")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("What I did · 1 step"))
    );
}

struct Column {
    growth: bool,
    words: usize,
}

fn column(s: &Column, _cx: &mut Cx<Column>) -> El {
    let rows = col()
        .key("rows")
        .w(200.0)
        .gap(20.0)
        .child(
            col()
                .key("reply")
                .w_full()
                .child(text(words(s.words)).wrap()),
        )
        .child(text("next").key("next"));
    if s.growth {
        rows.growth(rune::GrowthSpec::default())
    } else {
        rows
    }
}

/// The cause, on its own: the row below a plain column's growing text glides to its new place
/// over words that already drew. Also shows that `drawn` sees the overlap.
#[test]
fn a_plain_column_covers_new_lines_and_a_growth_stack_does_not() {
    for growth in [false, true] {
        let mut rt = Runtime::new(
            Column { growth, words: 4 },
            column,
            (400.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(FRAME);
        rt.update(|s, _| s.words = 60);
        rt.frame(0.0);
        let covered = top(&rt, "next") < drawn(&rt, "reply").0 - 0.5;
        assert_eq!(covered, !growth, "growth stack: {growth}");
    }
}
