//! Runs the keys in `fixtures/codemirror.jsonl` in [`Editor`] and checks the
//! text and the selection after each against what the real CodeMirror had
//! (`tools/parity/depth/editor-random.ts`).

use serde_json::Value;
use troupe_editor::{Command, Editor, Motion, Selection, Spot};

fn command(step: &Value, lang: Option<&'static str>) -> Command {
    let key = step["key"].as_str().expect("a key");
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
        "DocEnd" => motion(Motion::DocEnd),
        "Insert" => Command::Insert(step["insert"].as_str().expect("a text").into()),
        "Newline" => Command::Newline,
        "InsertBlankLine" => Command::InsertBlankLine,
        "Indent" => Command::Indent,
        "Outdent" => Command::Outdent,
        "MoveLineUp" => Command::MoveLines { down: false },
        "MoveLineDown" => Command::MoveLines { down: true },
        "CopyLineDown" => Command::CopyLines { down: true },
        "ToggleComment" => Command::ToggleComment(lang),
        "ToggleBlockComment" => Command::ToggleBlockComment(lang),
        "Undo" => Command::Undo,
        "Redo" => Command::Redo,
        other => panic!("no such key: {other}"),
    }
}

/// A press at the first of `spots` and a drag over the others.
fn point(editor: &mut Editor, spots: &[Value], time: f64) {
    for (i, value) in spots.iter().enumerate() {
        let number = |name: &str| value[name].as_u64().expect("a number");
        let flag = |name: &str| value[name].as_bool().expect("a flag");
        let spot = Spot { at: usize::try_from(number("at")).expect("it fits"), after: flag("after") };
        let clicks = u32::try_from(number("clicks")).expect("it fits");
        editor.apply(if i == 0 { Command::Press { spot, clicks, shift: flag("shift") } } else { Command::Drag(spot) }, time);
    }
}

fn selection(value: &Value) -> Selection {
    let at = |end: usize| usize::try_from(value[end].as_u64().expect("an offset")).expect("it fits");
    Selection { anchor: at(0), head: at(1) }
}

#[test]
fn the_keys_do_what_codemirror_did() {
    let path = std::env::var("CODEMIRROR_CASES").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codemirror.jsonl").into());
    let cases = std::fs::read_to_string(path).expect("cases");
    let mut failures = Vec::new();
    assert!(cases.lines().count() >= 800, "the recordings are cut off");
    for case in cases.lines() {
        let case: Value = serde_json::from_str(case).expect("json");
        let mut editor = Editor::new(case["doc"].as_str().expect("a text"));
        editor.apply(Command::Select(selection(&case["selection"])), 0.0);
        let lang = ["css", "python", "rust", "typescript"].into_iter().find(|lang| case["lang"] == *lang);
        editor.set_language(lang);
        let steps = case["steps"].as_array().expect("steps");
        assert!(!steps.is_empty(), "a case without steps");
        for step in steps {
            let before = (editor.text(), editor.selection());
            let time = step["at"].as_f64().expect("a time");
            match step["spots"].as_array() {
                Some(spots) => point(&mut editor, spots, time),
                None => {
                    editor.apply(command(step, lang), time);
                }
            }
            let (got, want) = ((editor.text(), editor.selection()), (step["text"].as_str().expect("a text").to_owned(), selection(&step["selection"])));
            // The selection after a redo is CodeMirror's guess.
            if got.0 != want.0 || (got.1 != want.1 && step["key"] != "Redo") {
                failures.push(format!("{} in {before:?}: {got:?}, want {want:?}", step["key"]));
                break;
            }
        }
    }
    assert!(failures.is_empty(), "{} cases differ\n{}", failures.len(), failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
