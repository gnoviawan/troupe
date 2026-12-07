//! What a send carries for the chats its pills mention (`lib/conversation-transcript.ts`
//! `resolveConversationContexts`, `lib/conversation-envelope.ts` `conversationEnvelope`):
//! one `<termul-conversation>` block per chat, all of them within one character budget.

use model::acp::mention_transcript::Transcript;
use model::notes::js_len;
use serde_json::json;

use super::send::ChatContexts;
use super::wire::Gap;

/// Total transcript characters (UTF-16 units) one send carries across its chat pills.
pub const CONVERSATION_CONTEXT_CHARS: usize = 30_000;

const CLOSE_TAG: &str = "</termul-conversation>";

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `conversationEnvelope`.
pub fn conversation_envelope(session_id: &str, title: &str, body: &str) -> String {
    let safe = body.replace(CLOSE_TAG, "<\\/termul-conversation>");
    format!(
        "<termul-conversation id=\"{}\" title=\"{}\">\n{safe}\n{CLOSE_TAG}",
        escape_attr(session_id),
        escape_attr(title)
    )
}

/// `resolveConversationContexts`, given each mentioned chat's transcript (`None` when it has
/// no readable history) and its agent's name. Refs are `(title, session id)` in pill order;
/// once one transcript misses the budget, every later one is left out too.
pub fn chat_contexts(
    refs: &[(String, String)],
    mut read: impl FnMut(&str) -> (Option<Transcript>, Option<String>),
) -> ChatContexts {
    let mut out = ChatContexts::default();
    let mut chars = 0usize;
    let mut omitted = 0usize;
    for (title, session_id) in refs {
        if omitted > 0 {
            out.gaps.insert(session_id.clone(), Gap::Omitted);
            omitted += 1;
            continue;
        }
        let (transcript, agent) = read(session_id);
        let Some(transcript) = transcript else {
            log::warn!("[mention] a mentioned chat has no readable history");
            out.gaps.insert(session_id.clone(), Gap::Unavailable);
            continue;
        };
        if transcript.partial {
            out.gaps.insert(session_id.clone(), Gap::Partial);
        }
        let title = model::acp::cap_context_fragment(title);
        let body = model::acp::build_conversation_context(&title, &transcript.messages, &transcript.tools, agent.as_deref());
        let text = conversation_envelope(session_id, &title, &body);
        if chars + js_len(&text) > CONVERSATION_CONTEXT_CHARS {
            out.gaps.insert(session_id.clone(), Gap::Omitted);
            omitted += 1;
            continue;
        }
        chars += js_len(&text);
        out.blocks.push(json!({ "type": "text", "text": text }));
    }
    if omitted > 0 {
        log::warn!(
            "[mention] omitted {omitted} of {} mentioned chat transcripts: over the {CONVERSATION_CONTEXT_CHARS}-character context limit",
            refs.len()
        );
    }
    out
}
