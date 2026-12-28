//! Every fold that CodeMirror offers in the recorded files (`tools/parity/depth/folds.ts`) is
//! offered here too, with the same lines; and no text breaks the scan.

use proptest::prelude::*;
use serde_json::Value;

use super::{Lex, opening, spans_with};
use crate::Rope;

#[test]
fn codemirrors_folds_are_offered() {
    let files = include_str!("../../tests/fixtures/folds.jsonl");
    assert!(files.lines().count() >= 30, "the recordings are cut off");
    for file in files.lines() {
        let file: Value = serde_json::from_str(file).expect("json");
        let name = file["name"].as_str().expect("a name");
        let text = Rope::from_str(file["doc"].as_str().expect("a text"));
        let spans = spans_with(&text, Lex::for_path(name));
        let folds: Vec<Vec<usize>> = serde_json::from_value(file["folds"].clone()).expect("folds");
        let code = !["md", "html", "yml"].iter().any(|e| name.ends_with(e));
        // A Python block at the end takes the empty last line along in CodeMirror.
        let last = text.to_string().trim_end().lines().count();
        for line in 0..text.len_lines() {
            let want = folds.iter().find(|fold| fold[0] == line).map(|fold| (fold[1] + 1).min(last));
            let got = opening(&spans, line).map(|span| span.end);
            let shown = text.line(line).to_string();
            // Rune also folds any brackets, and comments in every language: from the line that
            // opens them to the one that closes them.
            let closing = got.map(|end| text.line(end - 1).to_string()).unwrap_or_default();
            let pairs = [('(', ")"), ('[', "]"), ('{', "}"), ('*', "*/")];
            let more = want.is_none() && code && pairs.iter().any(|(open, close)| shown.contains(*open) && closing.contains(close));
            assert!(got == want || more, "{name}, line {}: {shown}folds to {got:?}, CodeMirror to {want:?}\n{text}", line + 1);
        }
    }
}

const PARTS: &[&str] = &[
    "\n", "\n", "\n", "  ", "    ", "\t", "a", "return ", "é", "👨\u{200d}👩", "{", "}", "(", ")", "[", "]", "<", ">", "</", "/>", "<div", "</div>",
    "<b>", "<script>", "</script>", "<br>", "<!--", "-->", "/", "/*", "*/", "//", "#", "# ", "\"", "'", "`", "${", "\\", "\"\"\"", "'''", "r#\"",
    "\"#", ":", ": ", "- ", "|", "- |", "key:", "=", "=> ", "```", "> ", "---", "| a |",
];

proptest! {
    #[test]
    fn no_text_breaks_the_folds(parts in prop::collection::vec(prop::sample::select(PARTS), 0..40)) {
        let text = Rope::from_str(&parts.concat());
        for path in ["a.ts", "a.tsx", "a.css", "a.rs", "a.py", "a.yml", "a.md", "a.html", "a.json", "a.txt"] {
            let spans = spans_with(&text, Lex::for_path(path));
            for span in &spans {
                prop_assert!(span.start + 1 < span.end && span.end <= text.len_lines(), "{path}: {span:?}");
            }
            prop_assert!(spans.is_sorted_by_key(|span| span.start));
        }
    }
}
