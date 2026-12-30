//! Property test for link and path parsing on any text, from f8e3d6bbd (#2552) (#3012, P1.2d).

use proptest::prelude::*;

use super::links::{classify, find_paths, link_file_paths};

/// Text mixing path-like pieces, markdown link syntax, backslashes and multi-byte characters,
/// the mix that sliced through a character before the fix.
fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        proptest::sample::select(
            &[
                "a", "C", ":", "/", "\\", ".", "rs", "src", " ", "[", "]", "(", ")", "é", "🚀",
                "中", "\u{301}", "-", "_", "#L", "1", "\n",
            ][..],
        ),
        0..24,
    )
    .prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// From f8e3d6bbd (#2552): a drive-letter check sliced the second byte, and a backslash
    /// escape skipped one byte instead of one character, so non-ASCII text panicked. For any
    /// text, classifying, finding paths and linking return without panicking, and every path
    /// range found lies on character boundaries.
    #[test]
    fn link_parsing_never_panics_and_ranges_fall_on_characters(text in text()) {
        let _ = classify(&text);
        for range in find_paths(&text) {
            prop_assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end),
                "{:?} cuts a character in {:?}", range, text);
        }
        let _ = link_file_paths(&text);
    }
}
