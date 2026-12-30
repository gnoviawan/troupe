//! A streaming reply shows new words on the frame they arrive. A settled reply and a thought
//! do the same. Nothing is held for a word fade (`stream_reveal`).

use rune::{Cx, El, Env, Runtime};

use super::{Hooks, prose, thought_prose};

#[derive(Default)]
struct S {
    text: String,
    streaming: bool,
    thought: bool,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let hooks = Hooks::<S>::default();
    if s.thought {
        thought_prose(t, "think", &s.text, s.streaming, &hooks, false)
    } else {
        prose(t, "reply", &s.text, s.streaming, &hooks)
    }
}

/// A reply that streams `first`, then gets `more` appended, one frame later.
fn grow(streaming: bool, thought: bool, first: &str, more: &str) -> Runtime<S> {
    let mut rt = Runtime::new(S { text: first.to_owned(), streaming, thought }, view, (600.0, 800.0), Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 30.0);
    }
    rt.update(|s, _| s.text.push_str(more));
    rt.frame(1.0 / 120.0);
    rt
}

fn revealing(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.revealing).filter_map(|e| e.text).collect()
}

fn shown(rt: &Runtime<S>) -> String {
    rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

#[test]
fn new_words_of_a_streaming_reply_show_on_the_arrival_frame() {
    let rt = grow(true, false, "The first words", " and then some more of them");
    let text = shown(&rt);
    assert!(text.contains("some more"), "the new words are drawn: {text}");
    assert!(revealing(&rt).is_empty(), "they are not held for a fade: {:?}", revealing(&rt));
}

#[test]
fn new_words_in_a_streaming_table_show_on_the_arrival_frame() {
    let rt = grow(true, false, "| a | b |\n| - | - |\n| 1 | 2 |\n", "| three | four |\n");
    let text = shown(&rt);
    assert!(text.contains("three"), "the new row is drawn: {text}");
    assert!(revealing(&rt).is_empty(), "the new row is not held for a fade: {:?}", revealing(&rt));
}

#[test]
fn words_of_an_earlier_segment_stay_shown_when_a_new_segment_opens() {
    // The chunk ends the prose run and opens a table segment after it.
    let rt = grow(true, false, "The first words", " and then some more\n\n| a | b |\n| - | - |\n");
    let text = shown(&rt);
    assert!(text.contains("some more"), "the earlier segment stays drawn: {text}");
    assert!(revealing(&rt).is_empty(), "opening a segment does not start a fade: {:?}", revealing(&rt));
}

#[test]
fn the_arrival_frame_is_already_caught_up() {
    let rt = grow(true, false, "The first words", " and then some more of them");
    assert!(revealing(&rt).is_empty(), "one frame on, every new word has landed");
}

#[test]
fn a_settled_reply_never_fades() {
    let rt = grow(false, false, "The first words", " and then some more of them");
    assert!(revealing(&rt).is_empty(), "settled markdown is not replayed");
}

#[test]
fn a_streaming_thought_does_not_fade() {
    // `ThoughtGroup` renders its Streamdown with `animated={false}`.
    let rt = grow(true, true, "Looking at the code", " and the tests next to it");
    assert!(revealing(&rt).is_empty());
}

#[test]
fn a_streaming_code_block_and_the_prose_after_it_show_together() {
    let rt = grow(true, false, "Intro words\n\n```rust\nlet a = 1;\n", "let fresh_value = 2;\n```\n\nThen some closing words");
    let text = shown(&rt);
    assert!(text.contains("closing words"), "the prose after the fence is drawn: {text}");
    assert!(text.contains("fresh_value"), "the new code is drawn: {text}");
    assert!(revealing(&rt).is_empty(), "neither the code nor the prose fades: {:?}", revealing(&rt));
}

#[test]
fn a_streaming_reply_under_reduced_motion_shows_at_once() {
    // The same arrival frame as motion allowed. Reduced motion must not bring the fade back.
    crate::base::shimmer_text::sync_reduced_motion(true);
    let rt = grow(true, false, "The first words", " and then some more of them");
    let fading = revealing(&rt);
    let text = shown(&rt);
    crate::base::shimmer_text::sync_reduced_motion(false);
    assert!(text.contains("some more"), "reduced motion still draws the new words: {text}");
    assert!(fading.is_empty(), "reduced motion shows new words at once: {fading:?}");
}
