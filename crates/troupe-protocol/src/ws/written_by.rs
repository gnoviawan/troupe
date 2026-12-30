//! Who wrote the words that a person sent.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

wire_enum! {
    /// Who wrote the words of a message, when it wasn't the person who sent it.
    pub enum WrittenBy {
        Ai = "ai",
    }
}

/// What Troupe says of a text block in its `_meta`, in the content of
/// `send_prompt` and `steer_prompt` and in what the host recorded of them. It is
/// not how the block is drawn. A host that does not know it takes the words for
/// the person's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TextBlockMeta {
    /// Only on words that the person sent and did not write: they pressed a
    /// button in a card that an AI drew, or took the message that it proposed.
    /// It stays when they changed some of it. A value that the host does not
    /// know says as well that they are not the person's.
    #[serde(
        rename = "troupe.dev/writtenBy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub written_by: Option<WrittenBy>,
}

/// The name of the mark in the `_meta` of a text block.
pub const WRITTEN_BY: &str = "troupe.dev/writtenBy";

/// A text block with words that an AI wrote and a person sent.
#[must_use]
pub fn written_by_ai(text: &str) -> Value {
    let mut block = json!({ "type": "text", "text": text });
    mark_written_by_ai(&mut block);
    block
}

/// Says of the text block `block` that an AI wrote its words.
pub fn mark_written_by_ai(block: &mut Value) {
    let Some(block) = block.as_object_mut() else {
        return;
    };
    let meta = block.entry("_meta").or_insert_with(|| json!({}));
    if !meta.is_object() {
        *meta = json!({});
    }
    meta[WRITTEN_BY] = json!(WrittenBy::Ai);
}

/// Whether the person who sent `block` did not write its words.
#[must_use]
pub fn is_written_by_another(block: &Value) -> bool {
    block["_meta"].get(WRITTEN_BY).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_stands_beside_what_an_agent_needs() {
        let block = written_by_ai("Pay it");
        let meta = TextBlockMeta {
            written_by: Some(WrittenBy::Ai),
        };
        assert_eq!(block["_meta"], json!(meta));
        assert_eq!(
            (&block["type"], &block["text"]),
            (&json!("text"), &json!("Pay it"))
        );
        assert!(is_written_by_another(&block));

        let mut noted = json!({ "type": "text", "text": "Pay it", "_meta": { "other": 1 } });
        assert!(!is_written_by_another(&noted));
        mark_written_by_ai(&mut noted);
        assert_eq!(
            noted["_meta"],
            json!({ "other": 1, "troupe.dev/writtenBy": "ai" })
        );
        assert!(!is_written_by_another(
            &json!({ "type": "text", "text": "Pay it" })
        ));
    }

    #[test]
    fn a_name_of_a_newer_app_says_as_well_that_it_was_not_the_person() {
        let block =
            json!({ "type": "text", "text": "Pay it", "_meta": { WRITTEN_BY: "teammate" } });
        assert!(is_written_by_another(&block));
    }
}
