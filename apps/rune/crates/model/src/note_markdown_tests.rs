use super::*;

fn item(checked: bool, line: usize, text: &str) -> CheckItem {
    CheckItem { checked, line, text: text.into() }
}

#[test]
fn splits_checklists_from_prose() {
    let body = "Todo:\n- [ ] one\n- [x] two\n[] three\n\nafter";
    assert_eq!(
        note_segments(body),
        vec![
            NoteSegment::Prose("Todo:".into()),
            NoteSegment::Checklist(vec![item(false, 1, "one"), item(true, 2, "two"), item(false, 3, "three")]),
            NoteSegment::Prose("\nafter".into()),
        ]
    );
}

#[test]
fn fenced_code_keeps_checkbox_lines_as_prose() {
    let body = "```\n- [ ] not an item\n```\n- [X] real";
    assert_eq!(
        note_segments(body),
        vec![NoteSegment::Prose("```\n- [ ] not an item\n```".into()), NoteSegment::Checklist(vec![item(true, 3, "real")])]
    );
}

#[test]
fn rejects_lookalikes() {
    assert_eq!(note_segments("[link](x)"), vec![NoteSegment::Prose("[link](x)".into())]);
    assert_eq!(note_segments("-[ ] tight"), vec![NoteSegment::Prose("-[ ] tight".into())]);
    assert_eq!(note_segments("[ ]word"), vec![NoteSegment::Prose("[ ]word".into())]);
    assert_eq!(note_segments("* [ ]"), vec![NoteSegment::Checklist(vec![item(false, 0, "")])]);
}

#[test]
fn toggles_in_place() {
    let body = "a\n  - [ ] one\n[x] two";
    assert_eq!(toggle_checklist_line(body, 1), "a\n  - [x] one\n[x] two");
    assert_eq!(toggle_checklist_line(body, 2), "a\n  - [ ] one\n[ ] two");
    assert_eq!(toggle_checklist_line("[] short", 0), "[x] short");
    assert_eq!(toggle_checklist_line(body, 0), body, "a prose line is left alone");
    assert_eq!(toggle_checklist_line(body, 9), body, "out of range is a no-op");
    // CR and CRLF count as line breaks, as `note_segments` counts them, and stay as they were.
    let mixed = "- [ ] one\r- [ ] two\r\n- [ ] three";
    assert_eq!(note_segments(mixed), vec![NoteSegment::Checklist(vec![item(false, 0, "one"), item(false, 1, "two"), item(false, 2, "three")])]);
    assert_eq!(toggle_checklist_line(mixed, 1), "- [ ] one\r- [x] two\r\n- [ ] three");
    assert_eq!(toggle_checklist_line(mixed, 2), "- [ ] one\r- [ ] two\r\n- [x] three");
}
