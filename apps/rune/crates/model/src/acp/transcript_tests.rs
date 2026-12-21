use serde_json::{Value, json};

use super::append_block;

fn text(value: &str) -> Value {
    json!({ "type": "text", "text": value })
}

#[test]
fn text_chunks_grow_the_trailing_text_block_in_order() {
    let mut blocks = vec![text("Hel")];
    append_block(&mut blocks, text("lo, "));
    append_block(&mut blocks, text("world"));
    assert_eq!(blocks, vec![text("Hello, world")]);
}

#[test]
fn a_long_stream_keeps_every_chunk() {
    // #2951: the trailing block grows in place instead of being rebuilt per chunk.
    let mut blocks = Vec::new();
    for i in 0..20_000 {
        append_block(&mut blocks, text(&format!("{} ", i % 10)));
    }
    assert_eq!(blocks.len(), 1);
    let joined = blocks[0]["text"].as_str().expect("text");
    assert_eq!(joined.len(), 40_000);
    assert!(joined.starts_with("0 1 2 "));
    assert!(joined.ends_with("8 9 "));
}

#[test]
fn a_non_text_block_starts_a_new_block() {
    let image = json!({ "type": "image", "data": "x" });
    let mut blocks = vec![text("before")];
    append_block(&mut blocks, image.clone());
    append_block(&mut blocks, text("after"));
    assert_eq!(blocks, vec![text("before"), image, text("after")]);
}

#[test]
fn a_text_block_without_a_string_takes_the_chunk() {
    let mut blocks = vec![json!({ "type": "text" })];
    append_block(&mut blocks, text("chunk"));
    assert_eq!(blocks, vec![text("chunk")]);
    let mut blocks = vec![json!({ "type": "text", "text": 3 })];
    append_block(&mut blocks, text("chunk"));
    assert_eq!(blocks, vec![text("chunk")]);
}
