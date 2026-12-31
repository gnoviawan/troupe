//! Auto-indent (`indentSelection`, Mod-Alt-\ in `defaultKeymap`) and Mod-Enter's blank line.
//!
//! CodeMirror asks each language's indentation service where a line goes. Rune has no syntax
//! tree, so [`Editor::indent_selection`] reads the brackets: a line goes one [`INDENT`] unit
//! deeper than the line that opened the innermost bracket still open above it, and a line
//! that starts with a closer lines up with its opener. That is what the JavaScript, TypeScript,
//! JSON, CSS and Rust services give well-formed brace code. Languages whose services work
//! from layout or tags (Python, YAML, HTML, Markdown) and files with no grammar change nothing,
//! as in CodeMirror for a language without a service.

use std::collections::HashMap;

use crate::lines::map_pos;
use crate::{Editor, INDENT, Selection, line_len};

/// What the scan skips: comments, strings and templates.
#[derive(Clone, Copy)]
struct Rules {
    slash_line: bool,
    block: bool,
    template: bool,
    rust_char: bool,
}

impl Rules {
    fn for_language(lang: Option<&str>) -> Option<Self> {
        let (slash_line, block, template, rust_char) = match lang? {
            "javascript" | "typescript" => (true, true, true, false),
            "rust" => (true, true, false, true),
            "css" => (false, true, false, false),
            "json" => (false, false, false, false),
            _ => return None,
        };
        Some(Self { slash_line, block, template, rust_char })
    }
}

/// Multi-line state carried from one line to the next.
#[derive(Default)]
struct Carry {
    in_block: bool,
    in_template: bool,
}

/// Scans `chars` of line `line`, pushing the line of each opener and popping for each closer.
fn scan(chars: &[char], line: usize, rules: Rules, carry: &mut Carry, stack: &mut Vec<usize>) {
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if carry.in_block {
            if c == '*' && next == Some('/') {
                carry.in_block = false;
                i += 1;
            }
        } else if carry.in_template {
            match c {
                '\\' => i += 1,
                '`' => carry.in_template = false,
                _ => {}
            }
        } else if rules.slash_line && c == '/' && next == Some('/') {
            return;
        } else if rules.block && c == '/' && next == Some('*') {
            carry.in_block = true;
            i += 1;
        } else if rules.template && c == '`' {
            carry.in_template = true;
        } else if c == '"' || (c == '\'' && (!rules.rust_char || is_char_literal(chars, i))) {
            i = skip_string(chars, i, c);
        } else if matches!(c, '{' | '(' | '[') {
            stack.push(line);
        } else if matches!(c, '}' | ')' | ']') {
            stack.pop();
        }
        i += 1;
    }
}

/// The index of the closing quote of the string opened at `open` (or the line's end).
fn skip_string(chars: &[char], open: usize, quote: char) -> usize {
    let mut i = open + 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            c if c == quote => return i,
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// `'x'` or `'\x'`: a Rust char literal, not a lifetime.
fn is_char_literal(chars: &[char], open: usize) -> bool {
    match (chars.get(open + 1), chars.get(open + 2), chars.get(open + 3)) {
        (Some('\\'), Some(_), Some('\'')) => true,
        (Some(c), Some('\''), _) => *c != '\'',
        _ => false,
    }
}

impl Editor {
    pub(crate) fn leading_ws(&self, line: usize) -> usize {
        let start = self.text.line_to_char(line);
        self.text.slice(start..start + line_len(&self.text, line)).chars().take_while(|c| c.is_whitespace()).count()
    }

    /// Mod-Alt-\ (`indentSelection`): the selected lines go where the brackets above put them.
    pub(crate) fn indent_selection(&mut self, lang: Option<&str>, now: f64) {
        let Some(rules) = Rules::for_language(lang) else {
            return;
        };
        let range = self.sel.range();
        let (first, last) = (self.text.char_to_line(range.start), self.text.char_to_line(range.end));
        let selected = |line: usize| {
            let start = self.text.line_to_char(line);
            line >= first && line <= last && (range.is_empty() || range.end > start)
        };
        let mut updated: HashMap<usize, usize> = HashMap::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut carry = Carry::default();
        let mut changes = Vec::new();
        for line in 0..=last {
            let start = self.text.line_to_char(line);
            let chars: Vec<char> = self.text.slice(start..start + line_len(&self.text, line)).chars().collect();
            let current = chars.iter().take_while(|c| c.is_whitespace()).count();
            let indent_of = |l: usize, updated: &HashMap<usize, usize>| updated.get(&l).copied().unwrap_or_else(|| self.leading_ws(l));
            if selected(line) && !carry.in_block && !carry.in_template {
                let blank = current == chars.len();
                let closes = chars.get(current).is_some_and(|c| matches!(c, '}' | ')' | ']'));
                let want = match stack.last() {
                    _ if blank => 0,
                    Some(open) if closes => indent_of(*open, &updated),
                    Some(open) => indent_of(*open, &updated) + INDENT.len(),
                    None => 0,
                };
                updated.insert(line, want);
                if want != current || chars[..current].contains(&'\t') {
                    changes.push((start..start + current, " ".repeat(want)));
                }
            }
            scan(&chars, line, rules, &mut carry, &mut stack);
        }
        if changes.is_empty() {
            return;
        }
        let sel = Selection { anchor: map_pos(&changes, self.sel.anchor, true), head: map_pos(&changes, self.sel.head, true) };
        self.commit(&changes, sel, false, now);
    }

    /// Mod-Enter (`insertBlankLine`): a new line below the caret's line, indented like it (one
    /// unit deeper after an opening bracket), whatever the caret's column. A line of only
    /// whitespace gives up its whitespace to the new line.
    pub(crate) fn insert_blank_line(&mut self, now: f64) {
        let line = self.text.char_to_line(self.sel.range().end);
        let start = self.text.line_to_char(line);
        let end = start + line_len(&self.text, line);
        let chars: Vec<char> = self.text.slice(start..end).chars().collect();
        let indent: String = chars.iter().take_while(|c| c.is_whitespace()).collect();
        let blank = indent.chars().count() == chars.len();
        let opens = !blank && matches!(chars.iter().rfind(|c| !c.is_whitespace()), Some('{' | '(' | '['));
        let text = format!("\n{indent}{}", if opens { INDENT } else { "" });
        let from = if blank { start } else { end };
        let caret = from + text.chars().count();
        self.commit(&[(from..end, text)], Selection::caret(caret), false, now);
    }
}
