//! Property tests for the offline chat cache, one per past fix (#3012, P1.2b).

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// One content block and the text React's `extractBlockText` reads from it.
fn block() -> impl Strategy<Value = (Value, String)> {
    let word = "[a-z]{1,6}";
    let text = prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some("   ".to_string())),
        word.prop_map(Some)
    ];
    (select_kind(), text, word, word).prop_map(|(kind, text, name, inner)| {
        let mut block = json!({ "type": kind });
        if let Some(text) = &text {
            block["text"] = json!(text);
        }
        let fallback = match kind {
            "resource_link" => {
                block["name"] = json!(name);
                name
            }
            "resource" => {
                block["resource"] = json!({ "text": inner });
                inner
            }
            _ => String::new(),
        };
        // A non-blank `text` wins for every block type; otherwise the kind's own field.
        let read = text
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or(fallback);
        (block, read)
    })
}

fn select_kind() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&["text", "resource_link", "resource", "image", "tool_call"][..])
}

/// One persisted message and the cached message it should become, if any.
fn message() -> impl Strategy<Value = (Value, Option<CachedChatMessage>)> {
    (
        proptest::sample::select(&["user", "agent", "assistant", "system"][..]),
        any::<bool>(),
        proptest::collection::vec(block(), 0..4),
    )
        .prop_map(|(role, handoff, blocks)| {
            let (raw, reads): (Vec<Value>, Vec<String>) = blocks.into_iter().unzip();
            let mut item = json!({ "role": role, "blocks": raw });
            if handoff {
                item["handoffBoundary"] = json!(true);
            }
            let content = reads
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let role = match role {
                "user" => Some(CachedMessageRole::User),
                "agent" | "assistant" => Some(CachedMessageRole::Assistant),
                _ => None,
            };
            let expected = role
                .filter(|_| !handoff && !content.is_empty())
                .map(|role| CachedChatMessage { role, content });
            (item, expected)
        })
}

proptest! {
    /// From c4f2590f7 (#2713): the offline reader shows what the live chat shows. Every block
    /// contributes its text (a `resource_link` its name, an embedded `resource` its text when
    /// there is no text), and handoff boundary markers never show as messages.
    #[test]
    fn offline_transcripts_read_every_block_and_skip_handoff_markers(
        messages in proptest::collection::vec(message(), 0..6),
    ) {
        let (items, expected): (Vec<Value>, Vec<Option<CachedChatMessage>>) = messages.into_iter().unzip();
        let chat = extract_offline_chat("chat", &json!({ "messages": items }), 0);
        let expected: Vec<CachedChatMessage> = expected.into_iter().flatten().collect();
        prop_assert_eq!(chat.messages, expected);
    }
}
