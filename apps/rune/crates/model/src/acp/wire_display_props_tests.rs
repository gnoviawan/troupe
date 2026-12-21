//! Round-trip property for a display prompt the host records (#3012, P1.3e), from 568ce19df
//! (#2902): a handoff's or a send-now's display blocks are recorded as the prompt, and every
//! reader reverses a recorded prompt as wire text. `display_record_blocks` escapes the typed
//! `[Context N]` markers so that one reversal gives back exactly what the user typed.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};

use super::{display_record_blocks, wire_blocks_to_display};
use crate::composer::doc::{SKILL_END, SKILL_START};

/// Pieces of what a user types: words, markers with and without escaping backslashes, the
/// selection label and its suffix, quote lines, fences and a skill chip.
fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => select(&["fix", "the", "bug", " ", "\n", ".", "é", "日"][..]).prop_map(str::to_owned),
        2 => select(&[
            "[Context 1]", "[Context 12]", "\\[Context 1]", "\\\\[Context 2]", "[Context ]", "[Context x]",
            "[Context 3", "\\", "]",
        ][..]).prop_map(str::to_owned),
        2 => select(&[
            " (selected from the conversation):", "Context 1 (selected from the conversation):",
            "\n> quoted\n", "> ", "```\ncode\n```", "```",
        ][..]).prop_map(str::to_owned),
        1 => Just(format!("{SKILL_START}deploy{SKILL_END}")),
    ]
}

fn typed() -> impl Strategy<Value = String> {
    proptest::collection::vec(piece(), 0..10).prop_map(|pieces| pieces.concat())
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

proptest! {
    /// What the user typed, recorded and read back as a recorded prompt is, comes back as typed.
    #[test]
    fn a_recorded_display_prompt_reads_back_as_typed(typed in typed()) {
        let recorded = display_record_blocks(vec![text(&typed)]);
        prop_assert_eq!(wire_blocks_to_display(recorded), vec![text(&typed)], "{:?}", typed);
    }

    /// Blocks that are not text pass through the record unchanged.
    #[test]
    fn other_blocks_pass_through(typed in typed()) {
        let link = json!({ "type": "resource_link", "uri": "file:///a.rs", "name": typed });
        prop_assert_eq!(display_record_blocks(vec![link.clone()]), vec![link]);
    }
}
