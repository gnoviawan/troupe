use serde_json::json;

use super::*;

#[test]
fn the_tokens_of_every_turn_add_up() {
    let capture = RunCapture::default();
    capture.note_turn_end(&json!({ "stopReason": "end_turn" }));
    assert_eq!(capture.tokens(), SubagentUsage::default());
    let turn = json!({ "usage": { "input": 400, "output": 60, "reasoning": 40, "cacheRead": 600, "total": 1100 } });
    capture.note_turn_end(&turn);
    capture.clear_text();
    capture.note_turn_end(&turn);
    let tokens = capture.tokens();
    assert_eq!(
        (
            tokens.input_tokens,
            tokens.output_tokens,
            tokens.total_tokens
        ),
        (Some(800), Some(200), Some(2200))
    );
}
