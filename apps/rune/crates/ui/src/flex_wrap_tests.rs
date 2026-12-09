//! `El::wrap` sets text wrapping only. A `row()` that should break its children onto
//! new lines uses `flex_wrap` (CSS `flex-wrap: wrap`). These tests keep `row().wrap()`
//! out of production views and check that a narrow chip row actually wraps.

use std::path::PathBuf;

use model::github::{CheckRollup, ItemKind, ItemState, Label, ListItem};
use rune::{Cx, El, Env, Runtime, row, text};

use crate::github::list_row;

/// Byte offsets of `.wrap(` that belong to a `row()` chain, not to a nested call.
fn row_wrap_offsets(src: &str) -> Vec<usize> {
    let src = blank_comments_and_strings(src);
    let bytes = src.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    while let Some(rel) = src[i..].find("row") {
        let at = i + rel;
        let after = at + 3;
        let boundary_before =
            at == 0 || !bytes[at - 1].is_ascii_alphanumeric() && bytes[at - 1] != b'_';
        let next = bytes.get(after).copied();
        if !boundary_before || next.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            i = after;
            continue;
        }
        let mut k = after;
        while bytes.get(k).is_some_and(|c| c.is_ascii_whitespace()) {
            k += 1;
        }
        if bytes.get(k) != Some(&b'(') {
            i = after;
            continue;
        }
        let mut depth = 1;
        k += 1;
        while k < bytes.len() && depth > 0 {
            match bytes[k] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            k += 1;
        }
        while k < bytes.len() {
            let mut m = k;
            while bytes.get(m).is_some_and(|c| c.is_ascii_whitespace()) {
                m += 1;
            }
            if bytes.get(m) != Some(&b'.') {
                break;
            }
            let dot = m;
            m += 1;
            let name_start = m;
            while bytes
                .get(m)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                m += 1;
            }
            let name = &src[name_start..m];
            while bytes.get(m).is_some_and(|c| c.is_ascii_whitespace()) {
                m += 1;
            }
            if bytes.get(m) != Some(&b'(') {
                break;
            }
            if name == "wrap" {
                hits.push(dot);
            }
            depth = 1;
            m += 1;
            while m < bytes.len() && depth > 0 {
                match bytes[m] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                m += 1;
            }
            k = m;
        }
        i = after;
    }
    hits
}

fn blank_comments_and_strings(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = vec![b' '; b.len()];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut depth = 1;
            while i + 1 < b.len() && depth > 0 {
                if b[i] == b'/' && b[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if b[i] == b'*' && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        if is_string_start(b, i) {
            i = string_end(b, i);
            continue;
        }
        if b[i] == b'\'' {
            i = char_end(b, i);
            continue;
        }
        let width = (src[i..].chars().next().map_or(1, char::len_utf8)).min(b.len() - i);
        out[i..i + width].copy_from_slice(&b[i..i + width]);
        i += width;
    }
    String::from_utf8(out).expect("blanks stay valid UTF-8")
}

fn char_end(b: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    if b.get(i) == Some(&b'\\') {
        i += 1;
        if b.get(i) == Some(&b'u') && b.get(i + 1) == Some(&b'{') {
            i += 2;
            while i < b.len() && b[i] != b'}' {
                i += 1;
            }
            i = (i + 1).min(b.len());
        } else if b.get(i) == Some(&b'x') {
            i += 1;
            let mut n = 0;
            while n < 2 && i < b.len() && b[i].is_ascii_hexdigit() {
                i += 1;
                n += 1;
            }
        } else if i < b.len() {
            i += 1;
        }
    } else if i < b.len() {
        let rest = &b[i..];
        let width = std::str::from_utf8(rest)
            .ok()
            .and_then(|s| s.chars().next())
            .map_or(1, char::len_utf8);
        i += width.min(rest.len());
    }
    if b.get(i) == Some(&b'\'') {
        i += 1;
    }
    i
}

fn is_string_start(b: &[u8], i: usize) -> bool {
    if b[i] == b'"' {
        return true;
    }
    if matches!(b[i], b'b' | b'c') && b.get(i + 1) == Some(&b'"') {
        return true;
    }
    if b[i] == b'b' && b.get(i + 1) == Some(&b'r') && looks_like_raw_string(&b[i + 1..]) {
        return true;
    }
    b[i] == b'r' && looks_like_raw_string(&b[i..])
}

fn string_end(b: &[u8], i: usize) -> usize {
    let start = if matches!(b[i], b'b' | b'c')
        && b.get(i + 1) != Some(&b'"')
        && b.get(i + 1) == Some(&b'r')
    {
        i + 1
    } else if matches!(b[i], b'b' | b'c') {
        i + 1
    } else {
        i
    };
    string_span(b, start).1
}

fn looks_like_raw_string(b: &[u8]) -> bool {
    let mut i = 1;
    while b.get(i) == Some(&b'#') {
        i += 1;
    }
    b.get(i) == Some(&b'"')
}

fn string_span(b: &[u8], start: usize) -> (usize, usize) {
    if b[start] == b'"' {
        let mut i = start + 1;
        while i < b.len() {
            if b[i] == b'\\' {
                i += 2;
                continue;
            }
            if b[i] == b'"' {
                return (start, i + 1);
            }
            i += 1;
        }
        return (start, b.len());
    }
    let mut hashes = 0;
    let mut i = start + 1;
    while b.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if b.get(i) != Some(&b'"') {
        return (start, start + 1);
    }
    i += 1;
    let end_mark = {
        let mut mark = vec![b'"'];
        mark.extend(std::iter::repeat(b'#').take(hashes));
        mark
    };
    while i + end_mark.len() <= b.len() {
        if &b[i..i + end_mark.len()] == end_mark.as_slice() {
            return (start, i + end_mark.len());
        }
        i += 1;
    }
    (start, b.len())
}

fn line_of(src: &str, offset: usize) -> usize {
    src[..offset].bytes().filter(|b| *b == b'\n').count() + 1
}

#[test]
fn the_scanner_ignores_text_wrap_and_nested_calls() {
    let src = r#"
        row().wrap()
        row().child(text("keep").wrap())
        row()
            .flex_wrap()
            .child(text("x").wrap())
        // row().wrap()
        text("only").wrap()
        let note = "row().wrap()";
        /* outer /* inner */ row().wrap() */
        row().child(text(format!("{}", '\x61'))).wrap()
        row().child('\n').wrap()
    "#;
    let lines: Vec<usize> = row_wrap_offsets(src)
        .into_iter()
        .map(|o| line_of(src, o))
        .collect();
    assert_eq!(lines, vec![2, 11, 12], "{lines:?}");
}

/// Production views. `automation_inspector.rs` still has one `row().wrap()`; PR #2556
/// replaces that call, so this file stays out of this change.
fn production_row_wraps() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut hits = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "target" || name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "tests.rs" {
                continue;
            }
            if name == "automation_inspector.rs" {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&path) else {
                continue;
            };
            for offset in row_wrap_offsets(&src) {
                hits.push(format!("{}:{}", path.display(), line_of(&src, offset)));
            }
        }
    }
    hits
}

#[test]
fn production_rows_do_not_call_text_wrap() {
    let hits = production_row_wraps();
    assert!(
        hits.is_empty(),
        "row().wrap() does not flex-wrap; use flex_wrap:\n{}",
        hits.join("\n")
    );
}

fn chip_rects(flex: bool) -> (Vec<[f32; 4]>, [f32; 4]) {
    fn view(flex: &bool, _: &mut Cx<bool>) -> El {
        let mut line = row().key("line").w(120.0).gap(4.0);
        if *flex {
            line = line.flex_wrap();
        } else {
            line = line.wrap();
        }
        let line = line.children((0..3).map(|i| {
            row()
                .key(format!("chip-{i}"))
                .w(50.0)
                .h(20.0)
                .child(text(format!("Chip {i}")))
        }));
        // The window stretches its root. A column that does not stretch its child keeps the
        // 120-point row, which is too narrow for three 50-point chips.
        rune::col().w_full().items_start().child(line)
    }
    let mut rt = Runtime::new(flex, view, (240.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rect = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} drawn"))
            .rect
    };
    let chips = (0..3).map(|i| rect(&format!("chip-{i}"))).collect();
    (chips, rect("line"))
}

#[test]
fn wrap_leaves_a_row_on_one_line_and_flex_wrap_breaks_it() {
    let (nowrap, line) = chip_rects(false);
    let y0 = nowrap[0][1];
    assert!(
        nowrap.iter().all(|r| (r[1] - y0).abs() < 1.0),
        "row().wrap() is a no-op on a container, so the chips stay on one line: {nowrap:?}"
    );
    assert!(
        nowrap.iter().any(|r| r[0] + r[2] > line[0] + line[2] + 0.5),
        "the third chip overflows the 120-point row: chips {nowrap:?} line {line:?}"
    );

    let (wrapped, line) = chip_rects(true);
    let min_y = wrapped.iter().map(|r| r[1]).fold(f32::MAX, f32::min);
    let max_y = wrapped.iter().map(|r| r[1]).fold(f32::MIN, f32::max);
    assert!(
        max_y - min_y > 8.0,
        "flex_wrap puts a chip on the next line: {wrapped:?}"
    );
    for r in &wrapped {
        assert!(
            r[0] + r[2] <= line[0] + line[2] + 0.5,
            "a wrapped chip stays inside the row: chip {r:?} line {line:?}"
        );
    }
}

/// A narrow control row must give the actions row a bounded width. `flex_wrap` then
/// breaks the buttons. Without `min_w(0)` the row stays as wide as the buttons.
#[test]
fn wrapped_actions_stay_inside_a_narrow_control() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let actions = row()
            .key("actions")
            .w_full()
            .min_w(0.0)
            .shrink()
            .gap(8.0)
            .flex_wrap()
            .children((0..3).map(|i| row().key(format!("btn-{i}")).w(50.0).h(20.0)));
        // The window stretches the root. `items_start` keeps the 120-point card.
        rune::col().w_full().items_start().child(
            rune::col()
                .key("card")
                .w(120.0)
                .child(row().key("control").w_full().min_w(0.0).child(actions)),
        )
    }
    let mut rt = Runtime::new((), view, (240.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rect = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} drawn"))
            .rect
    };
    let buttons: Vec<[f32; 4]> = (0..3).map(|i| rect(&format!("btn-{i}"))).collect();
    let control = rect("control");
    let min_y = buttons.iter().map(|r| r[1]).fold(f32::MAX, f32::min);
    let max_y = buttons.iter().map(|r| r[1]).fold(f32::MIN, f32::max);
    assert!(max_y - min_y > 8.0, "the buttons wrap: {buttons:?}");
    for r in &buttons {
        assert!(
            r[0] + r[2] <= control[0] + control[2] + 0.5,
            "a button stays inside the control: button {r:?} control {control:?}"
        );
    }
}

/// `flex_wrap` moves whole children. A long message wraps only when the text itself wraps
/// and can shrink to the row.
#[test]
fn a_long_message_wraps_inside_its_row() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        rune::col().w_full().items_start().child(
            row()
                .key("line")
                .w(48.0)
                .child(text("one two three four").key("message").wrap().shrink()),
        )
    }
    let mut rt = Runtime::new((), view, (160.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let message = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("message") && !e.exiting)
        .expect("message drawn");
    assert!(
        message.rect[3] > 24.0,
        "the message uses more than one line: {:?}",
        message.rect
    );
    assert!(
        message.rect[0] + message.rect[2] <= 48.5,
        "the message stays inside the 48-point row: {:?}",
        message.rect
    );
}

fn labels() -> Vec<Label> {
    [
        "needs-design-review",
        "waiting-on-author",
        "breaking-change",
    ]
    .into_iter()
    .map(|name| Label {
        name: name.into(),
        color: "d73a4a".into(),
    })
    .collect()
}

fn list_item() -> ListItem {
    ListItem {
        kind: ItemKind::Pr,
        number: 7,
        title: "Fix the wrap".into(),
        state: ItemState::Open,
        author: "ann".into(),
        labels: labels(),
        assignees: vec![],
        comment_count: 0,
        updated_at: String::new(),
        url: String::new(),
        checks: Some(CheckRollup::Success),
    }
}

#[test]
fn github_label_chips_wrap_inside_a_narrow_list_row() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let t = theme::tokens("termul", true);
        rune::col()
            .w_full()
            .child(list_row(t, &list_item(), false, "today", false))
    }
    let mut rt = Runtime::new((), view, (180.0, 320.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let ys: Vec<(String, f32, f32)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let words = e.text?;
            labels().iter().any(|l| l.name == words).then_some((
                words,
                e.rect[1],
                e.rect[0] + e.rect[2],
            ))
        })
        .collect();
    assert_eq!(ys.len(), 3, "three label names drawn: {ys:?}");
    let min_y = ys.iter().map(|(_, y, _)| *y).fold(f32::MAX, f32::min);
    let max_y = ys.iter().map(|(_, y, _)| *y).fold(f32::MIN, f32::max);
    assert!(
        max_y - min_y > 8.0,
        "label chips wrap onto another line: {ys:?}"
    );
    for (name, _, right) in &ys {
        assert!(
            *right <= 180.5,
            "{name} overflows the 180-point row at {right}"
        );
    }
}
