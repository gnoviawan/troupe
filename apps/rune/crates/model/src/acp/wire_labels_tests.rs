//! The envelopes and labels of mentioned chats, notes, canvas layers and tools, on the cases
//! of React's `skills-wire-reverse.test.ts`, `canvas-pill.test.ts`, `note-pill.test.ts` and
//! `tool-pill.test.ts`.

use serde_json::{Value, json};

use super::wire_display::wire_blocks_to_display;
use super::wire_labels::{
    is_conversation_envelope, is_note_envelope, restore_conversation_labels, restore_note_labels,
};
use crate::canvas_mention::{self, CanvasRef};
use crate::composer::doc::{Pill, conversation_token, note_token};
use crate::composer::wire::{Gap, note_wire_label, replace_conversations, wire_text};

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// `conversationWireLabel` over each chat of `display`, with `gap` as the transcript note.
fn chat_wire(display: &str, gap: Option<Gap>, _id: &str) -> String {
    let note = match gap {
        None => "",
        Some(Gap::Unavailable) => ", transcript unavailable",
        Some(Gap::Omitted) => ", transcript omitted: context limit",
        Some(Gap::Partial) => ", transcript partial: earlier history unavailable",
    };
    replace_conversations(display, |title, id| {
        format!("(conversation: {title}{note} [termul-chat:{id}])")
    })
}

fn conversation_envelope(id: &str, title: &str, body: &str) -> String {
    let title = title
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<termul-conversation id=\"{id}\" title=\"{title}\">\n{body}\n</termul-conversation>")
}

#[test]
fn drops_the_transcript_envelope_and_restores_the_chat_pill() {
    let display = format!(
        "compare {} with this",
        conversation_token("Fix \"web\" <reconnect>", "sess-1")
    );
    let wire = chat_wire(&display, None, "sess-1");
    assert_eq!(
        wire,
        "compare (conversation: Fix \"web\" <reconnect> [termul-chat:sess-1]) with this"
    );
    let envelope = conversation_envelope("sess-1", "Fix \"web\" <reconnect>", "User: hi");
    assert!(is_conversation_envelope(&envelope));
    assert_eq!(
        wire_blocks_to_display(vec![text(&wire), text(&envelope)]),
        vec![text(&display)]
    );
}

#[test]
fn restores_two_same_title_chats_to_their_own_sessions() {
    let display = format!(
        "{} vs {}",
        conversation_token("Bug", "id-1"),
        conversation_token("Bug", "id-2")
    );
    let wire = chat_wire(&display, None, "");
    let out = wire_blocks_to_display(vec![
        text(&wire),
        text(&conversation_envelope("id-1", "Bug", "User: one")),
        text(&conversation_envelope("id-2", "Bug", "User: two")),
    ]);
    assert_eq!(out, vec![text(&display)]);
}

#[test]
fn restores_a_chat_whose_transcript_was_missing_omitted_or_partial() {
    for (gap, note) in [
        (Gap::Unavailable, ", transcript unavailable"),
        (Gap::Omitted, ", transcript omitted: context limit"),
        (
            Gap::Partial,
            ", transcript partial: earlier history unavailable",
        ),
    ] {
        let display = format!("see {} ", conversation_token("Old chat", "gone"));
        let wire = chat_wire(&display, Some(gap), "gone");
        assert_eq!(
            wire,
            format!("see (conversation: Old chat{note} [termul-chat:gone]) ")
        );
        assert_eq!(
            wire_blocks_to_display(vec![text(&wire)]),
            vec![text(&display)]
        );
    }
}

#[test]
fn keeps_a_file_marker_inside_a_chat_title_as_title_text() {
    let attached =
        json!({ "type": "resource_link", "uri": "file:///w/auth.ts", "name": "auth.ts" });
    let display = format!(
        "see {} and ",
        conversation_token("Fix (auth.ts) crash", "s1")
    );
    let wire = format!("{}(auth.ts)", chat_wire(&display, None, "s1"));
    let out = wire_blocks_to_display(vec![text(&wire), attached.clone()]);
    let pill = Pill::File {
        display: "auth.ts".into(),
        abs_path: "/w/auth.ts".into(),
    }
    .token();
    assert_eq!(out, vec![text(&format!("{display}{pill}")), attached]);
}

#[test]
fn keeps_typed_conversation_like_text_but_drops_the_envelope() {
    let typed = text("what is (conversation: Foo) and (conversation: Bar) [termul-chat:x]");
    let out = wire_blocks_to_display(vec![
        typed.clone(),
        text(&conversation_envelope("foo-id", "Foo", "User: hi")),
    ]);
    assert_eq!(out, vec![typed]);
}

#[test]
fn a_message_that_merely_quotes_the_tag_is_no_envelope() {
    let quoted = vec![text(
        "what does <termul-conversation id=\"x\" title=\"y\"> mean?",
    )];
    assert_eq!(wire_blocks_to_display(quoted.clone()), quoted);
    assert!(!is_conversation_envelope(
        "<termul-conversation id=\"\" title=\"y\">\nbody\n</termul-conversation>"
    ));
    assert!(!is_conversation_envelope(
        "<termul-conversation id=\"x\" title=\"y\">\nbody"
    ));
}

#[test]
fn a_typed_label_with_a_later_opening_does_not_swallow_a_real_one() {
    let real = chat_wire(&conversation_token("Real", "r1"), None, "r1");
    let typed = format!("(conversation: typed {real}");
    assert_eq!(
        restore_conversation_labels(&typed),
        format!("(conversation: typed {}", conversation_token("Real", "r1"))
    );
    let no_id = "(conversation: Foo [termul-chat:])";
    assert_eq!(restore_conversation_labels(no_id), no_id);
}

#[test]
fn a_chat_title_that_contains_the_opening_round_trips_through_the_real_wire() {
    for title in [
        "Explain (conversation: Foo)",
        "a (conversation: b",
        "Header (conversation\\: CTA)",
        "(conversation: (conversation: ",
    ] {
        let display = format!("see {} now", conversation_token(title, "c9"));
        let wire = wire_text(&display, &[], None, None);
        assert_eq!(
            wire_blocks_to_display(vec![text(&wire)]),
            vec![text(&display)],
            "{title}: {wire}"
        );
    }
    // The nested opening is escaped on the wire, so it never reads as a label of its own.
    let wire = wire_text(&conversation_token("Explain (conversation: Foo)", "c9"), &[], None, None);
    assert_eq!(
        wire,
        "(conversation: Explain (conversation\\: Foo), transcript unavailable [termul-chat:c9])"
    );
    // Typed text before a real label is still not swallowed.
    let typed = format!("(conversation: typed {}", wire_text(&conversation_token("Real", "r1"), &[], None, None));
    assert_eq!(
        restore_conversation_labels(&typed),
        format!("(conversation: typed {}", conversation_token("Real", "r1"))
    );
}

fn card() -> CanvasRef {
    CanvasRef {
        label: "Button and Card".into(),
        ids: vec!["42".into()],
    }
}

#[test]
fn restores_a_canvas_pill_and_drops_the_layer_summary_block() {
    let wire = format!("make {} darker", canvas_mention::wire_label(&card(), None));
    let envelope = canvas_mention::envelope(&card(), "- FRAME \"Button and Card\" (id 42)");
    assert!(canvas_mention::is_envelope(&envelope));
    let out = wire_blocks_to_display(vec![text(&wire), text(&envelope)]);
    assert_eq!(
        out,
        vec![text(&format!(
            "make {} darker",
            canvas_mention::token(&card())
        ))]
    );
}

fn note() -> (String, String) {
    ("Retry backs off".into(), "note-1".into())
}

fn note_envelope(id: &str, label: &str, body: &str) -> String {
    format!(
        "<troupe-note id=\"{id}\" label=\"{label}\">\nA note the user kept from this chat and mentioned in the message.\n{body}\n</troupe-note>"
    )
}

#[test]
fn restores_a_note_pill_and_drops_the_note_envelope() {
    let (label, id) = note();
    let envelope = note_envelope(&id, &label, "Excerpt:\n> retry backs off");
    assert!(is_note_envelope(&envelope));
    let out = wire_blocks_to_display(vec![
        text(&format!("see {}", note_wire_label(&label, &id))),
        text(&envelope),
    ]);
    assert_eq!(out, vec![text(&format!("see {}", note_token(&label, &id)))]);
    assert!(!is_note_envelope(
        "<troupe-note id=\"a b\" label=\"x\">\nbody\n</troupe-note>"
    ));
}

#[test]
fn a_note_label_that_contains_the_opening_round_trips() {
    for label in ["a (note: b", "Header (note\\: CTA)", "(note: (note: "] {
        let wire = note_wire_label(label, "n2");
        assert_eq!(
            restore_note_labels(&wire),
            note_token(label, "n2"),
            "{label}"
        );
    }
    let typed = "(note: Hero [troupe-note:bad id])";
    assert_eq!(restore_note_labels(typed), typed);
}

#[test]
fn keeps_a_file_name_inside_a_note_label_as_label_text() {
    let attached =
        json!({ "type": "resource_link", "uri": "file:///w/README.md", "name": "README.md" });
    let wire = format!(
        "{} and (README.md)",
        note_wire_label("Review (README.md)", "note-9")
    );
    let out = wire_blocks_to_display(vec![text(&wire), attached]);
    let pill = Pill::File {
        display: "README.md".into(),
        abs_path: "/w/README.md".into(),
    }
    .token();
    assert_eq!(
        out[0],
        text(&format!(
            "{} and {pill}",
            note_token("Review (README.md)", "note-9")
        ))
    );
}

#[test]
fn turns_a_tools_instruction_text_back_into_its_pill() {
    let browser = "(Use the browser tool from the troupe MCP server) open localhost";
    assert_eq!(
        wire_blocks_to_display(vec![text(browser)]),
        vec![text("\u{E00C}browser\u{E00D} open localhost")]
    );
    let subagents = "(Use the subagent tools from the troupe MCP server) review this";
    assert_eq!(
        wire_blocks_to_display(vec![text(subagents)]),
        vec![text("\u{E00C}orchestrate\u{E00D} review this")]
    );
}

#[test]
fn turns_a_0_4_prompt_naming_the_termul_server_back_into_pills() {
    let old = "(Use the browser tool from the termul MCP server) open localhost and (Use the canvas tools from the termul MCP server)";
    assert_eq!(
        wire_blocks_to_display(vec![text(old)]),
        vec![text(
            "\u{E00C}browser\u{E00D} open localhost and \u{E00C}canvas\u{E00D}"
        )]
    );
}

#[test]
fn a_file_name_inside_a_canvas_label_stays_label_text() {
    let attached =
        json!({ "type": "resource_link", "uri": "file:///w/auth.ts", "name": "auth.ts" });
    let layer = CanvasRef {
        label: "Fix (auth.ts)".into(),
        ids: vec!["7".into()],
    };
    let wire = format!(
        "{} and (auth.ts)",
        canvas_mention::wire_label(&layer, None)
    );
    let out = wire_blocks_to_display(vec![text(&wire), attached]);
    let pill = Pill::File {
        display: "auth.ts".into(),
        abs_path: "/w/auth.ts".into(),
    }
    .token();
    assert_eq!(
        out[0],
        text(&format!("{} and {pill}", canvas_mention::token(&layer)))
    );
}
