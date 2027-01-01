use serde_json::{Value, json};

use super::*;

fn message(id: &str, role: &str, blocks: Value) -> ChatMessage {
    serde_json::from_value(json!({ "id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": 0 }))
        .expect("a message")
}

fn msg(id: &str, role: &str, text: &str) -> ChatMessage {
    message(id, role, json!([{ "type": "text", "text": text }]))
}

fn nav(index: usize, draft: &str) -> Nav {
    Nav { index: Some(index), draft: draft.to_owned() }
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn lists_user_prompts_newest_first() {
    let messages = [msg("1", "user", "first"), msg("2", "agent", "reply"), msg("3", "user", "second")];
    assert_eq!(entries(&messages, false), list(&["second", "first"]));
}

#[test]
fn joins_the_text_blocks_of_one_message_and_skips_other_block_types() {
    let blocks = json!([
        { "type": "text", "text": "look at " },
        { "type": "image", "data": "x", "mimeType": "image/png" },
        { "type": "text", "text": "this" }
    ]);
    assert_eq!(entries(&[message("1", "user", blocks)], false), list(&["look at this"]));
}

#[test]
fn skips_prompts_without_text_and_collapses_consecutive_repeats() {
    let messages = [
        msg("1", "user", "again"),
        msg("2", "user", "   "),
        msg("3", "user", "again"),
        msg("4", "thought", "hmm"),
        msg("5", "user", "other"),
        msg("6", "user", "again"),
    ];
    assert_eq!(entries(&messages, false), list(&["again", "other", "again"]));
}

#[test]
fn skips_what_the_host_wrote() {
    let messages = [msg("turn:1", "user", "mine"), msg("turn:crew-2", "user", "From Nina\n\nStock"), msg("turn:routine-3", "user", "Routine · Sweep"), msg("turn:claude-limit-4", "user", "Troupe moved this chat")];
    assert_eq!(entries(&messages, true), list(&["mine"]));
    assert_eq!(entries(&messages, false), list(&["Troupe moved this chat", "mine"]), "an ordinary chat can send the notice again");
}

#[test]
fn older_with_no_history_and_newer_while_idle_are_not_for_history() {
    let entries = list(&["newest", "middle", "oldest"]);
    assert_eq!(step(&Nav::default(), &[], Direction::Older, "draft"), None);
    assert_eq!(step(&Nav::default(), &entries, Direction::Newer, "draft"), None);
}

#[test]
fn the_first_older_step_saves_the_draft_and_loads_the_newest_prompt() {
    let entries = list(&["newest", "middle", "oldest"]);
    assert_eq!(
        step(&Nav::default(), &entries, Direction::Older, "my draft"),
        Some(Step { nav: nav(0, "my draft"), text: Some("newest".into()) })
    );
}

#[test]
fn walks_to_older_prompts_and_stops_at_the_oldest() {
    let entries = list(&["newest", "middle", "oldest"]);
    assert_eq!(
        step(&nav(0, "d"), &entries, Direction::Older, "newest"),
        Some(Step { nav: nav(1, "d"), text: Some("middle".into()) })
    );
    assert_eq!(step(&nav(2, "d"), &entries, Direction::Older, "oldest"), Some(Step { nav: nav(2, "d"), text: None }));
}

#[test]
fn walks_back_to_newer_prompts_and_then_restores_the_draft() {
    let entries = list(&["newest", "middle", "oldest"]);
    assert_eq!(
        step(&nav(2, "d"), &entries, Direction::Newer, "oldest"),
        Some(Step { nav: nav(1, "d"), text: Some("middle".into()) })
    );
    assert_eq!(
        step(&nav(0, "d"), &entries, Direction::Newer, "newest"),
        Some(Step { nav: Nav::default(), text: Some("d".into()) })
    );
}

#[test]
fn clamps_an_index_left_past_the_end_by_a_shorter_history() {
    let entries = list(&["newest", "middle", "oldest"]);
    assert_eq!(
        step(&nav(5, "d"), &entries, Direction::Older, "x"),
        Some(Step { nav: nav(2, "d"), text: Some("oldest".into()) })
    );
    assert_eq!(
        step(&nav(5, "d"), &entries, Direction::Newer, "x"),
        Some(Step { nav: nav(2, "d"), text: Some("oldest".into()) })
    );
    assert_eq!(step(&nav(3, "d"), &[], Direction::Newer, "x"), Some(Step { nav: Nav::default(), text: Some("d".into()) }));
}

#[test]
fn what_a_message_to_a_teammate_answers_is_not_among_the_words_that_come_back() {
    let quote = "> Mia: The mail is ready.";
    let messages = [msg("turn:1", "user", &format!("{quote}\n\nSend it.")), msg("turn:2", "user", quote)];
    assert_eq!(entries(&messages, true), list(&["Send it."]));
    assert_eq!(entries(&messages, false).len(), 2, "in an ordinary chat they typed it");
}
