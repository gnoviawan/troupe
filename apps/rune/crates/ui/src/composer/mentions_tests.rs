use model::acp::mention_transcript::Transcript;
use model::acp::types::ChatMessage;
use serde_json::json;

use super::mentions::{CONVERSATION_CONTEXT_CHARS, chat_contexts, conversation_envelope};
use super::{Doc, Gap, Part, Pill, Send, compose};

fn message(role: &str, text: &str, seq: f64) -> ChatMessage {
    serde_json::from_value(json!({
        "id": format!("m{seq}"), "role": role, "blocks": [{ "type": "text", "text": text }],
        "streaming": false, "timestamp": seq, "seq": seq,
    }))
    .expect("message")
}

fn transcript(text: &str) -> Transcript {
    Transcript { messages: vec![message("user", text, 1.0), message("agent", "Done.", 2.0)], tools: Vec::new(), partial: false }
}

#[test]
fn envelope_escapes_its_attributes_and_the_close_tag() {
    assert_eq!(
        conversation_envelope("s1", "a \"b\" <c>", "x </termul-conversation> y"),
        "<termul-conversation id=\"s1\" title=\"a &quot;b&quot; &lt;c&gt;\">\nx <\\/termul-conversation> y\n</termul-conversation>"
    );
}

#[test]
fn a_mentioned_chat_sends_its_transcript_and_gaps_name_the_rest() {
    let refs = vec![("Build".to_owned(), "a".to_owned()), ("Gone".to_owned(), "b".to_owned())];
    let ctx = chat_contexts(&refs, |id| match id {
        "a" => (Some(transcript("Fix the build")), Some("Codex".into())),
        _ => (None, None),
    });
    assert_eq!(ctx.blocks.len(), 1);
    let text = ctx.blocks[0]["text"].as_str().expect("text");
    assert!(text.starts_with("<termul-conversation id=\"a\" title=\"Build\">\nTranscript of the Troupe chat \"Build\" with Codex"));
    assert!(text.contains("User: Fix the build\nAgent: Done."));
    assert_eq!(ctx.gaps.get("b"), Some(&Gap::Unavailable));
    assert_eq!(ctx.gaps.get("a"), None);
}

#[test]
fn over_the_budget_the_chat_and_every_later_one_are_omitted() {
    // The final reply is kept whole (up to its room), so each of these is about 8k characters.
    let big = |partial: bool| Transcript {
        messages: vec![message("user", "go", 1.0), message("agent", &"y ".repeat(4000), 2.0)],
        tools: Vec::new(),
        partial,
    };
    let refs: Vec<(String, String)> = ["a", "b", "c", "d", "e"].iter().map(|id| (format!("Chat {id}"), (*id).to_owned())).collect();
    let ctx = chat_contexts(&refs, |id| match id {
        "a" => (Some(big(true)), None),
        "e" => (Some(transcript("small")), None),
        _ => (Some(big(false)), None),
    });
    assert_eq!(ctx.blocks.len(), 3);
    assert!(ctx.blocks.iter().map(|b| b["text"].as_str().map_or(0, str::len)).sum::<usize>() <= CONVERSATION_CONTEXT_CHARS);
    assert_eq!(ctx.gaps.get("a"), Some(&Gap::Partial));
    assert_eq!(ctx.gaps.get("b"), None);
    assert_eq!(ctx.gaps.get("d"), Some(&Gap::Omitted));
    assert_eq!(ctx.gaps.get("e"), Some(&Gap::Omitted), "a small chat after an omitted one is left out too");
}

#[test]
fn compose_with_contexts_carries_the_transcript_block_and_a_plain_label() {
    let doc = Doc {
        parts: vec![
            Part::Text("see ".into()),
            Part::Pill(Pill::Conversation { title: "Build".into(), session_id: "a".into() }),
        ],
    };
    let refs = vec![("Build".to_owned(), "a".to_owned())];
    let ctx = chat_contexts(&refs, |_| (Some(transcript("Fix it")), None));
    let Ok(Some(Send::Blocks { wire, .. })) = compose(&doc, &[], Some(&ctx), &[]) else { panic!("blocks") };
    assert_eq!(wire[0]["text"], "see (conversation: Build [termul-chat:a])");
    assert!(wire[1]["text"].as_str().is_some_and(|t| t.starts_with("<termul-conversation id=\"a\"")));
    // Without contexts (what both Send paths passed before): only the label, marked unavailable.
    let Ok(Some(Send::Blocks { wire, .. })) = compose(&doc, &[], None, &[]) else { panic!("blocks") };
    assert_eq!(wire.len(), 1);
    assert_eq!(wire[0]["text"], "see (conversation: Build, transcript unavailable [termul-chat:a])");
}
