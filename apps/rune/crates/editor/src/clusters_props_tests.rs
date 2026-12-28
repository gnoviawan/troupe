//! Property test for characters of several code points under the caret (#3012).

use proptest::prelude::*;
use proptest::sample::select;

use crate::{Command, Editor, Motion, Selection};

/// Characters as a reader sees them (as CodeMirror does: U+0903 is one of its own), and what Backspace leaves of each.
const CHARACTERS: [(&str, &str); 15] = [
    ("\u{903}", ""),
    ("a", ""), (" ", ""), ("(", ""), ("中", ""), ("\n", ""), ("é", ""),
    ("e\u{301}", "e"), ("a\u{302}\u{323}", "a\u{302}"), ("👍", ""), ("👍🏽", "👍"), ("👨\u{200d}👩\u{200d}👧", ""), ("❤\u{fe0f}", ""), ("🇮🇩", ""), ("x", ""),
];

fn editor(text: &str, caret: usize) -> Editor {
    let mut editor = Editor::new(text);
    editor.apply(Command::Select(Selection::caret(caret)), 0.0);
    editor
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Left and Right go past each character as a whole, also with Shift. Delete takes all of it,
    /// and Backspace too, but for an accent or a skin tone, which go first. Nothing else changes.
    #[test]
    fn the_caret_never_cuts_a_character(characters in prop::collection::vec(select(&CHARACTERS[..]), 1..12)) {
        // An indent has rules of its own.
        let text = format!("-{}", characters.iter().map(|(c, _)| *c).collect::<String>());
        let mut stops = vec![1];
        for (character, _) in &characters {
            stops.push(stops[stops.len() - 1] + character.chars().count());
        }
        for extend in [false, true] {
            let mut ed = editor(&text, 1);
            for &stop in &stops[1..] {
                ed.apply(Command::Move { motion: Motion::Right, extend }, 0.0);
                prop_assert_eq!(ed.selection().head, stop, "Right in {:?}", text);
            }
            for &stop in stops.iter().rev().skip(1) {
                ed.apply(Command::Move { motion: Motion::Left, extend }, 0.0);
                prop_assert_eq!(ed.selection().head, stop, "Left in {:?}", text);
            }
        }
        let chars: Vec<char> = text.chars().collect();
        for (at, (_, left)) in characters.iter().enumerate() {
            let around = |middle: &str| [chars[..stops[at]].iter().collect::<String>(), middle.to_owned(), chars[stops[at + 1]..].iter().collect()].concat();
            let mut ed = editor(&text, stops[at]);
            ed.apply(Command::Delete, 0.0);
            prop_assert_eq!(ed.text(), around(""), "Delete at {} in {:?}", stops[at], text);
            let line = text.chars().take(stops[at]).collect::<String>();
            if line.rsplit('\n').next().is_some_and(|line| !line.trim().is_empty()) {
                let mut ed = editor(&text, stops[at + 1]);
                ed.apply(Command::Backspace, 0.0);
                prop_assert_eq!(ed.text(), around(left), "Backspace at {} in {:?}", stops[at + 1], text);
            }
        }
    }

    /// Up and Down never land inside a character either, and always go on, also over wrapped rows.
    #[test]
    fn a_move_by_row_lands_between_characters(rows in prop::collection::vec(prop::collection::vec(select(&CHARACTERS[..]).prop_filter("a row", |(c, _)| *c != "\n"), 0..8), 2..5), at in any::<prop::sample::Index>(), down in any::<bool>(), wrap in prop::option::of(2usize..6)) {
        let rows: Vec<Vec<&str>> = rows.iter().map(|row| row.iter().map(|(c, _)| *c).collect()).collect();
        let text = rows.iter().map(|row| row.concat()).collect::<Vec<_>>().join("\n");
        let mut stops = vec![0];
        for character in rows.join(&"\n") {
            stops.push(stops[stops.len() - 1] + character.chars().count());
        }
        let mut ed = editor(&text, *at.get(&stops));
        ed.set_wrap(wrap.unwrap_or(0));
        let end = if down { text.chars().count() } else { 0 };
        for _ in 0..text.chars().count() + 1 {
            let before = ed.selection().head;
            ed.apply(Command::Move { motion: if down { Motion::Down } else { Motion::Up }, extend: false }, 0.0);
            let head = ed.selection().head;
            prop_assert!(stops.contains(&head), "{:?} at {}", text, head);
            prop_assert!(head == end || if down { head > before } else { head < before }, "{:?} stays at {}", text, head);
        }
    }
}

#[test]
fn backspace_in_an_indent_goes_to_the_step_before() {
    for (indent, left) in [("  ", ""), ("   ", "  "), ("\t   ", "\t  "), ("\t", ""), (" \t", " "), ("\t \t  ", "\t \t")] {
        let mut ed = editor(&format!("{indent}x"), indent.chars().count());
        ed.apply(Command::Backspace, 0.0);
        assert_eq!(ed.text(), format!("{left}x"), "{indent:?}");
    }
}

#[test]
fn a_move_gives_up_the_selection_at_its_side() {
    // "two" on the second of three lines.
    let side = |motion| {
        let mut ed = Editor::new("one\ntwo\nsix");
        ed.apply(Command::Select(Selection { anchor: 4, head: 7 }), 0.0);
        ed.apply(Command::Move { motion, extend: false }, 0.0);
        assert!(ed.selection().is_empty());
        ed.selection().head
    };
    for motion in [Motion::Left, Motion::WordLeft, Motion::Up, Motion::PageUp(1)] {
        assert_eq!(side(motion), 4, "{motion:?}");
    }
    for motion in [Motion::Right, Motion::WordRight, Motion::Down, Motion::PageDown(1)] {
        assert_eq!(side(motion), 7, "{motion:?}");
    }
}

#[test]
fn a_character_is_one_column_for_clicks_and_moves_by_row() {
    let ed = Editor::new("e\u{301}👨\u{200d}👩\u{200d}👧🇮🇩🇳🇱x");
    let starts = [0, 2, 7, 9, 11, 12];
    for (column, &at) in starts.iter().enumerate() {
        assert_eq!(ed.columns_between(0, at), column);
        assert_eq!(ed.at_column(0, column, 12), at);
    }
    assert_eq!((ed.at_column(0, 9, 12), ed.at_column(0, 9, 7)), (12, 7), "not past the row's end");

    // Rows of three columns: the caret stays in the second one.
    let mut ed = editor("e\u{301}abc1234", 2);
    ed.set_wrap(3);
    ed.apply(Command::Move { motion: Motion::Down, extend: false }, 0.0);
    assert_eq!(ed.selection().head, 5);
    ed.apply(Command::Move { motion: Motion::Up, extend: false }, 0.0);
    assert_eq!(ed.selection().head, 2);
}

#[test]
fn an_accent_on_a_space_belongs_to_it() {
    let mut ed = editor(" \u{301}x", 3);
    ed.apply(Command::Move { motion: Motion::LineStart, extend: false }, 0.0);
    assert_eq!(ed.selection().head, 0, "Home");
    ed.apply(Command::DeleteWordForward, 0.0);
    assert_eq!(ed.text(), "x");
}

/// Each step looks at the code points before the caret once.
#[test]
fn a_very_long_character_is_passed_at_once() {
    let started = std::time::Instant::now();
    for long in ["\u{301}", "\u{200d}", "🇮🇩"] {
        let text = format!("a{}", long.repeat(10_000));
        let mut ed = editor(&text, text.chars().count());
        for command in [Command::Move { motion: Motion::Left, extend: false }, Command::Move { motion: Motion::Right, extend: false }, Command::Backspace, Command::Delete] {
            ed.apply(command, 0.0);
        }
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
}
