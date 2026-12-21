//! Properties for the ports of JavaScript's URI functions (#3012, P1.3c), from eab693c11
//! (#2699): the context token and the file link use them, so Rune must write and read the same
//! text React does.
//!
//! The oracles are ECMAScript's: `encodeURIComponent` keeps `A-Z a-z 0-9 - _ . ! ~ * ' ( )` and
//! writes every other UTF-8 byte as `%XX` in upper case; `encodeURI` also keeps
//! `; / ? : @ & = + $ , #`; `decodeURIComponent` decodes every escape (hex in either case) and
//! throws on a bad escape or bytes that are not UTF-8. The throwing cases below were measured
//! with Bun's own `decodeURIComponent`.

use proptest::prelude::*;
use proptest::sample::select;

use super::{decode_uri_component, encode_uri, encode_uri_component};

const UNRESERVED: &str = "-_.!~*'()";
const RESERVED: &str = ";/?:@&=+$,#";

/// The spec: a kept character as itself, any other as its UTF-8 bytes in `%XX`.
fn spec_encode(text: &str, keep: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || keep.contains(c) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for byte in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

/// Text of any characters, with the kept and reserved ones and `%` often.
fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            3 => select(&['a', 'Z', '0', '-', '_', '.', '!', '~', '*', '\'', '(', ')', ';', '/', '?', ':', '@', '&', '=', '+', '$', ',', '#', '%', ' ', '[', '"', '\\', '\n', 'é', '日', '😀', '\u{feff}', '\u{7f}'][..]),
            1 => any::<char>(),
        ],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// Escaped byte runs, the decoded text where JavaScript decodes them and `None` where it throws.
const ESCAPES: [(&[u8], Option<&str>); 12] = [
    (&[0xC3, 0xA9], Some("é")),
    (&[0xF0, 0x9F, 0x98, 0x80], Some("😀")),
    (&[0xE2, 0x82, 0xAC], Some("€")),
    (&[0xEF, 0xBB, 0xBF], Some("\u{feff}")),
    (&[0x25], Some("%")),
    (&[0x2B], Some("+")),
    (&[0xC3], None),
    (&[0xC0, 0xAF], None),
    (&[0xED, 0xA0, 0x80], None),
    (&[0xF4, 0x90, 0x80, 0x80], None),
    (&[0x80], None),
    (&[0xFF], None),
];

/// Text with no `%` in it.
fn plain() -> impl Strategy<Value = String> {
    "[a-z +é/]{0,6}"
}

proptest! {
    /// `encodeURIComponent` keeps exactly its unreserved characters and writes the rest as
    /// upper-case `%XX` UTF-8 bytes.
    #[test]
    fn encode_uri_component_follows_the_spec(text in text()) {
        prop_assert_eq!(encode_uri_component(&text), spec_encode(&text, UNRESERVED));
    }

    /// `encodeURI` also keeps the reserved characters.
    #[test]
    fn encode_uri_follows_the_spec(text in text()) {
        let keep = format!("{UNRESERVED}{RESERVED}");
        prop_assert_eq!(encode_uri(&text), spec_encode(&text, &keep));
    }

    /// Decoding gives back what either encoder wrote.
    #[test]
    fn decoding_undoes_encoding(text in text()) {
        prop_assert_eq!(decode_uri_component(&encode_uri_component(&text)), Some(text.clone()));
        prop_assert_eq!(decode_uri_component(&encode_uri(&text)), Some(text));
    }

    /// An escaped byte run decodes, in either hex case, exactly where JavaScript decodes it,
    /// and text around it stays as written (`+` is not a space).
    #[test]
    fn escapes_decode_where_javascript_decodes_them(
        before in plain(),
        (bytes, decoded) in select(&ESCAPES[..]),
        lower in any::<bool>(),
        after in plain(),
    ) {
        let escaped: String = bytes.iter().map(|b| if lower { format!("%{b:02x}") } else { format!("%{b:02X}") }).collect();
        let expected = decoded.map(|d| format!("{before}{d}{after}"));
        prop_assert_eq!(decode_uri_component(&format!("{before}{escaped}{after}")), expected);
    }

    /// A `%` without two hex digits after it is a bad escape: JavaScript throws.
    #[test]
    fn a_bad_escape_does_not_decode(
        before in plain(),
        bad in select(&["%", "%2", "%zz", "%g0", "%0g", "% 2"][..]),
        after in "[g-z ]{0,4}",
    ) {
        prop_assert_eq!(decode_uri_component(&format!("{before}{bad}{after}")), None);
    }
}
