//! Feeds the PTY recordings in `fixtures/` to [`Term`] and checks every cell, the cursor and the
//! modes at each checkpoint against the dump `@xterm/headless` made of the same bytes
//! (`tools/parity/depth/term-cells.ts`).

mod common;

use common::diff;
use serde_json::Value;
use troupe_term::Term;

fn replay(name: &str) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let bytes = std::fs::read(format!("{dir}/{name}.bin")).expect("recording");
    let dump: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{name}.cells")).expect("dump")).expect("json");
    let cols = dump["cols"].as_u64().expect("cols") as u16;
    let rows = dump["rows"].as_u64().expect("rows") as u16;
    let mut term = Term::new(cols, rows);
    let mut fed = 0;
    let checkpoints = dump["checkpoints"].as_array().expect("checkpoints");
    assert_eq!(checkpoints.len(), 3, "three checkpoints");
    for (k, want) in checkpoints.iter().enumerate() {
        let offset = want["offset"].as_u64().expect("offset") as usize;
        term.advance(&bytes[fed..offset]);
        fed = offset;
        let found = diff(&term, want);
        assert!(found.is_empty(), "{name} checkpoint {k} (byte {offset}): {} differences\n{}", found.len(), found.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    }
}

#[test]
fn shell_screens_match_xterm() {
    replay("shell");
}

#[test]
fn vim_matches_xterm() {
    replay("vim");
}

#[test]
fn htop_matches_xterm() {
    replay("htop");
}
