//! Property for the title of a chat whose first prompt has tool buttons in it (#3492), from
//! 175b35827 (#1940): the host swaps each button's text for its label from a list of its own,
//! and drops what it doesn't know. Orchestrate was missing from that list, and so was Computer
//! Use: the title lost the label, and a prompt with only the button became "Untitled Chat".
//!
//! The buttons come from the composer's own list, so a new one that the host doesn't know fails
//! here. Prompts mix them with words, line breaks, tools nobody has and text that only looks
//! like a button.

use proptest::prelude::*;
use proptest::sample::{select, Index};
use serde_json::json;

use super::*;

/// Rune's composer; its own tests hold it to the React one.
const COMPOSER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../apps/rune/crates/model/src/composer/wire.rs"
));

/// Each button's label and what the agent reads in its place.
fn buttons() -> Vec<(&'static str, &'static str)> {
    let list = COMPOSER.split("pub const TOOLS").nth(1).expect("the list");
    let list = list.split("\n];").next().expect("its end");
    let field = |entry: &'static str, name: &str| {
        let value = entry.split(&format!("{name}: \"")).nth(1).expect(name);
        value.split('"').next().expect("its end")
    };
    list.split("Tool {")
        .skip(1)
        .map(|entry| (field(entry, "label"), field(entry, "wire")))
        .collect()
}

#[derive(Clone, Debug)]
enum Piece {
    Text(&'static str),
    /// A button, sent by a host from before or after the server was renamed.
    Button(Index, bool),
    /// The same for a tool no button has.
    Unknown(bool),
}

const TEXTS: [&str; 9] = [
    "open",
    "the",
    "calculator",
    "é中",
    "(later)",
    "(Use it)",
    "Use the browser tool",
    "(Use the browser tool from the other MCP server)",
    "from the troupe",
];

fn piece() -> impl Strategy<Value = Piece> {
    prop_oneof![
        4 => select(&TEXTS[..]).prop_map(Piece::Text),
        4 => (any::<Index>(), any::<bool>()).prop_map(|(i, old)| Piece::Button(i, old)),
        1 => any::<bool>().prop_map(Piece::Unknown),
    ]
}

fn title(text: &str) -> String {
    derive_title(&json!({ "content": [{ "type": "text", "text": text }] }))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_title_names_every_button_as_the_composer_does(
        pieces in proptest::collection::vec((piece(), select(&[" ", " ", "\n", ""][..])), 1..7),
    ) {
        let buttons = buttons();
        let named = |wire: &str, old: bool| {
            if old { wire.replace("troupe", "termul") } else { wire.to_owned() }
        };
        let (mut sent, mut shown) = (String::new(), String::new());
        for (piece, gap) in &pieces {
            match piece {
                Piece::Text(text) => {
                    sent += text;
                    shown += text;
                }
                Piece::Button(which, old) => {
                    let (label, wire) = which.get(&buttons);
                    sent += &named(wire, *old);
                    shown += &format!(" {label} ");
                }
                Piece::Unknown(old) => {
                    sent += &named("(Use the garden tools from the troupe MCP server)", *old);
                }
            }
            sent += gap;
            shown += gap;
        }
        let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = shown.lines().map(words).find(|line| !line.is_empty());
        let expected = match line {
            None => "Untitled Chat".to_owned(),
            Some(line) if line.chars().count() > 48 => {
                format!("{}…", line.chars().take(48).collect::<String>())
            }
            Some(line) => line,
        };
        prop_assert_eq!(title(&sent), expected, "for {:?}", sent);
    }
}

#[test]
fn a_prompt_with_only_a_button_is_titled_after_it() {
    let buttons = buttons();
    assert!(
        buttons.len() >= 5,
        "the composer's list was read: {buttons:?}"
    );
    for (label, wire) in buttons {
        assert_eq!(title(wire), label);
    }
}
