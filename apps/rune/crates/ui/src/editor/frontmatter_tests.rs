//! Front matter editing: the properties panel adds, changes and removes keys,
//! and a nested value stays read-only.

use model::editor::{Event, Read, sha256_hex};
use rune::{El, Env, Runtime};

use super::Editors;
use super::frontmatter::{self, Value};

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    let path = s.docs.docs.keys().next().cloned().unwrap_or_default();
    super::view(s, |e| e, |e| e, t, &path).unwrap_or_else(rune::el)
}

fn open(disk: &str) -> Runtime<Editors> {
    let path = "/p/docs/meta.md";
    let mut e = Editors::default();
    e.open(path, None);
    let read = Read { content: disk.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(disk)) };
    e.step(Event::Loaded { path: path.to_owned(), result: Ok(read) });
    e.effects.clear();
    e.focused = Some(path.to_owned());
    let mut rt = Runtime::new(e, view, (1000.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// Presses `key` as a mouse does, over it first, then lands the motion the press starts: a row
/// that still glides is not where [`Runtime::find`] says it is.
fn tap(rt: &mut Runtime<Editors>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.016);
}

/// [`open`], with the properties unfolded and the fold's motion done, so a tap lands on its row.
fn open_rows(disk: &str) -> Runtime<Editors> {
    let mut rt = open(disk);
    tap(&mut rt, "fm-toggle-/p/docs/meta.md");
    rt.settle_all();
    for _ in 0..60 {
        rt.frame(0.016);
    }
    rt
}

fn shows(rt: &Runtime<Editors>, text: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

const DOC: &str = "---\ntitle: Doc\nstatus: draft\ncontext:\n  - alpha\n  - beta\nmetadata:\n  path: /very/long\n---\n\n# Meta\n";

#[test]
fn parse_keeps_scalars_lists_and_nested_values() {
    let entries = frontmatter::parse(DOC);
    assert_eq!(entries[0].key, "title");
    assert!(matches!(&entries[0].value, Value::Scalar { text, .. } if text == "Doc"));
    assert!(matches!(&entries[2].value, Value::List { items, .. } if items == &["alpha".to_owned(), "beta".to_owned()]));
    assert!(matches!(entries[3].value, Value::Nested { .. }));
    assert_eq!(frontmatter::parse_scalar("007"), "007");
    assert_eq!(frontmatter::parse_scalar(" true "), "true");
    assert_eq!(frontmatter::parse_scalar("12"), "12");
}

#[test]
fn the_panel_opens_folded_and_its_header_says_what_the_file_is() {
    let mut rt = open("---\n# note\ntitle: Doc\ncreated: 2026-12-22\nstatus: draft\ntype: ''\n---\n\n# Meta\n");
    let row = "fm-row-/p/docs/meta.md-title";
    assert!(shows(&rt, "Properties"));
    assert!(shows(&rt, "4"), "a comment is not a property");
    assert!(shows(&rt, "draft · 2026-12-22"), "status, type, created, without the empty one");
    assert!(rt.find(row).is_none());
    tap(&mut rt, "fm-toggle-/p/docs/meta.md");
    assert!(rt.find(row).is_some());
    assert!(!shows(&rt, "draft · 2026-12-22"), "the rows say it now");
    tap(&mut rt, "fm-toggle-/p/docs/meta.md");
    assert!(!rt.state.fm["/p/docs/meta.md"].open);
}

#[test]
fn a_nested_value_shows_a_line_for_each_of_its_keys() {
    let rt = open_rows("---\nlinks:\n  pr: 3306\n  spec: docs/a.md\n---\n");
    assert!(shows(&rt, "pr: 3306"));
    assert!(shows(&rt, "spec: docs/a.md"));
}

#[test]
fn a_nested_value_keeps_its_deeper_indent() {
    let rt = open_rows("---\nlinks:\n  pr:\n    id: 3306\n---\n");
    assert!(shows(&rt, "pr:"));
    assert!(shows(&rt, "  id: 3306"));
}

#[test]
fn the_panel_rejects_an_empty_or_duplicate_key_and_removes_a_property() {
    let path = "/p/docs/meta.md";
    let mut rt = open_rows(DOC);
    assert!(shows(&rt, "Properties"));
    assert!(shows(&rt, "Doc"));
    tap(&mut rt, &format!("fm-add-{path}"));
    tap(&mut rt, &format!("fm-commit-{path}"));
    assert!(shows(&rt, "Key cannot be empty"));
    rt.update(|e, _| {
        e.fm.get_mut(path).expect("file").key = rune::TextEdit::new("title");
    });
    rt.frame(0.016);
    tap(&mut rt, &format!("fm-commit-{path}"));
    assert!(shows(&rt, "Key already exists"));
    tap(&mut rt, &format!("fm-remove-{path}-status"));
    let text = rt.state.docs.docs[path].editor.text();
    assert!(!text.contains("status:"), "{text}");
    assert!(text.contains("title: Doc"), "{text}");
    tap(&mut rt, &format!("fm-item-{path}-context-0"));
    let text = rt.state.docs.docs[path].editor.text();
    assert!(!text.contains("alpha"), "{text}");
    assert!(text.contains("beta"), "{text}");
}

#[test]
fn on_touch_every_remove_button_answers_a_finger_over_44_points() {
    crate::pointer::sync_coarse(true);
    let rt = open_rows(DOC);
    let removes: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("Remove "))).map(|e| (e.label, e.rect)).collect();
    crate::pointer::sync_coarse(false);
    assert_eq!(removes.len(), 6, "four rows and two chips: {removes:?}");
    for (label, [_, _, w, h]) in removes {
        assert!(w >= 44.0 && h >= 44.0, "{label:?} is {w}x{h}");
    }
}

#[test]
fn a_commit_keeps_the_field_that_just_took_focus() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    rt.update(|e, _| {
        e.fm.get_mut(path).unwrap().drafts.get_mut("title").unwrap().text = "Next".into();
        let status = e.fm.get_mut(path).unwrap().drafts.get_mut("status").unwrap();
        status.text = "wip".into();
        status.anchor = 1;
        status.focus = 1;
        assert!(e.frontmatter_blur(Some(&format!("fm-value-{path}-status"))));
    });
    let text = rt.state.docs.docs[path].editor.text();
    assert!(text.contains("title: Next"), "{text}");
    assert!(text.contains("status: draft"), "{text}");
    let status = &rt.state.fm[path].drafts["status"];
    assert_eq!(status.text, "wip");
    assert_eq!((status.anchor, status.focus), (1, 1));
}

#[test]
fn a_scalar_commits_when_the_field_loses_focus() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    rt.update(|e, _| {
        e.fm.get_mut(path).unwrap().drafts.get_mut("title").unwrap().text = "Readable Doc".into();
    });
    rt.frame(0.016);
    rt.update(|e, _| {
        e.frontmatter_blur(Some(&format!("fm-value-{path}-title")));
    });
    assert!(rt.state.docs.docs[path].editor.text().contains("title: Doc"), "focus keeps the draft");
    rt.update(|e, _| {
        e.frontmatter_blur(None);
    });
    rt.frame(0.016);
    assert!(rt.state.docs.docs[path].editor.text().contains("title: Readable Doc"));
}

#[test]
fn a_locked_file_blur_does_not_keep_reporting_a_change() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    let mut reported = [false; 2];
    rt.update(|e, _| {
        e.docs.docs.get_mut(path).unwrap().draft_conflict = Some(model::editor::Draft { content: DOC.into(), saved_at: 1.0 });
        e.fm.get_mut(path).unwrap().drafts.get_mut("title").unwrap().text = "Readable Doc".into();
        reported[0] = e.frontmatter_blur(None);
        reported[1] = e.frontmatter_blur(None);
    });
    assert_eq!(reported, [false, false]);
    assert!(rt.state.docs.docs[path].editor.text().contains("title: Doc"));
    assert_eq!(rt.state.fm[path].drafts["title"].text, "Doc");
}

#[test]
fn a_buffer_change_replaces_an_unfocused_draft() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    rt.update(|e, _| {
        let text = e.docs.docs[path].editor.text();
        let start = text.find("title: Doc").expect("title");
        let from = text[..start].chars().count();
        let to = from + "title: Doc".chars().count();
        e.apply(path, troupe_editor::Command::Select(troupe_editor::Selection { anchor: from, head: to }));
        e.apply(path, troupe_editor::Command::Insert("title: Next".into()));
        e.frontmatter_blur(None);
    });
    let text = rt.state.docs.docs[path].editor.text();
    assert!(text.contains("title: Next"), "{text}");
    assert!(!text.contains("title: Doc"), "{text}");
}

#[test]
fn a_plain_value_with_an_indented_continuation_stays_whole() {
    let block = "---\ndescription: first part\n  second part\ntitle: Doc\n---\n";
    let entries = frontmatter::parse(block);
    assert!(matches!(entries[0].value, Value::Nested { .. }), "{entries:?}");
    let next = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "title".into(), text: "New".into() });
    assert!(next.contains("description: first part\n  second part"), "{next}");
    assert!(next.contains("title: New"), "{next}");
    assert!(!next.contains("second part\n  second part"), "{next}");
}

#[test]
fn an_edit_keeps_a_comment_and_a_block_scalar() {
    let block = "---\n# note\ndescription: |\n  hello\n  world\ntitle: Doc\n---\n";
    let next = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "title".into(), text: "New".into() });
    assert!(next.contains("# note"), "{next}");
    assert!(next.contains("description: |"), "{next}");
    assert!(next.contains("hello"), "{next}");
    assert!(next.contains("world"), "{next}");
    assert!(next.contains("title: New"), "{next}");
}

#[test]
fn a_list_of_multi_line_maps_is_not_rewritten() {
    let block = "---\nitems:\n  - name: x\n    value: 1\n  - name: y\n    value: 2\ntitle: Doc\n---\n";
    let entries = frontmatter::parse(block);
    assert!(matches!(entries[0].value, Value::Nested { .. }), "{entries:?}");
    let removed = frontmatter::apply_edit(block, frontmatter::Edit::RemoveItem { key: "items".into(), index: 0 });
    assert_eq!(removed, block);
    let next = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "title".into(), text: "New".into() });
    assert!(next.contains("  - name: x\n    value: 1\n  - name: y\n    value: 2"), "{next}");
    assert!(next.contains("title: New"), "{next}");
}

#[test]
fn a_quoted_list_item_stays_a_string_when_another_item_is_removed() {
    let block = "---\ntags:\n  - \"note: later\"\n  - b\n---\n";
    let next = frontmatter::apply_edit(block, frontmatter::Edit::RemoveItem { key: "tags".into(), index: 1 });
    assert!(next.contains("  - \"note: later\""), "{next}");
    assert!(!next.contains("\n  - note: later\n"), "{next}");
    assert!(!next.contains("- b"), "{next}");
    let single = "---\ntags:\n  - 'note: later'\n  - b\n---\n";
    let next = frontmatter::apply_edit(single, frontmatter::Edit::RemoveItem { key: "tags".into(), index: 1 });
    assert!(next.contains("  - 'note: later'"), "{next}");
}

#[test]
fn removing_one_map_item_keeps_the_other_map() {
    let block = "---\nitems:\n  - name: x\n  - name: y\n---\n";
    let next = frontmatter::apply_edit(block, frontmatter::Edit::RemoveItem { key: "items".into(), index: 0 });
    assert!(next.contains("  - name: y"), "{next}");
    assert!(!next.contains("\"name: y\""), "{next}");
    assert!(!next.contains("name: x"), "{next}");
}

#[test]
fn a_quoted_flow_item_stays_a_string_when_another_item_is_removed() {
    let block = "---\ntags: [\"note: later\", b]\n---\n";
    let next = frontmatter::apply_edit(block, frontmatter::Edit::RemoveItem { key: "tags".into(), index: 1 });
    assert!(next.contains("  - \"note: later\""), "{next}");
    assert!(!next.contains("\n  - note: later\n"), "{next}");
    let commas = "---\ntags: [\"a, b\", c]\n---\n";
    let next = frontmatter::apply_edit(commas, frontmatter::Edit::RemoveItem { key: "tags".into(), index: 1 });
    assert!(next.contains("\"a, b\""), "{next}");
    match &frontmatter::parse(&next)[0].value {
        Value::List { items, .. } => assert_eq!(items.len(), 1, "{next}"),
        other => panic!("{other:?} in {next}"),
    }
    let single = "---\ntags: ['note: later', b]\n---\n";
    let next = frontmatter::apply_edit(single, frontmatter::Edit::RemoveItem { key: "tags".into(), index: 1 });
    assert!(next.contains("  - 'note: later'"), "{next}");
}

#[test]
fn a_blur_commits_every_changed_field_from_one_read() {
    let path = "/p/docs/meta.md";
    let mut rt = open(DOC);
    rt.update(|e, _| {
        e.fm.get_mut(path).unwrap().drafts.get_mut("title").unwrap().text = "Next".into();
        e.fm.get_mut(path).unwrap().drafts.get_mut("status").unwrap().text = "ready".into();
        assert!(e.frontmatter_blur(None));
        assert!(!e.frontmatter_blur(None));
    });
    let text = rt.state.docs.docs[path].editor.text();
    assert!(text.contains("title: Next"), "{text}");
    assert!(text.contains("status: ready"), "{text}");
    assert!(text.contains("context:"), "{text}");
}

#[test]
fn a_key_that_starts_with_a_yaml_indicator_is_quoted() {
    for sample in ["#tags", "\"x", "'x", "[x", "{x", "&id", "*id", "!tag", "|x", ">x", "%x", "@x", "?x"] {
        let block = "---\ntitle: Doc\n---\n";
        let next = frontmatter::apply_edit(block, frontmatter::Edit::Add { key: sample.into() });
        assert!(
            frontmatter::parse(&next).iter().any(|e| e.key == sample && matches!(e.value, Value::Scalar { ref text, .. } if text.is_empty())),
            "{sample} -> {next}"
        );
        assert!(!next.lines().any(|line| line.starts_with(&format!("{sample}:"))), "{sample} -> {next}");
    }
}

#[test]
fn a_key_with_a_space_or_a_colon_stays_a_property() {
    let path = "/p/docs/meta.md";
    for sample in ["my key", "a: b", "-note", "say \"hi\""] {
        let block = "---\ntitle: Doc\n---\n";
        let next = frontmatter::apply_edit(block, frontmatter::Edit::Add { key: sample.into() });
        let entries = frontmatter::parse(&next);
        assert!(entries.iter().any(|e| e.key == sample && matches!(e.value, Value::Scalar { ref text, .. } if text.is_empty())), "{sample} -> {next}");
        let again = frontmatter::apply_edit(&next, frontmatter::Edit::Set { key: sample.into(), text: "x".into() });
        assert!(
            frontmatter::parse(&again).iter().any(|e| e.key == sample && matches!(e.value, Value::Scalar { ref text, .. } if text == "x")),
            "{sample} -> {again}"
        );
    }
    let quoted = frontmatter::parse("---\n'my key': hi\n---\n");
    assert!(quoted.iter().any(|e| e.key == "my key" && matches!(e.value, Value::Scalar { ref text, .. } if text == "hi")));
    let mut rt = open_rows(DOC);
    tap(&mut rt, &format!("fm-add-{path}"));
    rt.update(|e, _| {
        e.fm.get_mut(path).expect("file").key = rune::TextEdit::new("my key");
    });
    rt.frame(0.016);
    tap(&mut rt, &format!("fm-commit-{path}"));
    let text = rt.state.docs.docs[path].editor.text();
    assert!(text.contains("my key"), "{text}");
    assert!(shows(&rt, "my key"));
    tap(&mut rt, &format!("fm-add-{path}"));
    rt.update(|e, _| {
        e.fm.get_mut(path).expect("file").key = rune::TextEdit::new("my key");
    });
    rt.frame(0.016);
    tap(&mut rt, &format!("fm-commit-{path}"));
    assert!(shows(&rt, "Key already exists"));
}

#[test]
fn a_key_and_a_scalar_round_trip() {
    let samples = [
        "-note", "?x", ":x", "[x", "]x", "{x", "}x", "#tags", "&id", "*id", "!tag", "|x", ">x", "'x", "\"x", "%x", "@x", "`x", "a: b", "a:b", "foo # bar",
        "say \"hi\"", " hi", "hi ", " hi ", "", "héllo", "你好", "true", "false", "null", "0", "12", "0.5", "-1", "007", "yes", "no", "~", "Doc",
    ];
    for sample in samples {
        let block = "---\nhold: Doc\n---\n";
        let added = frontmatter::apply_edit(block, frontmatter::Edit::Add { key: sample.into() });
        assert!(
            frontmatter::parse(&added).iter().any(|e| e.key == sample && matches!(e.value, Value::Scalar { ref text, .. } if text.is_empty())),
            "key {sample:?} -> {added}"
        );
        let valued = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "hold".into(), text: sample.into() });
        assert!(
            frontmatter::parse(&valued).iter().any(|e| e.key == "hold" && matches!(e.value, Value::Scalar { ref text, .. } if text == sample)),
            "value {sample:?} -> {valued}"
        );
    }
}

#[test]
fn a_value_that_yaml_would_misread_is_quoted() {
    for sample in ["- draft", "*note", "&x", "!tag", "|", ">", "%x", "@x", "'abc", "yes", "no", "~"] {
        let block = "---\ntitle: Doc\n---\n";
        let next = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "title".into(), text: sample.into() });
        assert!(next.contains(&format!("title: \"{sample}\"")), "{sample} -> {next}");
    }
}

#[test]
fn editing_one_key_keeps_the_other_lines() {
    let block = "---\npath: \"C:\\\\x\"\nitems:\n  - name: x\ntitle: Doc\n---\n";
    let entries = frontmatter::parse(block);
    assert!(matches!(&entries[0].value, Value::Scalar { text, .. } if text == "C:\\x"));
    let next = frontmatter::apply_edit(block, frontmatter::Edit::Set { key: "title".into(), text: "New".into() });
    assert!(next.contains("path: \"C:\\\\x\""), "{next}");
    assert!(next.contains("  - name: x"), "{next}");
    assert!(!next.contains("\"name: x\""), "{next}");
    assert!(next.contains("title: New"), "{next}");
}
