//! Streamdown's word fade (`chat-agent-prose.tsx` `STREAMDOWN_ANIMATED`): words that reach a
//! streaming reply fade in; a settled reply and a thought never do.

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
        thought_prose(t, "think", &s.text, s.streaming, &hooks)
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

#[test]
fn new_words_of_a_streaming_reply_fade_in() {
    let rt = grow(true, false, "The first words", " and then some more of them");
    let fading = revealing(&rt);
    assert!(fading.iter().any(|t| t.contains("some more")), "the new words fade in: {fading:?}");
}

#[test]
fn new_words_in_a_streaming_table_fade_in() {
    let rt = grow(true, false, "| a | b |\n| - | - |\n| 1 | 2 |\n", "| three | four |\n");
    let fading = revealing(&rt);
    assert!(fading.iter().any(|t| t.contains("three")), "the new row fades in: {fading:?}");
}

#[test]
fn words_still_fading_when_a_new_segment_opens_finish_their_fade() {
    // The chunk ends the prose run and opens a table segment after it: the prose run is no
    // longer the live segment, yet its new words keep fading.
    let rt = grow(true, false, "The first words", " and then some more\n\n| a | b |\n| - | - |\n");
    let fading = revealing(&rt);
    assert!(fading.iter().any(|t| t.contains("some more")), "the earlier segment's words still fade: {fading:?}");
}

#[test]
fn the_fade_ends_within_the_stream_fade() {
    let mut rt = grow(true, false, "The first words", " and then some more of them");
    for _ in 0..60 {
        rt.frame(1.0 / 30.0);
    }
    assert!(revealing(&rt).is_empty(), "two seconds on, every word has landed");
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
fn a_streaming_code_block_does_not_fade_while_the_prose_after_it_does() {
    // Streamdown's animate plugin skips text under `pre`; prose and tables still fade.
    let rt = grow(true, false, "Intro words\n\n```rust\nlet a = 1;\n", "let fresh_value = 2;\n```\n\nThen some closing words");
    let fading = revealing(&rt);
    assert!(fading.iter().any(|t| t.contains("closing words")), "the prose after the fence fades in: {fading:?}");
    assert!(!fading.iter().any(|t| t.contains("fresh_value") || t.contains("let a")), "code text never fades: {fading:?}");
}

#[test]
fn a_streaming_reply_under_reduced_motion_does_not_fade() {
    // `chat-agent-prose.tsx`: `animated={reduced ? false : STREAMDOWN_ANIMATED}`.
    crate::base::shimmer_text::sync_reduced_motion(true);
    let rt = grow(true, false, "The first words", " and then some more of them");
    let fading = revealing(&rt);
    crate::base::shimmer_text::sync_reduced_motion(false);
    assert!(fading.is_empty(), "reduced motion shows new words at once: {fading:?}");
}
