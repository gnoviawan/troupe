//! Differential property for the damaged npx cache entry, from 1bf45d86b (#2510)
//! (#3012, P1.2s).
//!
//! When npm can't read an npx entry's `package.json`, both clients show the same repair
//! guidance. React decides with `NPX_ENTRY_MANIFEST_PATTERN` in
//! `src/renderer/lib/agents/acp-spawn-errors.ts`; Rune with the hand-written
//! `npx_entry_manifest`. This property runs both on the same messages.

use proptest::prelude::*;
use proptest::sample::select;
use regex_lite::Regex;

use super::npx_entry_manifest;

/// React's pattern, as written:
/// `/enoent[\s\S]*?_npx[\\/]+[0-9a-f]+[\\/]+package\.json(?=$|[\s'"\\,:;)\]}])/i`.
/// The lookahead becomes a consuming group, which doesn't change whether it matches, and
/// JavaScript's `\s` is spelled out: ECMAScript WhiteSpace and LineTerminator, the 25 code
/// points `String.prototype.trim` strips (U+FEFF in, U+0085 out).
pub(super) fn react_pattern() -> Regex {
    let js_space = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";
    Regex::new(&format!(
        r#"(?is)enoent.*?_npx[\\/]+[0-9a-f]+[\\/]+package\.json(?:$|[{js_space}'"\\,:;)\]}}])"#
    ))
    .expect("the pattern compiles")
}

/// Pieces of npm error text, so the boundaries of each part of the pattern come up often.
fn message() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(
            &[
                "enoent",
                "ENOENT",
                "npm error ",
                " ",
                "_npx",
                "_NPX",
                "/",
                "\\",
                "//",
                "1a2b",
                "ABCDEF",
                "9",
                "g",
                "package.json",
                "PACKAGE.JSON",
                "package.jsonx",
                "package.json5",
                "'",
                "\"",
                ",",
                ":",
                ";",
                ")",
                "]",
                "}",
                ".",
                "-",
                "x",
                "\n",
                "\t",
                "\u{3000}",
                "\u{a0}",
            ][..],
        ),
        0..14,
    )
    .prop_map(|pieces| pieces.concat())
}

/// A message that is the npm error, padded with what may follow `package.json`.
fn npm_error() -> impl Strategy<Value = String> {
    (
        select(&["ENOENT", "enoent"][..]),
        select(&["/", "\\", "//", "\\\\"][..]),
        // A hex run, or one broken by a letter past `f` (not an npx entry).
        prop_oneof![3 => "[0-9a-fA-F]{1,16}", 1 => "[0-9a-f]{0,4}[g-zG-Z][0-9a-f]{0,4}"],
        select(&["/", "\\"][..]),
        select(&["", "'", "\"", ",", ")", " ", "\n", "x", "5", "\u{3000}"][..]),
    )
        .prop_map(|(code, lead, hex, trail, after)| {
            format!("npm error code {code}\nnpm error path /home/me/.npm/_npx{lead}{hex}{trail}package.json{after}")
        })
}

fn same(message: &str) -> Result<(), TestCaseError> {
    let react = react_pattern().is_match(message);
    let rune = npx_entry_manifest(&message.to_ascii_lowercase());
    prop_assert_eq!(rune, react, "{:?}", message);
    Ok(())
}

proptest! {
    /// From 1bf45d86b (#2510): Rune recognises a damaged npx cache entry exactly when
    /// React's pattern does, on any mix of the pieces npm error text is made of.
    #[test]
    fn rune_and_react_agree_on_any_message(message in message()) {
        same(&message)?;
    }

    /// The same on the npm error itself, with every character that may follow
    /// `package.json`.
    #[test]
    fn rune_and_react_agree_on_the_npm_error(message in npm_error()) {
        same(&message)?;
    }

    /// The two characters on which JavaScript's `\s` and Rust's `is_whitespace` differ:
    /// React accepts U+FEFF after `package.json` and rejects U+0085; Rune does the reverse
    /// (#3173). The properties above leave both out.
    #[test]
    #[ignore = "#3173: U+0085 and U+FEFF after package.json"]
    fn rune_and_react_agree_after_a_next_line_or_a_byte_order_mark(
        after in select(&["\u{85}", "\u{feff}"][..]),
        rest in select(&["", " tail", "'"][..]),
    ) {
        same(&format!("npm error code ENOENT\nnpm error path /home/me/.npm/_npx/a/package.json{after}{rest}"))?;
    }

    /// Every `_npx` in a message counts, not just the first or the last: npm may name broken
    /// paths (no hex, a letter past `f`, a missing separator, `package.jsonx`) or a valid
    /// entry anywhere among them. The last path is valid or broken.
    #[test]
    fn rune_and_react_agree_on_every_npx_path_in_a_message(
        earlier in proptest::collection::vec(
            select(&["_npx/package.json", "_npx/zz/package.json", "_npx1a/package.json", "_npx/1a/package.jsonx", "_npx/1a/", "_npx//", "_npx/1a/package.json"][..]),
            1..4,
        ),
        hex in "[0-9a-f]{1,12}",
        last_valid in any::<bool>(),
        after in select(&["", " ", "'", ")", "\n"][..]),
    ) {
        let last = if last_valid { format!("_npx/{hex}/package.json") } else { format!("_npx/{hex}g/package.json") };
        same(&format!("npm error code ENOENT\nnpm error path {} {last}{after}", earlier.join(" ")))?;
    }
}
