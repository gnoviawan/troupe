//! Feeds the random output and sizes in `fixtures/random.jsonl` to [`Term`] and checks every cell,
//! the cursor and the modes at the end against what `@xterm/headless` held after the same
//! (`tools/parity/depth/term-random.ts`).

mod common;

use common::diff;
use serde_json::Value;
use troupe_term::Term;

#[test]
fn random_output_and_sizes_match_xterm() {
    let cases = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/random.jsonl")).expect("cases");
    for (at, case) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(case).expect("json");
        let number = |value: &Value| value.as_u64().and_then(|n| u16::try_from(n).ok()).expect("a small number");
        let mut term = Term::with_scrollback(number(&case["cols"]), number(&case["rows"]), usize::from(number(&case["scrollback"])));
        for step in case["steps"].as_array().expect("steps") {
            match step.as_str() {
                Some(text) => term.advance(text.as_bytes()),
                None => term.resize(number(&step[0]), number(&step[1])),
            }
        }
        let found = diff(&term, &case["want"]);
        assert!(found.is_empty(), "case {at}: {}\n{}", case["steps"], found.join("\n"));
    }
}
