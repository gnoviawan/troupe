use serde_json::json;

use super::*;

fn note(id: &str, created: f64) -> ThreadNote {
    ThreadNote {
        id: id.into(),
        chat_id: "chat".into(),
        kind: NoteKind::Freeform,
        color: NoteColor::Neutral,
        comment: String::new(),
        created_at: created,
        updated_at: created,
        ..ThreadNote::default()
    }
}

#[test]
fn sanitize_reads_only_the_chat_record_shape() {
    let raw = json!({"version":1,"notes":[
        {"id":"a","chatId":"chat","kind":"freeform","color":"neutral","comment":"hello","createdAt":1,"updatedAt":1},
        {"id":"b","chatId":"other","kind":"freeform","color":"neutral","comment":"wrong chat","createdAt":2,"updatedAt":2},
        {"id":"c","chatId":"chat","kind":"excerpt","color":"amber","comment":"","excerpt":" some text ","isCode":true,"sourceMessageId":"m1","sourceRole":"agent","createdAt":3,"updatedAt":3}
    ]});
    let notes = sanitize_notes(&raw, "chat");
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1].kind, NoteKind::Excerpt);
    assert!(notes[1].is_code);
    assert_eq!(notes[1].source_role.as_deref(), Some("agent"));
}

#[test]
fn titles_strip_list_and_checkbox_markers() {
    let mut n = note("n", 1.0);
    n.comment = "\n- [ ] ship the thing\nsecond".into();
    assert_eq!(note_title(&n), "ship the thing");
    n.kind = NoteKind::Excerpt;
    n.excerpt = Some("```rust\nfn main() {}\n```".into());
    assert_eq!(note_title(&n), "```rust");
    assert_eq!(note_kind_label(&n), "Excerpt");
    n.is_code = true;
    assert_eq!(note_kind_label(&n), "Code excerpt");
}

#[test]
fn retention_keeps_panel_order_and_drops_oldest() {
    let notes = vec![note("new", 3.0), note("mid", 2.0), note("old", 1.0)];
    let kept = retain_newest(&notes, 2);
    assert_eq!(kept.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["new", "mid"]);
}

#[test]
fn colors_rotate_only_through_excerpts() {
    assert_eq!(next_excerpt_color(&[]), NoteColor::Amber);
    let mut n = note("n", 1.0);
    n.kind = NoteKind::Excerpt;
    n.color = NoteColor::Amber;
    n.excerpt = Some("long enough excerpt".into());
    assert_eq!(next_excerpt_color(&[n]), NoteColor::Violet);
}

#[test]
fn comments_validate_against_the_react_cap() {
    assert!(valid_comment("hello"));
    assert!(!valid_comment("  "));
    assert!(!valid_comment(&"x".repeat(MAX_COMMENT_CHARS + 1)));
}

#[test]
fn limits_count_utf16_units_like_react() {
    let emoji = "\u{1f600}".repeat(MAX_COMMENT_CHARS / 2 + 1);
    assert!(!valid_comment(&emoji), "each emoji is two UTF-16 units");
    assert!(valid_comment(&"\u{1f600}".repeat(MAX_COMMENT_CHARS / 2)));
    let cut = clamp_text(&"\u{1f600}".repeat(4), 4);
    assert_eq!(cut, "\u{1f600}…", "a pair is never split");
    assert_eq!(js_len(&cut), 3);
}

#[test]
fn rail_dots_place_live_excerpts_and_stack_collisions() {
    let excerpt = |id: &str| ThreadNote { kind: NoteKind::Excerpt, excerpt: Some("x".into()), ..note(id, 1.0) };
    let (a, b, c, free) = (excerpt("a"), excerpt("b"), excerpt("c"), note("free", 1.0));
    let ids = ["m0", "m1", "m2", "m3"];
    let live = vec![(&c, "m3".to_owned()), (&a, "m1".to_owned()), (&b, "m1".to_owned()), (&free, "m0".to_owned()), (&a, "gone".to_owned())];
    let dots = rail_dots(&ids, &live);
    let got: Vec<(&str, f32, usize)> = dots.iter().map(|d| (d.note_id.as_str(), d.fraction, d.stack)).collect();
    assert_eq!(got, vec![("a", 0.375, 0), ("b", 0.375, 1), ("c", 0.875, 0)]);
    assert!(rail_dots(&[], &live).is_empty());
}

#[test]
fn note_marks_tint_each_live_source_once_by_message_id() {
    let message = |id: &str, text: &str| -> crate::acp::types::ChatMessage {
        serde_json::from_value(json!({ "id": id, "role": "agent", "streaming": false, "timestamp": 1.0,
            "blocks": [{ "type": "text", "text": text }] }))
        .expect("a message")
    };
    let messages = [message("m1", "the first answer"), message("m2", "the second answer")];
    let excerpt = |id: &str, color: NoteColor, source: &str, text: &str| ThreadNote {
        kind: NoteKind::Excerpt,
        color,
        excerpt: Some(text.into()),
        source_message_id: Some(source.into()),
        ..note(id, 1.0)
    };
    let notes = [
        excerpt("by-id", NoteColor::Amber, "m1", "first answer"),
        excerpt("reanchored", NoteColor::Blue, "compacted", "second answer"),
        excerpt("later-on-m1", NoteColor::Violet, "m1", "first answer"),
        excerpt("unmatched", NoteColor::Emerald, "compacted", "nowhere in the thread"),
        ThreadNote { source_message_id: Some("m2".into()), color: NoteColor::Neutral, ..note("freeform", 1.0) },
    ];
    let marks = note_marks(&notes, &messages, false, "chat");
    let expected = std::collections::HashMap::from([("m1".to_owned(), NoteColor::Amber), ("m2".to_owned(), NoteColor::Blue)]);
    assert_eq!(marks, expected, "first note per message wins; freeform and unmatched notes tint nothing");
}

/// Two windows changed the same record. Every note either of them added stays, and what one deleted doesn't come back.
#[test]
fn a_record_changed_in_another_window_is_merged_note_by_note() {
    let say = |id: &str, text: &str, updated_at: f64| ThreadNote { comment: text.into(), updated_at, ..note(id, 1.0) };
    let known = ["mine later", "theirs later", "deleted here", "deleted there"].map(str::to_owned).into();
    let live = [say("added here", "new", 5.0), say("mine later", "mine", 4.0), say("theirs later", "mine", 2.0), say("deleted there", "gone", 9.0)];
    let stored = [say("added there", "new", 5.0), say("deleted here", "gone", 9.0), say("theirs later", "theirs", 3.0), say("mine later", "theirs", 3.0)];
    let merged = merge_stored(&live, &stored, &known);
    let said: Vec<(&str, &str)> = merged.iter().map(|n| (n.id.as_str(), n.comment.as_str())).collect();
    assert_eq!(said, [("added there", "new"), ("added here", "new"), ("mine later", "mine"), ("theirs later", "theirs")]);
}

/// Two chats of a conversation can each have a message "m1". A note of one must not point into the other.
#[test]
fn a_note_of_an_earlier_chat_finds_only_copies_from_that_chat() {
    let message = |id: &str, text: &str| -> crate::acp::types::ChatMessage {
        serde_json::from_value(json!({ "id": id, "role": "agent", "streaming": false, "timestamp": 1.0,
            "blocks": [{ "type": "text", "text": text }] }))
        .expect("a message")
    };
    let words = "the retry loop backs off";
    let of = |source: &str| ThreadNote { kind: NoteKind::Excerpt, excerpt: Some(words.into()), source_message_id: Some(source.into()), ..note("n", 1.0) };
    let found = |note: &ThreadNote, ids: &[&str], shown_in: &str| {
        let messages: Vec<_> = ids.iter().map(|id| message(id, words)).collect();
        match resolve_source(note, &messages, false, shown_in) {
            NoteSource::Live { message_id } => Some(message_id),
            _ => None,
        }
    };
    assert_eq!(found(&of("m1"), &["m1"], "chat").as_deref(), Some("m1"), "its own chat");
    assert_eq!(found(&of("m1"), &["m1"], "next"), None, "the same id and words in the next chat");
    assert_eq!(found(&of("m1"), &["switch-splice:between:m1"], "next"), None, "a copy from a third chat");
    let copies = ["switch-splice:chat:m1", "m1"];
    assert_eq!(found(&of("m1"), &copies, "next").as_deref(), Some(copies[0]));
    assert_eq!(found(&of("live-id"), &copies, "next").as_deref(), Some(copies[0]), "by its words, when the id changed");
    // An excerpt of a message that was a copy already.
    let older = "switch-splice:before:m1";
    let changed = ThreadNote { excerpt: Some("words it no longer has".into()), ..of(older) };
    assert_eq!(found(&changed, &[older, "m1"], "next").as_deref(), Some(older));
}
