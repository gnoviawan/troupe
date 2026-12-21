//! Property tests for what the durable record keeps of a sub-agent's calls and result, from
//! 9fb48ef9b (#1688) (#3012, P1.4m).
//!
//! A reopened chat shows its sub-agents with their calls, text and result. The durable record
//! keeps a sub-agent's own call as a bounded, masked title and path, and its result as the
//! bounded text of its content.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Map, Value};

use super::{add_child_call_summary, add_subagent_result};

/// The specified bounds, written out so the expected results don't move with the constants.
const SPEC_TITLE_CHARS: usize = 512;
const SPEC_RESULT_CHARS: usize = 8_000;

fn secret() -> impl Strategy<Value = String> {
    "[A-Za-z0-9]{15,30}".prop_map(|s| format!("Q{s}"))
}

/// Text that carries `secret` the way an agent's call title or path may.
fn carrying(secret: String) -> impl Strategy<Value = String> {
    select(
        &[
            "api_key={}",
            "Bearer {}",
            "https://me:{}@example.com/x",
            "token: {}",
        ][..],
    )
    .prop_map(move |shape| shape.replace("{}", &secret))
}

fn plain() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(&["Read", "src/a.rs", "lines", "1-40", "  "][..]),
        0..5,
    )
    .prop_map(|w| w.join(" "))
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

proptest! {
    /// From 9fb48ef9b (#1688): a sub-agent's own call keeps its title, trimmed, cut to 512
    /// characters and masked, so no secret in it is stored. A blank title is not kept.
    #[test]
    fn a_child_call_keeps_a_bounded_masked_title(
        (title, secret) in (plain(), secret(), plain())
            .prop_flat_map(|(a, secret, b)| (Just(a), carrying(secret.clone()), Just(b), Just(secret)))
            .prop_map(|(a, s, b, secret)| (format!("{a} {s} {b}"), secret)),
        long in proptest::option::of(SPEC_TITLE_CHARS - 2..SPEC_TITLE_CHARS + 40),
    ) {
        let title = match long {
            Some(n) => format!("{title}{}", "x".repeat(n)),
            None => title,
        };
        let mut tool = Map::new();
        tool.insert("title".into(), json!(title));
        let mut reduced = Map::new();
        add_child_call_summary(&tool, &mut reduced);

        let kept = reduced.get("title").and_then(Value::as_str);
        let trimmed = title.trim();
        if trimmed.is_empty() {
            prop_assert_eq!(kept, None);
        } else {
            let kept = kept.expect("a kept title");
            prop_assert!(!kept.contains(&secret), "{:?} kept {:?}", title, kept);
            let bounded = cut(trimmed, SPEC_TITLE_CHARS);
            prop_assert_eq!(kept, crate::acp::manager::stderr_ring::redact_line(&bounded));
        }
    }

    /// The call's path is kept masked, as its one location. When a file-change summary already
    /// claimed the call's paths, those are kept instead, each masked.
    #[test]
    fn a_child_call_keeps_one_masked_path(
        (path, secret) in secret().prop_flat_map(|secret| {
            (select(&["/home/me/.env.{}", "https://me:{}@host/a.rs", "src/{}.rs"][..]), Just(secret))
                .prop_map(|(shape, secret)| (shape.replace("{}", &secret), secret))
        }),
        already in any::<bool>(),
    ) {
        let mut tool = Map::new();
        tool.insert("locations".into(), json!([{ "path": path }]));
        let mut reduced = Map::new();
        // A file-change summary may have claimed the call's paths already.
        let claimed = format!("https://me:{secret}@host/claimed.rs");
        if already {
            reduced.insert("locations".into(), json!([{ "path": claimed }]));
        }
        add_child_call_summary(&tool, &mut reduced);
        let locations = reduced.get("locations").cloned().unwrap_or(Value::Null);
        if already {
            // Those are kept, each masked, and the call's own path isn't added.
            let masked = crate::acp::manager::stderr_ring::redact_line(&claimed);
            prop_assert_eq!(&locations, &json!([{ "path": masked }]));
            prop_assert!(!locations.to_string().contains(&secret), "{:?}", locations);
        } else {
            let masked = crate::acp::manager::stderr_ring::redact_line(&path);
            prop_assert_eq!(&locations, &json!([{ "path": masked }]));
            if path.contains("me:") {
                prop_assert!(!locations.to_string().contains(&secret), "{:?}", locations);
            }
        }
    }

    /// From 9fb48ef9b (#1688): a sub-agent's result is the text of its content, each
    /// non-blank text block in order, joined by a blank line, trimmed and cut to 8,000
    /// characters. Blocks that aren't text, and items that aren't content, are skipped. A
    /// result with no text is not kept.
    #[test]
    fn a_subagent_result_keeps_its_bounded_text(
        items in proptest::collection::vec(
            (
                prop_oneof![4 => Just("content"), 1 => Just("diff"), 1 => Just("terminal")],
                prop_oneof![4 => Just("text"), 1 => Just("image")],
                prop_oneof![
                    3 => "[a-z ]{0,12}",
                    1 => Just("   ".to_owned()),
                    1 => (SPEC_RESULT_CHARS - 2..SPEC_RESULT_CHARS + 30).prop_map(|n| "é".repeat(n)),
                ],
            ),
            0..8,
        ),
    ) {
        let content: Vec<Value> = items
            .iter()
            .map(|(kind, block, text)| json!({ "type": kind, "content": { "type": block, "text": text } }))
            .collect();
        let mut tool = Map::new();
        tool.insert("content".into(), Value::Array(content));
        let mut reduced = Map::new();
        add_subagent_result(&tool, &mut reduced);

        let joined = items
            .iter()
            .filter(|(kind, block, text)| *kind == "content" && *block == "text" && !text.trim().is_empty())
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        let want = cut(joined.trim(), SPEC_RESULT_CHARS);
        let got = reduced.get("content").cloned();
        if want.is_empty() {
            prop_assert_eq!(got, None);
        } else {
            prop_assert_eq!(got, Some(json!([{ "type": "content", "content": { "type": "text", "text": want } }])));
        }
    }
}

/// The bounds are the specified 512 title characters and 8,000 result characters.
#[test]
fn the_subagent_bounds_are_512_and_8000_chars() {
    assert_eq!(super::MAX_DURABLE_CHILD_TITLE_CHARS, SPEC_TITLE_CHARS);
    assert_eq!(super::MAX_DURABLE_SUBAGENT_TEXT_CHARS, SPEC_RESULT_CHARS);
}
