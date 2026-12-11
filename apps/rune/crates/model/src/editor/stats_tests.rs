use super::{Stats, document_stats, format};

#[test]
fn counts_words_outside_frontmatter_and_fences_at_200_wpm() {
    let markdown = format!("---\ntitle: Ignore me\n---\n# Hello world\n\n```ts\nconst x = 1\n```\n{}", "go ".repeat(399));
    let stats = document_stats(&markdown);
    assert_eq!(stats.words, 401);
    assert_eq!(stats.minutes, 3);
    assert_eq!(format(Stats { words: 1, minutes: 1 }), "1 word · 1 min read");
}

#[test]
fn a_minute_is_at_least_one_and_every_200_words_adds_one() {
    assert_eq!(document_stats(""), Stats { words: 0, minutes: 1 });
    assert_eq!(document_stats(&"word ".repeat(200)), Stats { words: 200, minutes: 1 });
    assert_eq!(document_stats(&"word ".repeat(201)), Stats { words: 201, minutes: 2 });
}

#[test]
fn the_label_groups_thousands_and_pluralizes_words() {
    assert_eq!(format(Stats { words: 0, minutes: 1 }), "0 words · 1 min read");
    assert_eq!(format(Stats { words: 2, minutes: 1 }), "2 words · 1 min read");
    assert_eq!(format(Stats { words: 1_234, minutes: 7 }), "1,234 words · 7 min read");
}

#[test]
fn an_unterminated_fence_eats_the_rest_and_a_longer_fence_keeps_its_shorter_lines() {
    let unterminated = document_stats("Keep this\n```\nnot this\n");
    assert_eq!(unterminated.words, 2, "Keep this");
    let longer = document_stats("````\n```\nstill code\n````\nafter\n");
    assert_eq!(longer.words, 1, "a four-backtick fence keeps a three-backtick line inside");
    let tildes = document_stats("~~~\ncode\n~~~\nprose\n");
    assert_eq!(tildes.words, 1);
}

#[test]
fn frontmatter_only_counts_when_it_is_closed_at_the_top() {
    assert_eq!(document_stats("---\na: b\n---\nBody\n").words, 1);
    assert_eq!(document_stats("---\na: b\n").words, 2, "--- a: b is prose");
    assert_eq!(document_stats("Intro\n---\na: b\n---\n").words, 3, "not at the top");
    assert_eq!(document_stats("---\n---\nBody\n").words, 1, "an empty block");
}

#[test]
fn markdown_punctuation_and_word_edges_follow_react() {
    assert_eq!(document_stats("state-of-the-art").words, 4, "`-` is punctuation, not inside a word");
    assert_eq!(document_stats("don't").words, 1);
    assert_eq!(document_stats("v1.2").words, 1);
    assert_eq!(document_stats("**bold** _italic_").words, 2);
}
