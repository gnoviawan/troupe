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

#[test]
fn words_are_letter_and_number_runs_not_other_alphabetic_marks() {
    // React's `\p{L}\p{N}`: a combining vowel mark ends a word, so Devanagari counts per
    // consonant run where `char::is_alphanumeric` keeps the mark inside the word.
    assert_eq!(document_stats("हिन्दी भाषा").words, 5);
    assert_eq!(document_stats("ⓐⓑ ½ ² Ⅻ").words, 3, "circled letters are symbols; fractions and numerals count");
}

#[test]
fn frontmatter_is_stripped_only_when_it_reads_as_a_yaml_map() {
    assert_eq!(document_stats("---\ntitle: Hello\n---\nBody\n").words, 1, "a map is front matter");
    assert_eq!(document_stats("---\njust prose\n---\nBody\n").words, 3, "a scalar block is body");
    assert_eq!(document_stats("---\n- one\n- two\n---\nBody\n").words, 3, "a list is body");
    assert_eq!(document_stats("---\nkey: [unclosed\n---\nBody\n").words, 3, "invalid YAML is body");
    assert_eq!(document_stats("---\nkey:value\n---\nBody\n").words, 3, "no space after the colon is a scalar, not a map");
    assert_eq!(document_stats("---\n# a comment\n---\nBody\n").words, 1, "a block of comments parses as null, which React keeps as front matter");
}

#[test]
fn frontmatter_accepts_an_unindented_list_under_a_key() {
    assert_eq!(document_stats("---\ntags:\n- one\n- two\n---\nBody\n").words, 1, "a list under an empty key is that key's value, so the block is a map");
    assert_eq!(document_stats("---\ntags:\n  - one\n---\nBody\n").words, 1, "an indented list as well");
    assert_eq!(document_stats("---\ntags:\n- one\nkey: value\n---\nBody\n").words, 1, "a key after the list");
    assert_eq!(document_stats("---\ntitle: x\n- one\n---\nBody\n").words, 4, "an item after a key with a value is a parse error");
}

#[test]
fn brackets_inside_quoted_values_do_not_count_as_flow() {
    assert_eq!(document_stats("---\ntitle: \"a ] b\"\n---\nBody\n").words, 1, "a quoted `]`");
    assert_eq!(document_stats("---\ntitle: 'a } b'\n---\nBody\n").words, 1, "a quoted closing brace");
    assert_eq!(document_stats("---\ntitle: \"a [ b\"\n---\nBody\n").words, 1, "a quoted `[`");
    assert_eq!(document_stats("---\ntitle: \"a \\\" ]\"\n---\nBody\n").words, 1, "an escaped quote stays inside the value");
}

#[test]
fn a_closing_fence_ending_in_a_lone_carriage_return_is_not_a_fence() {
    assert_eq!(
        document_stats("---\na: b\r\n---\r").words,
        2,
        "JavaScript's `$` does not match before a `\\r`, so React reads the whole text as prose"
    );
}

#[test]
fn a_fence_closes_exactly_as_react_does() {
    assert_eq!(
        document_stats("```\ncode\n``` ~\nafter\n```\nbody body\n").words,
        2,
        "a space before the closing `~` keeps the fence open, so the next fence closes it"
    );
    assert_eq!(document_stats("```\ncode\n```~\nafter\n").words, 1, "backticks then `~` close it");
    assert_eq!(
        document_stats("a\r\n```\r\ncode\r\n```\r\nb\r\n").words,
        2,
        "a `\\r` before the closing fence still closes it"
    );
}
