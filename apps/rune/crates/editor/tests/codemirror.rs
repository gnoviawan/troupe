//! Runs the carets, moves and deletes in `fixtures/codemirror.jsonl` in [`Editor`] and checks the
//! text and the selection after each against what the real CodeMirror had
//! (`tools/parity/depth/editor-random.ts`).

use serde_json::Value;
use troupe_editor::{Command, Editor, Motion, Selection};

fn command(key: &str) -> Command {
    let motion = |motion| match key.strip_prefix("Select") {
        Some(_) => Command::Move { motion, extend: true },
        None => Command::Move { motion, extend: false },
    };
    match key {
        "Backspace" => Command::Backspace,
        "Delete" => Command::Delete,
        "DeleteWordBackward" => Command::DeleteWordBackward,
        "DeleteWordForward" => Command::DeleteWordForward,
        "Left" | "SelectLeft" => motion(Motion::Left),
        "Right" | "SelectRight" => motion(Motion::Right),
        "WordLeft" | "SelectWordLeft" => motion(Motion::WordLeft),
        "WordRight" | "SelectWordRight" => motion(Motion::WordRight),
        other => panic!("no such key: {other}"),
    }
}

fn selection(value: &Value) -> Selection {
    let at = |end: usize| usize::try_from(value[end].as_u64().expect("an offset")).expect("it fits");
    Selection { anchor: at(0), head: at(1) }
}

#[test]
fn moves_and_deletes_match_codemirror() {
    let path = std::env::var("CODEMIRROR_CASES").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codemirror.jsonl").into());
    let cases = std::fs::read_to_string(path).expect("cases");
    let mut failures = Vec::new();
    assert!(cases.lines().count() >= 300, "the recordings are cut off");
    for case in cases.lines() {
        let case: Value = serde_json::from_str(case).expect("json");
        let mut editor = Editor::new(case["doc"].as_str().expect("a text"));
        editor.apply(Command::Select(selection(&case["selection"])), 0.0);
        let steps = case["steps"].as_array().expect("steps");
        assert!(!steps.is_empty(), "a case without steps");
        for step in steps {
            let before = (editor.text(), editor.selection());
            let key = step["key"].as_str().expect("a key");
            editor.apply(command(key), 0.0);
            let (got, want) = ((editor.text(), editor.selection()), (step["text"].as_str().expect("a text").to_owned(), selection(&step["selection"])));
            if got != want {
                failures.push(format!("{key} in {before:?}: {got:?}, want {want:?}"));
                break;
            }
        }
    }
    assert!(failures.is_empty(), "{} cases differ\n{}", failures.len(), failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
