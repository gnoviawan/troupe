//! Markdown front matter as `FrontmatterProperties`: add, edit and remove keys.
//! A nested value stays read-only. A scalar commits when its field loses focus
//! or Enter is pressed. "Key cannot be empty" and "Key already exists" are the
//! add-property errors.

use std::collections::{BTreeMap, BTreeSet};

use model::editor::markdown::{self as md, Kind};
use rune::{El, Key, TextEdit, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;
use troupe_editor::{Command, Selection};

use super::Editors;
use super::view::Lens;
use crate::base::{Button, ButtonSize, ButtonVariant};
use crate::type_::{mono, sans};

/// One file's property editor.
#[derive(Default)]
pub struct File {
    pub adding: bool,
    pub key: TextEdit,
    pub error: Option<String>,
    pub drafts: BTreeMap<String, TextEdit>,
    /// The buffer value last loaded into each draft. A blur writes the draft only when
    /// the user changed it from this value.
    origins: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `raw` is the original line. `None` after this field is the one that was edited.
    Scalar { text: String, raw: Option<String> },
    /// `raw` is the original lines. `None` after an item in this list is removed.
    List { items: Vec<String>, raw: Option<String> },
    /// Shown as text. `raw` is the original lines, written back unchanged.
    Nested { display: String, raw: String },
    /// A comment, a blank line, or another line the panel does not edit.
    Kept(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub value: Value,
}

pub enum Edit {
    Set { key: String, text: String },
    Remove { key: String },
    RemoveItem { key: String, index: usize },
    Add { key: String },
}

/// The properties in a front matter block, fences included, in order.
#[must_use]
pub fn parse(block: &str) -> Vec<Entry> {
    let lines: Vec<&str> = block.lines().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < lines.len() {
        if lines[i] == "---" || lines[i] == "..." {
            i += 1;
            continue;
        }
        let Some((key, rest)) = key_line(lines[i]) else {
            out.push(Entry { key: String::new(), value: Value::Kept(lines[i].to_owned()) });
            i += 1;
            continue;
        };
        if rest.is_empty() {
            let mut j = i + 1;
            if lines.get(j).is_some_and(|l| is_item(l)) {
                let mut items = Vec::new();
                while lines.get(j).is_some_and(|l| is_item(l)) {
                    items.push(unquote(lines[j].trim().trim_start_matches('-').trim()));
                    j += 1;
                }
                let raw = lines[i..j].join("\n");
                out.push(Entry { key: key.to_owned(), value: Value::List { items, raw: Some(raw) } });
                i = j;
                continue;
            }
            if lines.get(j).is_some_and(|l| l.starts_with([' ', '\t'])) {
                let (display, raw, next) = indented_block(&lines, i);
                out.push(Entry { key: key.to_owned(), value: Value::Nested { display, raw } });
                i = next;
                continue;
            }
        }
        if is_block_scalar(&rest) {
            let (display, raw, next) = indented_block(&lines, i);
            out.push(Entry { key: key.to_owned(), value: Value::Nested { display, raw } });
            i = next;
            continue;
        }
        let line = lines[i].to_owned();
        if let Some(items) = flow_list(&rest) {
            out.push(Entry { key: key.to_owned(), value: Value::List { items, raw: Some(line) } });
        } else {
            out.push(Entry {
                key: key.to_owned(),
                value: Value::Scalar { text: unquote(&rest), raw: Some(line) },
            });
        }
        i += 1;
    }
    out
}

/// The block React writes back: a leading fence, the properties, a closing fence
/// and the newline that separates it from the body.
#[must_use]
pub fn apply_edit(block: &str, edit: Edit) -> String {
    let mut entries = parse(block);
    match edit {
        Edit::Set { key, text } => {
            let value = Value::Scalar { text: parse_scalar(&text), raw: None };
            if let Some(entry) = entries.iter_mut().find(|e| e.key == key) {
                entry.value = value;
            }
        }
        Edit::Remove { key } => entries.retain(|e| e.key != key),
        Edit::RemoveItem { key, index } => {
            if let Some(Entry { value: Value::List { items, raw }, .. }) = entries.iter_mut().find(|e| e.key == key) {
                if index < items.len() {
                    items.remove(index);
                    *raw = None;
                }
            }
        }
        Edit::Add { key } => entries.push(Entry { key, value: Value::Scalar { text: String::new(), raw: None } }),
    }
    serialize(&entries)
}

/// What a committed text field stores (`parseScalarInput`).
#[must_use]
pub fn parse_scalar(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed == "null" || trimmed == "true" || trimmed == "false" {
        return trimmed.to_owned();
    }
    if is_number(trimmed) {
        return trimmed.to_owned();
    }
    text.to_owned()
}

/// `|`, `>`, and the chomping marks. The indented lines under it are kept raw.
fn is_block_scalar(rest: &str) -> bool {
    let rest = rest.trim();
    let mut chars = rest.chars();
    matches!(chars.next(), Some('|' | '>')) && chars.all(|c| c.is_ascii_digit() || c == '-' || c == '+')
}

/// The key line at `i` plus the indented lines under it.
fn indented_block(lines: &[&str], i: usize) -> (String, String, usize) {
    let mut raw = vec![lines[i].to_owned()];
    let mut display = Vec::new();
    let mut j = i + 1;
    while lines.get(j).is_some_and(|l| l.starts_with([' ', '\t'])) {
        display.push(lines[j].trim().to_owned());
        raw.push(lines[j].to_owned());
        j += 1;
    }
    (display.join(" "), raw.join("\n"), j)
}

fn key_line(line: &str) -> Option<(String, String)> {
    if line.starts_with([' ', '\t', '-']) {
        return None;
    }
    if let Some(quote) = line.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let (key, after) = read_quoted_key(line, quote)?;
        if key.is_empty() {
            return None;
        }
        let rest = after.trim_start().strip_prefix(':')?.trim();
        return Some((key, rest.to_owned()));
    }
    let (key, rest) = line.split_once(':')?;
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    Some((key.to_owned(), rest.trim().to_owned()))
}

/// The key is quoted, so the text after the closing quote is the rest of the line.
fn read_quoted_key(line: &str, quote: char) -> Option<(String, &str)> {
    let body = line.strip_prefix(quote)?;
    let mut out = String::new();
    let mut chars = body.chars();
    if quote == '"' {
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
                continue;
            }
            if ch == '"' {
                return Some((out, chars.as_str()));
            }
            out.push(ch);
        }
        return None;
    }
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.as_str().starts_with('\'') {
                out.push('\'');
                chars.next();
                continue;
            }
            return Some((out, chars.as_str()));
        }
        out.push(ch);
    }
    None
}

/// A space, a colon, or a leading dash does not survive a plain `key:` line.
fn write_key(key: &str) -> String {
    if key.is_empty() || key.contains(char::is_whitespace) || key.contains(':') || key.starts_with('-') {
        return format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""));
    }
    key.to_owned()
}

fn is_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("- ") || trimmed == "-"
}

fn flow_list(rest: &str) -> Option<Vec<String>> {
    let rest = rest.trim();
    if !(rest.starts_with('[') && rest.ends_with(']')) {
        return None;
    }
    let inner = rest[1..rest.len() - 1].trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    if inner.contains('{') || inner.contains('[') {
        return None;
    }
    Some(inner.split(',').map(|s| unquote(s.trim())).collect())
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[0] == bytes[bytes.len() - 1] {
        let inner = &value[1..value.len() - 1];
        return if bytes[0] == b'"' { decode_double(inner) } else { inner.replace("''", "'") };
    }
    value.to_owned()
}

/// YAML double-quoted escapes. `\\` is one backslash, so a later write does not double it.
fn decode_double(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn is_number(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    // "007" stays a string. "0" and "0.5" are numbers.
    if text.starts_with("-0") && text.as_bytes().get(2).is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    if text.starts_with('0') && text.len() > 1 && text.as_bytes()[1].is_ascii_digit() {
        return false;
    }
    let mut chars = text.chars();
    if text.starts_with('-') {
        chars.next();
    }
    let body: String = chars.collect();
    let mut parts = body.split('.');
    let whole = parts.next().unwrap_or("");
    let frac = parts.next();
    parts.next().is_none() && !whole.is_empty() && whole.chars().all(|c| c.is_ascii_digit()) && frac.is_none_or(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()))
}

/// A list item that is itself a `key: value` stays a map. Quoting it would turn `- name: x` into a string.
fn write_item(item: &str) -> String {
    let trimmed = item.trim();
    if let Some((key, _)) = trimmed.split_once(':')
        && !key.is_empty()
        && !key.contains(char::is_whitespace)
        && !trimmed.contains(['\n', '"', '#', '[', ']', '{', '}'])
    {
        return trimmed.to_owned();
    }
    write_scalar(item)
}

fn write_scalar(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed == "null" || trimmed == "true" || trimmed == "false" || is_number(trimmed) {
        return trimmed.to_owned();
    }
    if must_quote(value) {
        return format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
    }
    value.to_owned()
}

/// Plain YAML would treat these as a list, a tag, a bool, or a comment.
fn must_quote(value: &str) -> bool {
    if value.is_empty() || value != value.trim() {
        return true;
    }
    if value.contains([':', '#', '\n', '"', '\'', '[', ']', '{', '}', ',', '`']) {
        return true;
    }
    if value.starts_with(['-', '?', '&', '*', '!', '|', '>', '%', '@']) {
        return true;
    }
    matches!(value.to_ascii_lowercase().as_str(), "yes" | "no" | "on" | "off" | "~")
}

fn serialize(entries: &[Entry]) -> String {
    let mut body = String::from("---\n");
    for entry in entries {
        match &entry.value {
            Value::Scalar { raw: Some(raw), .. } | Value::List { raw: Some(raw), .. } => {
                body.push_str(raw);
                if !raw.ends_with('\n') {
                    body.push('\n');
                }
            }
            Value::Scalar { text, raw: None } => {
                body.push_str(&write_key(&entry.key));
                body.push_str(": ");
                body.push_str(&write_scalar(text));
                body.push('\n');
            }
            Value::List { items, raw: None } => {
                body.push_str(&write_key(&entry.key));
                body.push_str(":\n");
                if items.is_empty() {
                    body.push_str("  []\n");
                }
                for item in items {
                    body.push_str("  - ");
                    body.push_str(&write_item(item));
                    body.push('\n');
                }
            }
            Value::Nested { raw, .. } | Value::Kept(raw) => {
                body.push_str(raw);
                if !raw.ends_with('\n') {
                    body.push('\n');
                }
            }
        }
    }
    body.push_str("---\n");
    body
}

fn icon_for(key: &str) -> &'static rune::Icon {
    match key {
        "title" => &i::TYPE,
        "type" => &i::TAG,
        "created" => &i::CALENDAR,
        "status" => &i::CIRCLE_DOT,
        "context" => &i::FOLDER_OPEN,
        _ => &i::HASH,
    }
}

impl Editors {
    /// Refresh the property fields of `path` from its buffer.
    pub fn sync_frontmatter_path(&mut self, path: &str) {
        let Some(src) = self.docs.docs.get(path).and_then(block_source) else {
            self.fm.remove(path);
            return;
        };
        self.sync_entries(path, &src);
    }

    fn sync_entries(&mut self, path: &str, src: &str) {
        let entries = parse(src);
        let file = self.fm.entry(path.to_owned()).or_default();
        let keys: BTreeSet<String> = entries.iter().filter(|e| matches!(e.value, Value::Scalar { .. })).map(|e| e.key.clone()).collect();
        file.drafts.retain(|key, _| keys.contains(key));
        file.origins.retain(|key, _| keys.contains(key));
        let mut refresh = Vec::new();
        for entry in entries {
            if let Value::Scalar { text: value, .. } = entry.value {
                let origin = file.origins.get(&entry.key).map(String::as_str).unwrap_or("");
                let untouched = file.drafts.get(&entry.key).is_none_or(|draft| draft.text == origin);
                if untouched && file.drafts.get(&entry.key).is_none_or(|draft| draft.text != value) {
                    refresh.push((entry.key, value));
                }
            }
        }
        for (key, value) in refresh {
            file.drafts.insert(key.clone(), TextEdit::new(value.clone()));
            file.origins.insert(key, value);
        }
    }

    /// Commit scalar fields whose text changed and that do not hold focus.
    pub fn frontmatter_blur(&mut self, focused: Option<&str>) -> bool {
        let drafts: Vec<(String, String, String)> = self
            .fm
            .iter()
            .flat_map(|(path, file)| file.drafts.iter().map(|(key, draft)| (path.clone(), key.clone(), draft.text.clone())))
            .collect();
        let mut pending = Vec::new();
        for (path, key, text) in drafts {
            let field = field_key(&path, &key);
            if focused == Some(field.as_str()) {
                continue;
            }
            let current = self.docs.docs.get(&path).and_then(block_source).and_then(|src| {
                parse(&src).into_iter().find(|e| e.key == key).and_then(|e| match e.value {
                    Value::Scalar { text: v, .. } => Some(v),
                    _ => None,
                })
            });
            let origin = self.fm.get(&path).and_then(|f| f.origins.get(&key)).cloned().unwrap_or_default();
            if current.as_deref() != Some(origin.as_str()) {
                // The buffer changed under an unfocused field. Take that text. Do not write the draft back.
                if let Some(file) = self.fm.get_mut(&path) {
                    let next = current.clone().unwrap_or_default();
                    file.drafts.insert(key.clone(), TextEdit::new(next.clone()));
                    file.origins.insert(key, next);
                }
                continue;
            }
            if text != origin {
                if self.docs.docs.get(&path).is_some_and(|doc| doc.read_only()) {
                    // The file is locked. Put the field back. Do not report a change every poll.
                    if let Some(draft) = self.fm.get_mut(&path).and_then(|file| file.drafts.get_mut(&key)) {
                        draft.text = origin;
                    }
                    continue;
                }
                pending.push((path, key, text));
            }
        }
        let mut changed = false;
        for (path, key, text) in pending {
            self.edit_frontmatter(&path, Edit::Set { key, text });
            changed = true;
        }
        changed
    }

    pub fn start_add(&mut self, path: &str) {
        let file = self.fm.entry(path.to_owned()).or_default();
        file.adding = true;
        file.error = None;
        file.key = TextEdit::new("");
    }

    pub fn cancel_add(&mut self, path: &str) {
        if let Some(file) = self.fm.get_mut(path) {
            file.adding = false;
            file.error = None;
            file.key = TextEdit::new("");
        }
    }

    /// Add the drafted key, or set "Key cannot be empty" / "Key already exists".
    pub fn commit_add(&mut self, path: &str) {
        let draft = self.fm.get(path).map(|f| f.key.text.clone()).unwrap_or_default();
        let key = draft.trim().to_owned();
        if key.is_empty() {
            if let Some(file) = self.fm.get_mut(path) {
                file.error = Some("Key cannot be empty".into());
            }
            return;
        }
        let exists = self.docs.docs.get(path).and_then(block_source).is_some_and(|src| parse(&src).iter().any(|e| e.key == key));
        if exists {
            if let Some(file) = self.fm.get_mut(path) {
                file.error = Some("Key already exists".into());
            }
            return;
        }
        self.edit_frontmatter(path, Edit::Add { key });
        if let Some(file) = self.fm.get_mut(path) {
            file.adding = false;
            file.error = None;
            file.key = TextEdit::new("");
        }
    }

    fn edit_frontmatter(&mut self, path: &str, edit: Edit) {
        let Some(doc) = self.docs.docs.get(path) else { return };
        if doc.read_only() {
            return;
        }
        let rope = doc.editor.rope().clone();
        let blocks = md::blocks(&rope);
        let Some(block) = blocks.into_iter().find(|b| b.kind == Kind::Frontmatter) else { return };
        let src = md::source(&rope, &block);
        let next = apply_edit(&src, edit);
        let from = rope.line_to_char(block.lines.start);
        let to = if block.lines.end < rope.len_lines() { rope.line_to_char(block.lines.end) } else { rope.len_chars() };
        self.apply(path, Command::Select(Selection { anchor: from, head: to }));
        self.apply(path, Command::Insert(next));
        if let Some(file) = self.fm.get_mut(path) {
            file.drafts.clear();
            file.origins.clear();
        }
        self.sync_frontmatter_path(path);
    }
}

fn block_source(doc: &model::editor::Doc) -> Option<String> {
    let rope = doc.editor.rope();
    if rope.len_lines() == 0 {
        return None;
    }
    // A file that does not open with a fence has no front matter. Do not scan it.
    let first = rope.slice(0..troupe_editor::line_len(rope, 0)).to_string();
    if first.trim() != "---" {
        return None;
    }
    let blocks = md::blocks(rope);
    let block = blocks.iter().find(|b| b.kind == Kind::Frontmatter)?;
    Some(md::source(rope, block))
}

fn field_key(path: &str, key: &str) -> String {
    format!("fm-value-{path}-{key}")
}

/// `FrontmatterProperties` for the front matter block `src`.
pub fn panel<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, src: &str) -> El {
    let c = &t.colors;
    let entries = parse(src);
    let file = editors.fm.get(path);
    let mut list = col().w_full().gap(4.0);
    for entry in &entries {
        if matches!(entry.value, Value::Kept(_)) {
            continue;
        }
        list = list.child(row_for(editors, t, lens, path, entry));
    }
    let mut body = col()
        .key(format!("frontmatter-{path}"))
        .w_full()
        .gap(4.0)
        .py(8.0)
        .mb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .role("region")
        .label("Properties")
        .child(text("Properties").font(sans(11.0, 600.0, 16.0)).color(c.muted_foreground))
        .child(list);
    if file.is_some_and(|f| f.adding) {
        body = body.child(add_form(t, lens, path, file));
    } else {
        let picked = path.to_owned();
        body = body.child(
            Button::new("Add property")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .icon(&i::PLUS)
                .build(t)
                .key(format!("fm-add-{path}"))
                .on_press(move |s: &mut S| lens(s).start_add(&picked)),
        );
    }
    body
}

fn row_for<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry) -> El {
    let c = &t.colors;
    let key = entry.key.clone();
    let mut row_el = row()
        .key(format!("fm-row-{path}-{key}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(icon(icon_for(&key), 14.0).color(c.muted_foreground))
        .child(text(key.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).w(96.0));
    row_el = row_el.child(value_el(editors, t, lens, path, entry));
    let remove = path.to_owned();
    let label = format!("Remove {key}");
    row_el.child(
        Button::icon_only(&i::TRASH2, label, ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .build(t)
            .key(format!("fm-remove-{path}-{key}"))
            .on_press(move |s: &mut S| lens(s).edit_frontmatter(&remove, Edit::Remove { key: key.clone() })),
    )
}

fn value_el<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry) -> El {
    let c = &t.colors;
    match &entry.value {
        Value::Nested { display, .. } => text(display.clone())
            .font(mono(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .key(format!("fm-nested-{path}-{}", entry.key))
            .role("group")
            .label(entry.key.clone())
            .help("Nested value (read-only)")
            .grow(1.0)
            .min_w(0.0),
        Value::List { items, .. } => list_value(t, lens, path, &entry.key, items),
        Value::Scalar { .. } => scalar_field(editors, t, lens, path, &entry.key),
        Value::Kept(_) => el(),
    }
}

fn scalar_field<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, key: &str) -> El {
    let c = &t.colors;
    let Some(edit) = editors.fm.get(path).and_then(|f| f.drafts.get(key)) else {
        return el().grow(1.0);
    };
    let (path_e, key_e) = (path.to_owned(), key.to_owned());
    text_input(edit, sans(13.0, 400.0, 20.0))
        .single_line()
        .key(field_key(path, key))
        .label(key.to_owned())
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(32.0)
        .on_edit(move |s: &mut S| {
            let editors = lens(s);
            if let Some(draft) = editors.fm.get_mut(&path_e).and_then(|f| f.drafts.get_mut(&key_e)) {
                return draft;
            }
            &mut editors.spare
        })
        .on_input_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut Tx| {
            if matches!(ev.key, Key::Enter) {
                lens(s).frontmatter_blur(None);
                return true;
            }
            false
        })
}

fn list_value<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, key: &str, items: &[String]) -> El {
    let c = &t.colors;
    let mut wrap = row()
        .key(format!("fm-list-{path}-{key}"))
        .role("group")
        .label(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0);
    if items.is_empty() {
        wrap = wrap.child(text("[]").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    for (index, item) in items.iter().enumerate() {
        let (path_i, key_i) = (path.to_owned(), key.to_owned());
        let label = format!("Remove {item} from {key}");
        wrap = wrap.child(
            row()
                .gap(4.0)
                .items_center()
                .fill(c.secondary)
                .radius(6.0)
                .px(6.0)
                .h(24.0)
                .child(icon(&i::LIST, 12.0).color(c.muted_foreground))
                .child(text(item.clone()).font(sans(12.0, 400.0, 16.0)).color(c.foreground))
                .child(
                    Button::icon_only(&i::X, label, ButtonSize::IconXs)
                        .variant(ButtonVariant::Ghost)
                        .build(t)
                        .key(format!("fm-item-{path}-{key}-{index}"))
                        .on_press(move |s: &mut S| {
                            lens(s).edit_frontmatter(&path_i, Edit::RemoveItem { key: key_i.clone(), index });
                        }),
                ),
        );
    }
    wrap
}

fn add_form<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, file: Option<&File>) -> El {
    let c = &t.colors;
    let Some(file) = file else { return el() };
    let path_k = path.to_owned();
    let path_a = path.to_owned();
    let path_c = path.to_owned();
    let path_add = path.to_owned();
    let path_cancel = path.to_owned();
    let mut form = col().gap(4.0).w_full();
    form = form.child(
        row()
            .gap(8.0)
            .items_center()
            .child(
                text_input(&file.key, sans(13.0, 400.0, 20.0))
                    .single_line()
                    .key(format!("fm-new-key-{path}"))
                    .label("Property key")
                    .placeholder("Property key".to_owned(), c.muted_foreground)
                    .color(c.foreground)
                    .grow(1.0)
                    .h(32.0)
                    .on_edit(move |s: &mut S| &mut lens(s).fm.entry(path_k.clone()).or_default().key)
                    .on_input_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut Tx| {
                        if matches!(ev.key, Key::Enter) {
                            lens(s).commit_add(&path_a);
                            return true;
                        }
                        if matches!(ev.key, Key::Escape) {
                            lens(s).cancel_add(&path_c);
                            return true;
                        }
                        false
                    }),
            )
            .child(Button::new("Add").size(ButtonSize::Xs).build(t).key(format!("fm-commit-{path}")).on_press(move |s: &mut S| lens(s).commit_add(&path_add)))
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key(format!("fm-cancel-{path}"))
                    .on_press(move |s: &mut S| lens(s).cancel_add(&path_cancel)),
            ),
    );
    if let Some(error) = &file.error {
        form = form.child(text(error.clone()).font(sans(12.0, 400.0, 16.0)).color(c.destructive).key(format!("fm-error-{path}")));
    }
    form
}
