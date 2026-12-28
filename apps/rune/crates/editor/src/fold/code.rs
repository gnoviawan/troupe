//! Folds of code: brackets, block comments and strings over several lines, JSX tags and
//! Python's blocks. Brackets inside a string, a comment or a regular expression don't count.

use super::{Lex, Span};

/// What was opened and isn't closed yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Bracket(char),
    /// `${` in a template: its `}` returns there.
    Interpolation,
    /// `{` in a JSX tag or in the text of an element: its `}` returns there.
    Expression(Mode),
    /// `<div`, up to its `>`.
    Tag,
    /// `<div>`, up to `</div>`.
    Element,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    Template,
    Tag,
    Text,
}

/// What Python's blocks go by, for one line.
#[derive(Clone, Copy, Default)]
struct Row {
    /// It begins inside a bracket or a string, so its indent says nothing.
    inside: bool,
    /// The last character that is no space or comment, when no bracket is open after it.
    last: Option<char>,
    code: bool,
}

struct Scan<'a> {
    text: &'a [char],
    lex: Lex,
    at: usize,
    line: usize,
    mode: Mode,
    stack: Vec<(Open, usize)>,
    /// The last character that is no space or comment, and the word it ends.
    last: Option<char>,
    word: String,
    rows: Vec<Row>,
    out: Vec<Span>,
}

/// The folds of `text`, whose first line is line `first`.
pub(super) fn scan(text: &[char], lex: Lex, first: usize) -> Vec<Span> {
    let mut scan = Scan {
        text,
        lex,
        at: 0,
        line: first,
        mode: Mode::Code,
        stack: Vec::new(),
        last: None,
        word: String::new(),
        rows: vec![Row::default()],
        out: Vec::new(),
    };
    while scan.at < text.len() {
        match scan.mode {
            Mode::Code => scan.code(),
            Mode::Template => scan.template(),
            Mode::Tag => scan.tag(),
            Mode::Text => scan.element_text(),
        }
    }
    if lex == Lex::Python {
        scan.blocks(first);
    }
    scan.out
}

/// Words after which a value begins, not a division or a comparison.
const BEFORE_A_VALUE: &[&str] =
    &["return", "typeof", "case", "in", "of", "do", "else", "void", "delete", "throw", "new", "await", "yield", "instanceof", "default"];

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn is_next(&self, text: &str) -> bool {
        text.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    /// Goes on by `count` characters, over line breaks too.
    fn skip(&mut self, count: usize) {
        for _ in 0..count {
            if self.peek(0) == Some('\n') {
                self.line += 1;
                let inside = !self.stack.is_empty();
                self.rows.push(Row { inside, ..Row::default() });
            }
            self.at += 1;
        }
    }

    /// Goes on past `end`, or to the end of the text. `escapes`: a backslash hides what follows.
    fn skip_past(&mut self, end: &str, escapes: bool) {
        while self.at < self.text.len() && !self.is_next(end) {
            self.skip(1 + usize::from(escapes && self.peek(0) == Some('\\')));
        }
        self.skip(end.chars().count());
    }

    /// Where the string that starts here ends on this line.
    fn end_on_line(&self, end: char) -> Option<usize> {
        let mut i = 1;
        loop {
            match self.peek(i)? {
                '\n' => return None,
                '\\' => i += 2,
                c if c == end => return Some(i + 1),
                _ => i += 1,
            }
        }
    }

    fn saw(&mut self, c: char) {
        self.last = Some(c);
        self.word.clear();
        self.mark(c);
    }

    fn mark(&mut self, c: char) {
        let open = !self.stack.is_empty();
        if let Some(row) = self.rows.last_mut() {
            row.code = true;
            row.last = (!open).then_some(c);
        }
    }

    fn fold(&mut self, start: usize) {
        if self.line > start {
            self.out.push(Span { start, end: self.line + 1 });
        }
    }

    /// Runs `skip`, over a string or a comment, and folds the lines it took.
    fn whole(&mut self, skip: impl FnOnce(&mut Self)) {
        let start = self.line;
        skip(self);
        // Only its first line is indented code.
        let first = self.rows.len() - (self.line - start);
        for row in &mut self.rows[first..] {
            row.inside = true;
        }
        self.fold(start);
    }

    /// Whether a value can begin here: after an operator, an opening bracket or a keyword.
    fn value_begins(&self) -> bool {
        match self.last {
            None => true,
            Some('>') => self.at >= 2 && self.text[..self.at].iter().rev().skip_while(|c| c.is_whitespace()).nth(1) == Some(&'='),
            Some(c) if c.is_alphanumeric() || c == '_' || c == '$' => BEFORE_A_VALUE.contains(&self.word.as_str()),
            Some(c) => "(,=:[!&|?{};+-*%^~".contains(c),
        }
    }

    fn code(&mut self) {
        let Some(c) = self.peek(0) else { return };
        let script = matches!(self.lex, Lex::Script { .. });
        match c {
            _ if c.is_whitespace() => self.skip(1),
            '#' if self.lex == Lex::Python => self.skip_line(),
            '/' if self.is_next("//") && self.slashes_comment() => self.skip_line(),
            '/' if self.is_next("/*") && !matches!(self.lex, Lex::Python | Lex::Yaml) => self.whole(|s| {
                s.skip(2);
                let mut depth = 1;
                while depth > 0 && s.at < s.text.len() {
                    let nested = s.lex == Lex::Rust && s.is_next("/*");
                    let ends = s.is_next("*/");
                    depth = depth + usize::from(nested) - usize::from(ends);
                    s.skip(if nested || ends { 2 } else { 1 });
                }
            }),
            '/' if script && self.value_begins() && self.regex().is_some() => {
                self.skip(self.regex().unwrap_or(1));
                self.saw(')');
            }
            '<' if self.lex == (Lex::Script { jsx: true }) && self.value_begins() && self.tag_begins() => self.open_tag(),
            '`' if script || self.lex == Lex::CLike => {
                self.skip(1);
                self.mode = Mode::Template;
            }
            '"' | '\'' => {
                self.string(c);
                self.saw('"');
            }
            '{' | '[' | '(' => {
                self.saw(c);
                self.stack.push((Open::Bracket(c), self.line));
                self.skip(1);
            }
            '}' | ']' | ')' => self.close(c),
            _ if c.is_alphanumeric() || c == '_' || c == '$' => self.word(),
            _ => {
                self.saw(c);
                self.skip(1);
            }
        }
    }

    /// Not in `url(https://…)`, though SCSS has such comments.
    fn slashes_comment(&self) -> bool {
        match self.lex {
            Lex::Python | Lex::Yaml => false,
            Lex::Css => self.at == 0 || self.text[self.at - 1].is_whitespace(),
            _ => true,
        }
    }

    fn skip_line(&mut self) {
        while self.peek(0).is_some_and(|c| c != '\n') {
            self.at += 1;
        }
    }

    fn word(&mut self) {
        let mut word = String::new();
        while let Some(c) = self.peek(0).filter(|c| c.is_alphanumeric() || *c == '_' || *c == '$') {
            word.push(c);
            self.at += 1;
        }
        // Rust's raw strings: `r"…"`, `br#"…"#`.
        if self.lex == Lex::Rust && matches!(word.as_str(), "r" | "br" | "cr") {
            let hashes = self.text[self.at..].iter().take_while(|c| **c == '#').count();
            if self.peek(hashes) == Some('"') {
                self.whole(|s| {
                    s.skip(hashes + 1);
                    s.skip_past(&format!("\"{}", "#".repeat(hashes)), false);
                });
                return;
            }
        }
        self.saw(word.chars().next_back().unwrap_or('_'));
        self.word = word;
    }

    /// From a quote to past its mate.
    fn string(&mut self, quote: char) {
        let on_line = self.end_on_line(quote);
        match self.lex {
            Lex::Python => {
                let triple = quote.to_string().repeat(3);
                if self.is_next(&triple) {
                    // The line it begins on is code, whatever lines it takes.
                    self.mark(quote);
                    return self.whole(|s| {
                        s.skip(3);
                        s.skip_past(&triple, true);
                    });
                }
            }
            Lex::Rust if quote == '\'' => {
                // `'x'` and `'\n'`; else a lifetime.
                let length = match (self.peek(1), self.peek(2), self.peek(3)) {
                    (Some('\\'), _, _) => on_line,
                    (Some(c), Some('\''), _) if c != '\'' => Some(3),
                    _ => None,
                };
                return self.skip(length.unwrap_or(1));
            }
            Lex::Rust => {
                return self.whole(|s| {
                    s.skip(1);
                    s.skip_past("\"", true);
                });
            }
            _ => {}
        }
        // Without a mate on the line it is an apostrophe, or not finished yet.
        self.skip(on_line.unwrap_or(1));
    }

    /// How long the regular expression that starts here is.
    fn regex(&self) -> Option<usize> {
        let (mut i, mut class) = (1, false);
        loop {
            match self.peek(i)? {
                '\n' => return None,
                '\\' => i += 1,
                '[' => class = true,
                ']' => class = false,
                '/' if !class => return Some(i + 1),
                _ => {}
            }
            i += 1;
        }
    }

    fn close(&mut self, c: char) {
        self.saw(c);
        let open = match c {
            '}' => '{',
            ']' => '[',
            _ => '(',
        };
        // A `}` also closes over brackets that have no mate.
        let over = |(open, _): &&(Open, usize)| c == '}' && matches!(open, Open::Bracket('(' | '['));
        let depth = self.stack.iter().rev().take_while(over).count();
        let found = self.stack.len().checked_sub(depth + 1).map(|i| self.stack[i]);
        match found {
            Some((Open::Bracket(b), _)) if b == open => {}
            Some((Open::Interpolation, _)) if c == '}' => self.mode = Mode::Template,
            Some((Open::Expression(mode), _)) if c == '}' => self.mode = mode,
            _ => {
                // They have no mate before this `}` either, so they aren't looked at again.
                self.stack.truncate(self.stack.len() - depth);
                return self.skip(1);
            }
        }
        self.stack.truncate(self.stack.len() - depth - 1);
        self.fold(found.map_or(self.line, |(_, line)| line));
        self.mark(c);
        self.skip(1);
    }

    fn template(&mut self) {
        match self.peek(0) {
            Some('\\') => self.skip(2),
            Some('`') => {
                self.mode = Mode::Code;
                self.saw('"');
                self.skip(1);
            }
            Some('$') if self.peek(1) == Some('{') => {
                self.stack.push((Open::Interpolation, self.line));
                self.mode = Mode::Code;
                self.saw('{');
                self.skip(2);
            }
            _ => self.skip(1),
        }
    }

    /// `<div`, `<>` and `<A.B`, but not the type parameters `<T,>` and `<T extends`.
    fn tag_begins(&self) -> bool {
        let name = |c: &char| c.is_alphanumeric() || "_$.-:".contains(*c);
        let rest = &self.text[self.at + 1..];
        let length = rest.iter().take_while(|c| name(c)).count();
        let space = rest[length..].iter().take_while(|c| c.is_whitespace()).count();
        let after: String = rest[length + space..].iter().take(8).collect();
        let first = rest.first().copied().unwrap_or(' ');
        first == '>' || ((first.is_alphabetic() || first == '_') && !after.starts_with(',') && !(space > 0 && after == "extends "))
    }

    fn open_tag(&mut self) {
        self.stack.push((Open::Tag, self.line));
        self.mode = Mode::Tag;
        self.skip(1);
    }

    /// Back to where the tag or element that ended stands.
    fn leave(&mut self) {
        self.mode = match self.stack.last() {
            Some((Open::Element, _)) => Mode::Text,
            _ => Mode::Code,
        };
        self.saw(')');
    }

    fn tag(&mut self) {
        match self.peek(0) {
            Some('{') => self.expression(),
            Some(quote @ ('"' | '\'')) => {
                self.skip(1);
                self.skip_past(&quote.to_string(), false);
            }
            Some('/') if self.peek(1) == Some('>') => {
                if let Some((_, line)) = self.stack.pop() {
                    self.fold(line);
                }
                self.skip(2);
                self.leave();
            }
            // The types of a component: `<List<Row>`.
            Some('<') => match self.end_on_line('>') {
                Some(length) => self.skip(length),
                None => self.skip(1),
            },
            Some('>') => {
                if let Some((_, line)) = self.stack.pop() {
                    self.fold(line);
                }
                self.stack.push((Open::Element, self.line));
                self.mode = Mode::Text;
                self.skip(1);
            }
            _ => self.skip(1),
        }
    }

    fn expression(&mut self) {
        self.stack.push((Open::Expression(self.mode), self.line));
        self.mode = Mode::Code;
        self.saw('{');
        self.skip(1);
    }

    fn element_text(&mut self) {
        match self.peek(0) {
            Some('{') => self.expression(),
            Some('<') if self.peek(1) == Some('/') => {
                if let Some((_, line)) = self.stack.pop() {
                    self.fold(line);
                }
                self.skip_past(">", false);
                self.leave();
            }
            Some('<') => self.open_tag(),
            _ => self.skip(1),
        }
    }

    /// Python: a line that ends with `:` folds the lines under it that are indented further.
    fn blocks(&mut self, first: usize) {
        let lines: Vec<&[char]> = self.text.split(|c| *c == '\n').collect();
        let indent = |line: usize| lines[line].iter().take_while(|c| c.is_whitespace()).map(|c| if *c == '\t' { 8 } else { 1 }).sum::<usize>();
        // The blocks that are open, each with its line, its indent and its last line.
        let mut open: Vec<(usize, usize, usize)> = Vec::new();
        for (line, row) in self.rows.iter().enumerate() {
            if row.code || row.inside {
                if !row.inside {
                    let depth = indent(line);
                    while let Some((start, _, end)) = open.pop_if(|(_, indent, _)| *indent >= depth) {
                        if end > start {
                            self.out.push(Span { start: first + start, end: first + end + 1 });
                        }
                    }
                }
                for block in &mut open {
                    block.2 = line;
                }
            }
            if row.last == Some(':') {
                let begins = (0..=line).rev().find(|l| !self.rows[*l].inside).unwrap_or(line);
                open.push((line, indent(begins), line));
            }
        }
        self.out.extend(open.iter().filter(|(start, _, end)| end > start).map(|(start, _, end)| Span { start: first + start, end: first + end + 1 }));
    }
}
