use super::super::Reader;
use super::{BOX_MAX_H, line_count, thought_markdown, thought_texts};

#[test]
fn texts_join_non_empty_thoughts_with_a_blank_line() {
    assert_eq!(thought_texts(["First", "", "Second"]), "First\n\nSecond");
    assert_eq!(thought_texts(["", ""]), "");
}

#[test]
fn lines_count_only_non_blank_lines() {
    assert_eq!(line_count(""), 0);
    assert_eq!(line_count("one\n\n  \ntwo\nthree"), 3);
}

#[test]
fn single_newlines_become_hard_breaks_and_bold_titles_their_own_paragraph() {
    assert_eq!(thought_markdown("a\nb"), "a  \nb");
    assert_eq!(thought_markdown("a\n\nb"), "a\n\nb");
    assert_eq!(thought_markdown("Done.\n**Next step**\nRead it"), "Done.\n\n**Next step**  \nRead it");
    assert_eq!(thought_markdown("x\n**bold** and more"), "x  \n**bold** and more", "only a bold-only line is a title");
}

#[test]
fn fenced_code_is_left_alone() {
    let src = "Look:\n```rust\nlet a = 1;\nlet b = 2;\n```\nafter\nthis";
    assert_eq!(thought_markdown(src), "Look:  \n```rust\nlet a = 1;\nlet b = 2;\n```\nafter  \nthis");
}

#[test]
fn a_group_opens_while_streaming_until_the_reader_picks() {
    let mut reader = Reader::default();
    assert!(reader.is_thought_open("t", true), "open while it streams");
    assert!(!reader.is_thought_open("t", false), "folded once something follows");
    reader.toggle_thought("t", true);
    assert!(!reader.is_thought_open("t", true), "the reader's pick holds over streaming");
    reader.toggle_thought("t", false);
    assert!(reader.is_thought_open("t", false));
}

#[test]
fn closing_a_group_resets_more_and_overflow_survives_expanding() {
    let mut reader = Reader::default();
    assert!(reader.measure_thought("t", BOX_MAX_H + 40.0), "clipping text offers More");
    assert!(!reader.measure_thought("t", BOX_MAX_H + 80.0), "no change while it still clips");
    reader.toggle_thought_expanded("t");
    assert!(!reader.measure_thought("t", 20.0), "an expanded box keeps its collapsed measure");
    assert!(reader.thought_overflows("t"), "so Less stays");
    reader.toggle_thought("t", false);
    reader.toggle_thought("t", false);
    assert!(!reader.is_thought_expanded("t"), "closing the group collapses it again");
}
