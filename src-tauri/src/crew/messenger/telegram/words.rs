//! How the words of an [`Out`] look in Telegram: one plain message as long as
//! they fit, and a "rich" one, made of blocks, for a table, for code and for
//! what is too long.
//!
//! Telegram could read Markdown itself. It takes HTML in it too, with buttons
//! that open web apps, pictures and hidden links, and a member's answer may
//! quote what a stranger wrote. So nothing is sent for Telegram to parse: every
//! piece goes as text in a field of its own.
//!
//! An answer with an address of the internet in it is always a plain message.
//! Only for that one Telegram has a way to say that it must show no preview, and
//! it fetches the address for a preview: one can carry something out.

use serde_json::{json, Map, Value};

use super::super::{Does, NotTaken, Out, Words, MAX_PRESS_BYTES};

/// Characters of a plain message.
const MAX_PLAIN: usize = 4096;
/// Characters, blocks (a row of a table is one) and columns of a rich one.
const MAX_RICH: usize = 32_768;
const MAX_BLOCKS: usize = 500;
const MAX_COLUMNS: usize = 20;
/// Buttons of one message. Telegram names no number; this is far more than the
/// crew needs.
const MAX_BUTTONS: usize = 20;
/// Two buttons share a line when none is longer.
const SHORT_BUTTON: usize = 20;

/// A part of a member's answer.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Code { language: String, text: String },
    Table(Vec<Vec<String>>),
}

impl Piece {
    fn has_address(&self) -> bool {
        match self {
            Self::Text(text) | Self::Code { text, .. } => has_address(text),
            Self::Table(rows) => rows.iter().flatten().any(|cell| has_address(cell)),
        }
    }

    fn as_text(&self) -> String {
        match self {
            Self::Text(text) | Self::Code { text, .. } => text.clone(),
            Self::Table(rows) => {
                let rows: Vec<String> = rows.iter().map(|row| row.join(" | ")).collect();
                rows.join("\n")
            }
        }
    }
}

fn as_text(pieces: &[Piece]) -> String {
    let pieces: Vec<String> = pieces.iter().map(Piece::as_text).collect();
    pieces.join("\n\n")
}

/// Whether anything in `text` could be taken for an address of the internet,
/// also one without its beginning, like `shop.example/menu`. A path of a file
/// may look like one, and then only its form is lost.
fn has_address(text: &str) -> bool {
    text.contains("://")
        || text.split_whitespace().any(|word| {
            let host = word.split(['/', '?']).next().unwrap_or(word);
            let has_more = host.len() < word.len();
            let has_letters = host.contains(char::is_alphabetic);
            // Numbers may be a price, or an address of four of them.
            let dots = host.trim_matches('.').matches('.').count();
            word.to_ascii_lowercase().contains("www.")
                || (has_more && dots >= if has_letters { 1 } else { 3 })
        })
}

/// The fields of `out` that sending and changing a message have in common.
pub(super) fn content(out: &Out) -> Result<Map<String, Value>, NotTaken> {
    let mut fields = match &out.words {
        Words::Exact(words) => plain(out, words)?,
        Words::Markdown(words) => {
            let pieces = pieces(words);
            match &pieces[..] {
                [] => return Err(NotTaken::Empty),
                _ if pieces.iter().any(Piece::has_address) => plain(out, &as_text(&pieces))?,
                [Piece::Text(text)] => match plain(out, text) {
                    Err(NotTaken::TooLong) => rich(out, &pieces)?,
                    fields => fields?,
                },
                _ => rich(out, &pieces)?,
            }
        }
    };
    fields.insert(
        "reply_markup".to_string(),
        json!({ "inline_keyboard": keyboard(out)? }),
    );
    Ok(fields)
}

/// How Telegram counts, or a little more than that.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn plain(out: &Out, words: &str) -> Result<Map<String, Value>, NotTaken> {
    if words.trim().is_empty() {
        return Err(NotTaken::Empty);
    }
    let who = out.who.as_deref().filter(|who| !who.is_empty());
    let text = who.map_or_else(|| words.to_string(), |who| format!("{who}\n{words}"));
    if length(&text) > MAX_PLAIN {
        return Err(NotTaken::TooLong);
    }
    let bold = who.map(|who| json!({ "type": "bold", "offset": 0, "length": length(who) }));
    let fields = json!({
        "text": text,
        "entities": bold.into_iter().collect::<Vec<_>>(),
        "link_preview_options": { "is_disabled": true },
    });
    Ok(object(fields))
}

fn rich(out: &Out, pieces: &[Piece]) -> Result<Map<String, Value>, NotTaken> {
    let mut blocks = Vec::new();
    let mut characters = 0;
    let mut count = 0;
    let mut add = |block: Value, parts: usize, long: usize| {
        blocks.push(block);
        count += parts;
        characters += long;
    };
    if let Some(who) = out.who.as_deref().filter(|who| !who.is_empty()) {
        let name = json!({ "type": "bold", "text": who });
        add(json!({ "type": "paragraph", "text": name }), 1, length(who));
    }
    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                for part in text.split("\n\n").filter(|part| !part.trim().is_empty()) {
                    add(
                        json!({ "type": "paragraph", "text": part }),
                        1,
                        length(part),
                    );
                }
            }
            Piece::Code { language, text } => {
                let mut block = json!({ "type": "pre", "text": text });
                if !language.is_empty() {
                    block["language"] = json!(language);
                }
                add(block, 1, length(text) + length(language));
            }
            Piece::Table(rows) => {
                if rows.iter().any(|row| row.len() > MAX_COLUMNS) {
                    return Err(NotTaken::TooLong);
                }
                let long = rows.iter().flatten().map(|cell| length(cell)).sum();
                add(table(rows), rows.len() + 1, long);
            }
        }
    }
    if characters > MAX_RICH || count > MAX_BLOCKS {
        return Err(NotTaken::TooLong);
    }
    // It has no address that anybody knows of. Should one be left, Telegram
    // makes no link of it without the detection.
    let fields = json!({ "rich_message": { "blocks": blocks, "skip_entity_detection": true } });
    Ok(object(fields))
}

fn table(rows: &[Vec<String>]) -> Value {
    let row = |(at, row): (usize, &Vec<String>)| {
        let cell = |text: &String| {
            let mut cell = json!({ "text": text, "align": "left", "valign": "top" });
            if at == 0 {
                cell["is_header"] = json!(true);
            }
            cell
        };
        row.iter().map(cell).collect::<Vec<_>>()
    };
    let cells: Vec<_> = rows.iter().enumerate().map(row).collect();
    json!({ "type": "table", "cells": cells, "is_bordered": true })
}

fn object(fields: Value) -> Map<String, Value> {
    match fields {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// The buttons in lines: two short ones beside each other, any other alone.
fn keyboard(out: &Out) -> Result<Vec<Vec<Value>>, NotTaken> {
    if out.buttons.len() > MAX_BUTTONS {
        return Err(NotTaken::TooLong);
    }
    let mut keys = Vec::new();
    for button in &out.buttons {
        let (field, value) = match &button.does {
            Does::Press(code) if code.is_empty() => return Err(NotTaken::Empty),
            Does::Press(code) if code.len() > MAX_PRESS_BYTES => return Err(NotTaken::TooLong),
            Does::Press(code) => ("callback_data", code),
            Does::Open(link) if !link.starts_with("https://") => return Err(NotTaken::BadLink),
            Does::Open(link) => ("url", link),
        };
        if button.words.trim().is_empty() {
            return Err(NotTaken::Empty);
        }
        keys.push(json!({ "text": button.words, field: value }));
    }
    let is_short = |button: &super::super::Button| length(&button.words) <= SHORT_BUTTON;
    let in_line = if out.buttons.iter().all(is_short) {
        2
    } else {
        1
    };
    Ok(keys.chunks(in_line).map(<[Value]>::to_vec).collect())
}

/// Takes a member's Markdown apart. Text keeps its lines and loses its marks.
/// Whatever does not look like code or a table is text, so nothing is lost.
fn pieces(markdown: &str) -> Vec<Piece> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let found = code_at(&lines, at).or_else(|| table_at(&lines, at));
        if let Some((piece, next)) = found {
            end_text(&mut text, &mut pieces);
            pieces.push(piece);
            at = next;
        } else {
            text.push_str(&without_marks(line));
            text.push('\n');
            at += 1;
        }
    }
    end_text(&mut text, &mut pieces);
    pieces
}

fn end_text(text: &mut String, pieces: &mut Vec<Piece>) {
    let words = std::mem::take(text);
    let words = words.trim_matches('\n');
    if !words.trim().is_empty() {
        pieces.push(Piece::Text(words.to_string()));
    }
}

/// The code that begins at the line `at`, and the line after it. One that has
/// no end goes to the end of the answer.
fn code_at(lines: &[&str], at: usize) -> Option<(Piece, usize)> {
    let first = lines[at].trim_start();
    let mark = first.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let long = first.chars().take_while(|c| *c == mark).count();
    let language = first[long..].trim();
    if long < 3 || language.contains(mark) {
        return None;
    }
    let is_end = |line: &&str| {
        let line = line.trim();
        line.len() >= long && line.chars().all(|c| c == mark)
    };
    let rest = &lines[at + 1..];
    let end = rest.iter().position(is_end).unwrap_or(rest.len());
    let text = rest[..end].join("\n");
    if text.trim().is_empty() {
        return None;
    }
    let language = language.split_whitespace().next().unwrap_or_default();
    let code = Piece::Code {
        language: language.to_string(),
        text,
    };
    Some((code, (at + 1 + end + 1).min(lines.len())))
}

/// The table whose first line is `at`, and the line after it.
fn table_at(lines: &[&str], at: usize) -> Option<(Piece, usize)> {
    let head = cells(lines[at])?;
    let line_under = cells(lines.get(at + 1)?)?;
    let is_line = |cell: &String| {
        let cell = cell.trim_matches(':');
        !cell.is_empty() && cell.chars().all(|c| c == '-')
    };
    if line_under.len() != head.len() || !line_under.iter().all(is_line) {
        return None;
    }
    let columns = head.len();
    let mut rows = vec![head];
    let mut next = at + 2;
    while let Some(row) = lines.get(next).and_then(|line| cells(line)) {
        rows.push(row);
        next += 1;
    }
    // A row that is longer than the first keeps all it has.
    let widest = rows.iter().map(Vec::len).max().unwrap_or(columns);
    for row in &mut rows {
        row.resize(widest, String::new());
        for cell in row {
            *cell = without_marks(cell);
        }
    }
    Some((Piece::Table(rows), next))
}

/// The cells of a line of a table, or `None` for a line without a `|`.
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if !line.contains('|') {
        return None;
    }
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = match line.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => line,
    };
    let mut cells = vec![String::new()];
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' if letters.peek() == Some(&'|') => {
                letters.next();
                cells.last_mut()?.push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut()?.push(letter),
        }
    }
    Some(cells.iter().map(|cell| cell.trim().to_string()).collect())
}

/// One line without the marks of a heading, of bold words and of code, and
/// with the address of a link beside its words.
fn without_marks(line: &str) -> String {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let line = match line[hashes..].strip_prefix(' ') {
        Some(heading) if (1..=6).contains(&hashes) => heading,
        _ => line,
    };
    let parts: Vec<&str> = line.split('`').collect();
    // An odd one is not closed, and none of them is a mark then.
    if parts.len() % 2 == 0 {
        return with_addresses(line);
    }
    let part = |(at, part): (usize, &&str)| {
        if at % 2 == 1 {
            (*part).to_string()
        } else {
            with_addresses(part)
        }
    };
    parts.iter().enumerate().map(part).collect()
}

/// `text` with "words (address)" for each `[words](address)`, also for one of a
/// picture, and without `**`.
fn with_addresses(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|middle| {
            let address = &after[middle + 2..];
            let end = address.find(')')?;
            let words = &after[..middle];
            (!words.contains('[')).then(|| (words, &address[..end], &address[end + 1..]))
        });
        let Some((words, address, behind)) = link else {
            said.push_str(&rest[..=open]);
            rest = after;
            continue;
        };
        let before = &rest[..open];
        said.push_str(before.strip_suffix('!').unwrap_or(before));
        // A title may stand behind the address.
        let address = address.split_whitespace().next().unwrap_or_default();
        match (words.trim(), address) {
            ("", address) => said.push_str(address),
            (words, "") => said.push_str(words),
            (words, address) if words == address => said.push_str(words),
            (words, address) => {
                said.push_str(words);
                said.push_str(&format!(" ({address})"));
            }
        }
        rest = behind;
    }
    said.push_str(rest);
    said.replace("**", "")
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
