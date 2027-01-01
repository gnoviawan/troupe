//! Words that are kept: nothing is drawn again while they would look the same, a piece of an answer
//! draws only the part that grows, and each thing they show draws them again.

use std::rc::Rc;

use rune::{Cx, El, Env, Image, Runtime, col};

use super::{Hooks, Kept, Mentions, kept_prose, probe};

const KEY: &str = "md-t-1";
/// The code in the middle settles the words before it while the last ones are still written.
const SAID: &str = "[Bima](member:bima) counted, see ![shot](https://img.test/shot.png)\n\n```\nlet bags = 90;\n```\n\nNinety";

struct S {
    said: String,
    /// What else the words are made from.
    of: u32,
    streaming: bool,
    picture: Option<Image>,
    copied: bool,
    dark: bool,
    small: bool,
    chip: bool,
    pane: &'static str,
    zoomed_from: Option<&'static str>,
    other: u32,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", s.dark);
    let (picture, copied, chip, pane) = (s.picture.clone(), s.copied, s.chip, s.pane);
    let hooks = Hooks::<S> {
        images: Rc::new(move |_: &str| picture.clone()),
        copied: Some(Rc::new(move |_: &str| copied)),
        on_copy: Some(Rc::new(|_: &mut S, _: &str, _, _: &mut rune::Tx| ())),
        on_table_zoom: Rc::new(move |s: &mut S, _| s.zoomed_from = Some(pane)),
        scope: Rc::from(pane),
        body_font: s.small.then(|| crate::chat::sizes::speaker(false, 400.0)),
        mentions: Some(Mentions { pill: Rc::new(move |url: &str| (chip && url.starts_with("member:")).then(|| (crate::mention_pill(t), None))), key: u64::from(chip) }),
        ..Hooks::default()
    };
    col().child(rune::text(s.other.to_string())).child(kept_prose(t, KEY, (&s.said, s.of), s.streaming, &Kept::new(&hooks), || s.said.clone()))
}

fn shows(said: &str, streaming: bool) -> Runtime<S> {
    let s = S {
        said: said.to_owned(),
        of: 0,
        streaming,
        picture: None,
        copied: false,
        dark: false,
        small: false,
        chip: false,
        pane: "left",
        zoomed_from: None,
        other: 0,
    };
    let mut rt = Runtime::new(s, view, (700.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

/// How often words were drawn again after `change`. What was kept and would look different is an error.
fn drawn_after(rt: &mut Runtime<S>, change: impl FnOnce(&mut S)) -> usize {
    let before = probe::builds();
    rt.update(|s, _| change(s));
    settle(rt);
    assert_eq!(rune::memo::region_warnings(), Vec::<String>::new());
    probe::builds() - before
}

fn says(rt: &Runtime<S>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

#[test]
fn words_are_kept_while_something_else_changes() {
    for streaming in [false, true] {
        let mut rt = shows(SAID, streaming);
        assert_eq!(drawn_after(&mut rt, |s| s.other = 7), 0);
        assert!(says(&rt, "7") && says(&rt, "Ninety"));
    }
}

#[test]
fn a_piece_of_an_answer_draws_only_what_grows() {
    let mut rt = shows(SAID, true);
    assert_eq!(drawn_after(&mut rt, |s| s.said.push_str(" bags.")), 1, "what stands before the code is kept");
    assert!(says(&rt, "Ninety bags.") && says(&rt, "counted"));
}

#[test]
fn the_end_of_an_answer_and_other_names_in_it_draw_it_again() {
    let mut rt = shows(SAID, true);
    assert_eq!(drawn_after(&mut rt, |s| s.streaming = false), 1);
    assert_eq!(drawn_after(&mut rt, |s| s.of = 1), 1);
}

/// While it is written, the part before the code is kept by itself and has to be drawn again as well.
#[test]
fn what_an_answer_looks_like_draws_all_of_it_again() {
    let changes: [fn(&mut S); 4] = [|s| s.dark = true, |s| s.small = true, |s| s.chip = true, |s| s.pane = "right"];
    for (streaming, all) in [(false, 1), (true, 3)] {
        for change in changes {
            let mut rt = shows(SAID, streaming);
            assert_eq!(drawn_after(&mut rt, change), all, "streaming: {streaming}");
        }
    }
}

#[test]
fn a_picture_that_comes_and_a_copied_tick_draw_their_words_again() {
    // Code can be copied once the answer is whole, so nothing asks for the tick before.
    for (streaming, picture, tick) in [(false, 1, 1), (true, 2, 0)] {
        let mut rt = shows(SAID, streaming);
        assert_eq!(drawn_after(&mut rt, |s| s.picture = Some(crate::test_image::png())), picture);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "image"));
        assert_eq!(drawn_after(&mut rt, |s| s.copied = true), tick);
        assert_eq!(drawn_after(&mut rt, |s| s.copied = false), tick);
    }
}

#[test]
fn a_button_in_kept_words_does_what_it_does_where_they_are_now() {
    let mut rt = shows("| a | b |\n|---|---|\n| 1 | 2 |", false);
    assert_eq!(drawn_after(&mut rt, |s| s.pane = "right"), 1);
    let (x, y) = rt.find("table-fullscreen").expect("the button of the table");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.zoomed_from, Some("right"));
}
