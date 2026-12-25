//! Markdown front matter as `FrontmatterProperties`: add, edit and remove keys.
//! A nested value stays read-only. A scalar commits when its field loses focus
//! or Enter is pressed. "Key cannot be empty" and "Key already exists" are the
//! add-property errors.

use std::collections::{BTreeMap, BTreeSet};

use model::editor::markdown::{self as md, Kind};
use rune::TextEdit;
use troupe_editor::{Command, Selection};

use super::Editors;

/// One file's property editor.
#[derive(Default)]
pub struct File {
    /// The rows show. A file opens folded.
    pub open: bool,
    pub adding: bool,
    pub key: TextEdit,
    pub error: Option<String>,
    pub drafts: BTreeMap<String, TextEdit>,
    /// The buffer value last loaded into each draft. A blur writes the draft only when
    /// the user changed it from this value.
    origins: BTreeMap<String, String>,
    /// Buffer version last compared with the drafts. An unchanged poll does not parse again.
    seen: Option<(u64, u64)>,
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
                // A continuation under an item is part of that item. A one-line
                // split would move those lines when another item is removed.
                let mut k = j;
                let mut spans = false;
                while lines.get(k).is_some_and(|l| l.starts_with([' ', '\t'])) {
                    if !is_item(lines[k]) {
                        spans = true;
                    }
                    k += 1;
                }
                if spans {
                    let (display, raw, next) = indented_block(&lines, i);
                    out.push(Entry { key: key.to_owned(), value: Value::Nested { display, raw } });
                    i = next;
                    continue;
                }
                let mut items = Vec::new();
                while lines.get(j).is_some_and(|l| is_item(l)) {
                    // Keep the source text, including quotes. Unquoting `"note: later"`
                    // would make a later rewrite emit a map.
                    items.push(lines[j].trim().trim_start_matches('-').trim().to_owned());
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
        // `description: first` plus an indented ` second` is one value. A scalar
        // of only the first line would write the old continuation back after an edit.
        if lines.get(i + 1).is_some_and(|l| l.starts_with([' ', '\t']) && !is_item(l)) {
            let (display, raw, next) = indented_block(&lines, i);
            out.push(Entry { key: key.to_owned(), value: Value::Nested { display, raw } });
            i = next;
            continue;
        }
        let line = lines[i].to_owned();
        if let Some(items) = flow_list(&rest) {
            out.push(Entry { key: key.to_owned(), value: Value::List { items, raw: Some(line) } });
        } else if let Some(text) = read_scalar(&rest) {
            out.push(Entry { key: key.to_owned(), value: Value::Scalar { text, raw: Some(line) } });
        } else {
            out.push(Entry { key: key.to_owned(), value: Value::Nested { display: rest, raw: line } });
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
        let rest = after.trim_start().strip_prefix(':')?.trim();
        return Some((key, rest.to_owned()));
    }
    let (key, rest) = line.split_once(':')?;
    // The key is plain only when parsing that token gives the same string.
    if plain(key).as_deref() != Some(key) {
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

/// Quote when `key: z` does not parse back as that same key.
fn write_key(key: &str) -> String {
    let line = format!("{key}: z");
    if key_line(&line).is_some_and(|(got, rest)| got == key && rest == "z") {
        return key.to_owned();
    }
    quote_double(key)
}

/// What a plain scalar means. `None` when the text is not a plain scalar.
/// `Some(other)` when YAML would read a different string (`yes` is `true`).
fn plain(text: &str) -> Option<String> {
    if text.is_empty()
        || text != text.trim()
        || text.chars().any(|c| matches!(c, '\n' | '\r' | '"' | '\''))
        || text.contains(": ")
        || text.contains(" #")
    {
        return None;
    }
    match text.chars().next() {
        Some(c) if matches!(c, '-' | '?' | ':' | ',' | '[' | ']' | '{' | '}' | '#' | '&' | '*' | '!' | '|' | '>' | '%' | '@' | '`' | '~') => {
            return None;
        }
        Some(_) => {}
        None => return None,
    }
    if let Some(word) = canonical_word(text) {
        return Some(word);
    }
    Some(text.to_owned())
}

/// YAML 1.1 words. The spelling `true` stays `true`. `yes` is `true`.
fn canonical_word(text: &str) -> Option<String> {
    let canonical = match text.to_ascii_lowercase().as_str() {
        "true" | "yes" | "y" | "on" => "true",
        "false" | "no" | "n" | "off" => "false",
        "null" => "null",
        _ => return None,
    };
    Some(canonical.to_owned())
}

fn quote_double(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn read_scalar(rest: &str) -> Option<String> {
    if rest.is_empty() {
        return Some(String::new());
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[0] == bytes[bytes.len() - 1] {
        return Some(unquote(rest));
    }
    plain(rest).map(|_| rest.to_owned())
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
    // A comma inside quotes is part of the item. `["a, b", c]` is two items.
    let mut items = Vec::new();
    let mut buf = String::new();
    let mut quote: Option<char> = None;
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if quote == Some('"') && ch == '\\' {
            buf.push(ch);
            buf.push(chars.next()?);
            continue;
        }
        if quote == Some('\'') && ch == '\'' && chars.peek() == Some(&'\'') {
            buf.push(ch);
            buf.push(chars.next().unwrap());
            continue;
        }
        if let Some(q) = quote {
            buf.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            buf.push(ch);
            continue;
        }
        if ch == ',' {
            // Keep the source text, including quotes. Unquoting `"note: later"`
            // would make a later rewrite emit a map.
            items.push(buf.trim().to_owned());
            buf.clear();
            continue;
        }
        buf.push(ch);
    }
    if quote.is_some() {
        return None;
    }
    items.push(buf.trim().to_owned());
    Some(items)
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
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[0] == bytes[bytes.len() - 1] {
        return trimmed.to_owned();
    }
    if let Some((key, _)) = trimmed.split_once(':')
        && !key.is_empty()
        && !key.contains(char::is_whitespace)
        && !trimmed.contains(['\n', '"', '#', '[', ']', '{', '}'])
    {
        return trimmed.to_owned();
    }
    write_scalar(item)
}

/// Quote when the plain form does not parse back as the same string.
fn write_scalar(value: &str) -> String {
    if plain(value).as_deref() == Some(value) {
        return value.to_owned();
    }
    quote_double(value)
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

/// The folded header's line: the values of `status`, `type` and `created` that are set.
#[must_use]
pub fn summary(entries: &[Entry]) -> String {
    let value = |key: &str| {
        entries.iter().find(|e| e.key == key).and_then(|e| match &e.value {
            Value::Scalar { text, .. } if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        })
    };
    ["status", "type", "created"].into_iter().filter_map(value).collect::<Vec<_>>().join(" · ")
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
        let seen = self.docs.docs.get(path).map(|doc| doc.version());
        let file = self.fm.entry(path.to_owned()).or_default();
        file.seen = seen;
        let keys: BTreeSet<String> = entries.iter().filter(|e| matches!(e.value, Value::Scalar { .. })).map(|e| e.key.clone()).collect();
        file.drafts.retain(|key, _| keys.contains(key));
        file.origins.retain(|key, _| keys.contains(key));
        let mut refresh = Vec::new();
        let mut catch_up = Vec::new();
        for entry in entries {
            if let Value::Scalar { text: value, .. } = entry.value {
                let origin = file.origins.get(&entry.key).map(String::as_str).unwrap_or("");
                let untouched = file.drafts.get(&entry.key).is_none_or(|draft| draft.text == origin);
                if untouched && file.drafts.get(&entry.key).is_none_or(|draft| draft.text != value) {
                    refresh.push((entry.key, value));
                } else if file.drafts.get(&entry.key).is_some_and(|draft| draft.text == value) && origin != value {
                    // The draft already shows the buffer. Keep its caret. Move the origin.
                    catch_up.push((entry.key.clone(), value));
                }
            }
        }
        for (key, value) in refresh {
            file.drafts.entry(key.clone()).or_default().replace_text(value.clone());
            file.origins.insert(key, value);
        }
        for (key, value) in catch_up {
            file.origins.insert(key, value);
        }
    }

    /// Commit scalar fields whose text changed and that do not hold focus.
    /// One path is parsed once. An unchanged buffer is not parsed again.
    pub fn frontmatter_blur(&mut self, focused: Option<&str>) -> bool {
        let paths: Vec<String> = self.fm.keys().cloned().collect();
        let mut pending = Vec::new();
        for path in paths {
            let version = self.docs.docs.get(&path).map(|doc| doc.version());
            let drafts: Vec<(String, String)> = self
                .fm
                .get(&path)
                .map(|file| file.drafts.iter().map(|(key, draft)| (key.clone(), draft.text.clone())).collect())
                .unwrap_or_default();
            let seen_ok = version.is_some() && self.fm.get(&path).is_some_and(|file| file.seen == version);
            let idle = seen_ok
                && drafts.iter().all(|(key, text)| {
                    let field = field_key(&path, key);
                    focused == Some(field.as_str()) || file_origin(self, &path, key) == *text
                });
            if idle {
                continue;
            }
            let scalars = self.docs.docs.get(&path).and_then(block_source).map(|src| scalar_texts(&src)).unwrap_or_default();
            let mut wrote = false;
            for (key, text) in drafts {
                let field = field_key(&path, &key);
                if focused == Some(field.as_str()) {
                    continue;
                }
                let origin = file_origin(self, &path, &key);
                let current = scalars.get(&key).cloned();
                if current.as_deref() != Some(origin.as_str()) {
                    // The buffer changed under an unfocused field. Take that text. Do not write the draft back.
                    if let Some(file) = self.fm.get_mut(&path) {
                        let next = current.unwrap_or_default();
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
                    pending.push((path.clone(), key, text));
                    wrote = true;
                }
            }
            if !wrote && let Some(file) = self.fm.get_mut(&path) {
                file.seen = version;
            }
        }
        let mut changed = false;
        for (path, key, text) in pending {
            self.edit_frontmatter(&path, Edit::Set { key, text });
            changed = true;
        }
        changed
    }

    /// Shows or folds the rows of `path`.
    pub fn toggle_frontmatter(&mut self, path: &str) {
        let file = self.fm.entry(path.to_owned()).or_default();
        file.open = !file.open;
        log::info!("[editor] front matter properties {}", if file.open { "opened" } else { "folded" });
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
        // The insert syncs this path. Leave the other drafts in place: one of them
        // may have just taken focus, and clearing it would drop its caret and text.
        self.apply(path, Command::Insert(next));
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

fn file_origin(editors: &Editors, path: &str, key: &str) -> String {
    editors.fm.get(path).and_then(|file| file.origins.get(key)).cloned().unwrap_or_default()
}

fn scalar_texts(src: &str) -> BTreeMap<String, String> {
    parse(src)
        .into_iter()
        .filter_map(|entry| match entry.value {
            Value::Scalar { text, .. } => Some((entry.key, text)),
            _ => None,
        })
        .collect()
}

mod panel;
pub use panel::panel;
