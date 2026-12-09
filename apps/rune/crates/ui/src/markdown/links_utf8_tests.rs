//! #2546: link and path parsing never slices a `&str` inside a multi-byte character.

use super::links::*;

fn found(text: &str) -> Vec<&str> {
    find_paths(text).into_iter().map(|r| &text[r]).collect()
}

/// A non-ASCII second character is not a drive letter's colon: `[doc](aé.md)` opens the file,
/// as React's `localLinkPath` does (`chat-markdown-file-links.ts:80-103`).
#[test]
fn a_link_target_with_a_wide_second_character_is_a_file() {
    assert_eq!(classify("aé.md"), LinkTarget::File("aé.md".into()));
    assert_eq!(classify("a🚀/app"), LinkTarget::File("a🚀/app".into()));
    assert_eq!(classify("C:/w/app.ts"), LinkTarget::File("C:/w/app.ts".into()), "an ASCII drive path still is one");
    assert_eq!(link_file_paths("[doc](aé.md)"), "[doc](aé.md)");
}

/// A bare `a🚀/app` token is checked for a drive prefix without slicing through the emoji.
#[test]
fn a_bare_token_with_a_wide_second_character_does_not_panic() {
    assert!(found("see a🚀/app now").is_empty(), "no path evidence, as React's `hasPathEvidence`");
    assert_eq!(found("see a🚀/b/app.rs now"), ["a🚀/b/app.rs"]);
    assert_eq!(link_file_paths("a🚀/app"), "a🚀/app");
}

/// A backslash escapes the whole next character, not the next byte: `\é` stays as written.
#[test]
fn a_backslash_before_a_wide_character_does_not_panic() {
    assert_eq!(link_file_paths("\\é and src/a/b.rs"), "\\é and [src/a/b.rs](termul-file:src/a/b.rs)");
    assert_eq!(link_file_paths("\\🚀"), "\\🚀");
}
