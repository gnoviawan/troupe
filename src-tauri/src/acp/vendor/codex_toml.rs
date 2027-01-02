//! The keys a TOML document defines, as far as finding the names under one
//! table needs. Values are skipped.

const MAX_DEPTH: usize = 32;

/// The names directly under the top-level table `table`.
pub(super) fn names_in(document: &str, table: &str) -> Vec<String> {
    let mut scan = Scan {
        rest: document.trim_start_matches('\u{feff}'),
        paths: Vec::new(),
    };
    scan.document();
    let mut names: Vec<String> = scan
        .paths
        .into_iter()
        .filter(|path| path.len() > 1 && path[0] == table)
        .map(|mut path| path.swap_remove(1))
        .collect();
    names.sort();
    names.dedup();
    names
}

struct Scan<'a> {
    rest: &'a str,
    paths: Vec<Vec<String>>,
}

impl<'a> Scan<'a> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }

    fn eat(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn take_while(&mut self, keep: impl Fn(char) -> bool) -> &'a str {
        let end = self.rest.find(|c| !keep(c)).unwrap_or(self.rest.len());
        let (taken, rest) = self.rest.split_at(end);
        self.rest = rest;
        taken
    }

    fn blank(&mut self) {
        self.take_while(|c| c == ' ' || c == '\t');
    }

    fn line_end(&mut self) {
        self.take_while(|c| c != '\n');
        self.bump();
    }

    /// Skip blanks, line breaks and comments.
    fn gap(&mut self) {
        loop {
            self.take_while(char::is_whitespace);
            if self.peek() != Some('#') {
                return;
            }
            self.line_end();
        }
    }

    fn document(&mut self) {
        let mut table = Vec::new();
        loop {
            self.gap();
            let Some(c) = self.peek() else {
                return;
            };
            if c == '[' {
                self.take_while(|c| c == '[');
                table = self.key().unwrap_or_default();
                self.paths.push(table.clone());
            } else {
                self.entry(&table, 0);
            }
            self.line_end();
        }
    }

    fn entry(&mut self, table: &[String], depth: usize) -> Option<()> {
        let mut path = table.to_vec();
        path.extend(self.key()?);
        self.blank();
        if !self.eat("=") {
            return None;
        }
        self.blank();
        self.paths.push(path.clone());
        self.value(&path, depth);
        Some(())
    }

    fn key(&mut self) -> Option<Vec<String>> {
        let mut path = Vec::new();
        loop {
            self.blank();
            let part = match self.peek()? {
                '"' | '\'' => self.string(),
                _ => self
                    .take_while(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    .to_string(),
            };
            if part.is_empty() {
                return None;
            }
            path.push(part);
            self.blank();
            if !self.eat(".") {
                return Some(path);
            }
        }
    }

    fn string(&mut self) -> String {
        for quote in ["\"\"\"", "'''"] {
            if self.eat(quote) {
                let start = self.rest;
                while !self.rest.is_empty() {
                    if quote.starts_with('"') && self.eat("\\") {
                        self.bump();
                    } else if self.eat(quote) {
                        let body = &start[..start.len() - self.rest.len() - 3];
                        // Up to two quotes of the body may stand before the end.
                        for _ in 0..2 {
                            self.eat(&quote[..1]);
                        }
                        return body.to_string();
                    } else {
                        self.bump();
                    }
                }
                return start.to_string();
            }
        }
        let quote = self.bump();
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if c == '\n' {
                break;
            }
            self.bump();
            if Some(c) == quote {
                break;
            }
            if c == '\\' && quote == Some('"') {
                if self.peek() != Some('\n') {
                    out.extend(self.bump());
                }
                continue;
            }
            out.push(c);
        }
        out
    }

    fn value(&mut self, path: &[String], depth: usize) {
        match self.peek() {
            Some('"' | '\'') => {
                self.string();
            }
            Some('[') if depth < MAX_DEPTH => {
                self.bump();
                loop {
                    self.gap();
                    match self.peek() {
                        None => return,
                        Some(']') => {
                            self.bump();
                            return;
                        }
                        Some(',') => {
                            self.bump();
                        }
                        Some(_) => {
                            let before = self.rest.len();
                            self.value(path, depth + 1);
                            if self.rest.len() == before {
                                self.bump();
                            }
                        }
                    }
                }
            }
            Some('{') if depth < MAX_DEPTH => {
                self.bump();
                loop {
                    self.gap();
                    match self.peek() {
                        None => return,
                        Some('}') => {
                            self.bump();
                            return;
                        }
                        Some(',') => {
                            self.bump();
                        }
                        Some(_) => {
                            if self.entry(path, depth + 1).is_none() {
                                return;
                            }
                        }
                    }
                }
            }
            _ => {
                self.take_while(|c| !matches!(c, ',' | ']' | '}' | '#' | '\n'));
            }
        }
    }
}
