//! Property test for the timestamp parse, from f8e3d6bbd (#2552) (#3012, P1.2d).

use proptest::prelude::*;

use super::iso_ms;

/// Text shaped like an ISO-8601 timestamp, with some of its first 19 bytes replaced by
/// multi-byte characters, plus fully arbitrary text.
fn near_timestamp() -> impl Strategy<Value = String> {
    let wide = proptest::sample::select(&["é", "ß", "€", "🚀", "中", "\u{301}"][..]);
    prop_oneof![
        (
            proptest::collection::vec((0usize..22, wide), 0..4),
            any::<bool>()
        )
            .prop_map(|(swaps, zone)| {
                let mut text: Vec<String> = "2026-12-18T09:30:15"
                    .chars()
                    .map(|c| c.to_string())
                    .collect();
                for (at, wide) in swaps {
                    let at = at.min(text.len());
                    text.insert(at, wide.to_string());
                }
                let mut text = text.concat();
                text.push_str(if zone { "Z" } else { "+07:00" });
                text
            }),
        ".{0,40}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// From f8e3d6bbd (#2552): the parse sliced the first 19 bytes by position, so a
    /// multi-byte character there panicked (a char-boundary slice). It must return without
    /// panicking for any text.
    #[test]
    fn the_timestamp_parse_never_panics(text in near_timestamp()) {
        let _ = iso_ms(Some(&text));
    }
}

/// The other side: a real timestamp still parses (refusing everything would pass the above).
#[test]
fn a_real_timestamp_still_parses() {
    for text in [
        "2026-12-18T09:30:15Z",
        "2026-12-18 09:30:15+07:00",
        "2026-12-18T09:30:15.250Z",
    ] {
        assert!(iso_ms(Some(text)).is_some(), "{text} did not parse");
    }
}
