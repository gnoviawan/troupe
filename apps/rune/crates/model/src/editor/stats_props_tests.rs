//! Property tests for the document view's word count, from 8166fb1f1 (#2807) (#3012, P1.2g).
//!
//! Prose is built from plain words, so its count is known. Each test wraps it in Markdown
//! structure whose words must or must not count, and compares against the plain count.

use proptest::prelude::*;

use super::{WORDS_PER_MINUTE, document_stats};

fn words() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec("[a-z]{1,8}", 0..12)
}

fn prose(words: &[String]) -> String {
    words.join(" ")
}

proptest! {
    /// From 8166fb1f1 (#2807): a leading `---` block counts as front matter only when it
    /// reads as a YAML map, as React's `splitFrontmatter` decides. A block of prose, a scalar,
    /// is part of the document, and its words count. Every such block used to be dropped.
    #[test]
    fn a_leading_block_of_prose_is_counted(block in words(), body in words()) {
        prop_assume!(!block.is_empty());
        let doc = format!("---\n{}\n---\n{}", prose(&block), prose(&body));
        prop_assert_eq!(document_stats(&doc).words, block.len() + body.len(), "{:?}", doc);
    }

    /// A leading block that reads as a YAML map is front matter, and none of its words count.
    #[test]
    fn map_front_matter_is_not_counted(values in proptest::collection::vec(words(), 1..4), body in words()) {
        let keys: String = values
            .iter()
            .enumerate()
            .map(|(i, v)| format!("key{i}: {}\n", prose(v)))
            .collect();
        let doc = format!("---\n{keys}---\n{}", prose(&body));
        prop_assert_eq!(document_stats(&doc).words, body.len(), "{:?}", doc);
    }

    /// Fenced code never counts, whichever fence character and run length opens it.
    #[test]
    fn fenced_code_is_not_counted(
        before in words(),
        code in words(),
        after in words(),
        tilde in any::<bool>(),
        run in 3usize..6,
        extra in 0usize..3,
    ) {
        let fence = if tilde { "~" } else { "`" };
        let open = fence.repeat(run);
        let close = fence.repeat(run + extra);
        let doc = format!("{}\n{open}\n{}\n{close}\n{}", prose(&before), prose(&code), prose(&after));
        prop_assert_eq!(document_stats(&doc).words, before.len() + after.len(), "{:?}", doc);
    }

    /// The read time is the word count at `WORDS_PER_MINUTE`, rounded up, at least a minute.
    #[test]
    fn read_time_follows_the_word_count(n in 0usize..2_000) {
        let doc = vec!["word"; n].join(" ");
        let stats = document_stats(&doc);
        prop_assert_eq!(stats.words, n);
        prop_assert_eq!(stats.minutes, n.div_ceil(WORDS_PER_MINUTE).max(1));
    }
}
