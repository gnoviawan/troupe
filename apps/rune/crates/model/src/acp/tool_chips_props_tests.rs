//! Properties for the composer's tool chips (#3012, P1.3g), from d1de4e05e (#2867): Computer
//! Use was missing from Rune's tool list, so its chip had no wire text and its wire text never
//! read back as a chip.
//!
//! The oracle is React's `TERMUL_TOOLS` (`src/renderer/lib/composer/termul-tools.ts`): each
//! tool's id, its wire text and the legacy wire text older chats carry, as Bun printed them.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::json;

use super::wire_display::wire_blocks_to_display;
use crate::composer::doc::{TOOL_END, TOOL_START};
use crate::composer::wire::wire_text;

/// React's tools: id, wire text, legacy wire text.
const REACT_TOOLS: [(&str, &str, &str); 5] = [
    (
        "browser",
        "(Use the browser tool from the troupe MCP server)",
        "(Use the browser tool from the termul MCP server)",
    ),
    (
        "canvas",
        "(Use the canvas tools from the troupe MCP server)",
        "(Use the canvas tools from the termul MCP server)",
    ),
    (
        "comu",
        "(Use the computer use tools from the troupe MCP server)",
        "(Use the computer use tools from the termul MCP server)",
    ),
    (
        "automations",
        "(Use the automation tools from the troupe MCP server)",
        "(Use the automation tools from the termul MCP server)",
    ),
    (
        "orchestrate",
        "(Use the subagent tools from the troupe MCP server)",
        "(Use the subagent tools from the termul MCP server)",
    ),
];

fn chip(id: &str) -> String {
    format!("{TOOL_START}{id}{TOOL_END}")
}

/// A chip for one of React's tools, or a piece of plain text.
fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => select(&REACT_TOOLS[..]).prop_map(|(id, _, _)| chip(id)),
        3 => select(&["open the app", "then", " ", "\n", "and check it.", "é", "(note)"][..]).prop_map(str::to_owned),
    ]
}

fn display() -> impl Strategy<Value = String> {
    proptest::collection::vec(piece(), 1..8).prop_map(|pieces| pieces.concat())
}

fn read_back(wire: &str) -> String {
    let blocks = wire_blocks_to_display(vec![json!({ "type": "text", "text": wire })]);
    blocks[0]["text"].as_str().expect("a text block").to_owned()
}

proptest! {
    /// Each of React's tools sends React's wire text, and that text, or the legacy one an
    /// older chat carries, reads back as the tool's chip.
    #[test]
    fn each_tool_sends_and_reads_back_as_react_does(
        (id, wire, legacy) in select(&REACT_TOOLS[..]),
        before in select(&["", "use ", "please "][..]),
        after in select(&["", " now", ".\nthanks"][..]),
    ) {
        let expected = format!("{before}{wire}{after}");
        prop_assert_eq!(wire_text(&format!("{before}{}{after}", chip(id)), &[], None, None), expected.trim());
        for sent in [wire, legacy] {
            prop_assert_eq!(read_back(&format!("{before}{sent}{after}")), format!("{before}{}{after}", chip(id)));
        }
    }

    /// A prompt's tool chips, sent and read back, are the chips it had, in the trimmed prompt
    /// (sending trims it; the pieces carry only ASCII spaces and line breaks).
    #[test]
    fn tool_chips_read_back_as_sent(display in display()) {
        let wire = wire_text(&display, &[], None, None);
        prop_assert!(!wire.contains(TOOL_START), "the wire carries no chip: {:?}", wire);
        prop_assert_eq!(read_back(&wire), display.trim(), "wire {:?}", wire);
    }
}
