//! The document view's word count and read time (`components/editor/outline/document-stats.ts`):
//! prose words at 200 words per minute, at least one minute. Front matter and fenced code
//! blocks do not count. The counting rules are React's: the body after the leading front
//! matter block, fenced blocks removed, Markdown punctuation turned into spaces, then runs of
//! letters and digits (with `'`, `’`, `.` and `-` inside a word).

/// The reading speed the label assumes (`WORDS_PER_MINUTE`).
pub const WORDS_PER_MINUTE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    pub words: usize,
    pub minutes: usize,
}

/// [`document_stats`]'s label: `1 word · 1 min read`, thousands grouped with commas.
#[must_use]
pub fn format(stats: Stats) -> String {
    let word = if stats.words == 1 { "word" } else { "words" };
    format!("{} {word} · {} min read", grouped(stats.words), stats.minutes)
}

/// Word count and read time for `markdown`.
#[must_use]
pub fn document_stats(markdown: &str) -> Stats {
    let body = body(markdown);
    let text = strip_markdown_punctuation(&strip_fences(&body));
    let words = count_words(&text);
    Stats { words, minutes: words.div_ceil(WORDS_PER_MINUTE).max(1) }
}

/// The document after its leading `---` … `---` block, when that block reads as a YAML map,
/// as `splitFrontmatter` returns it. A block that no closing fence follows, or whose text is a
/// scalar, a list or invalid YAML, is not front matter: React parses it and keeps the whole
/// text as the body.
fn body(markdown: &str) -> String {
    let source = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let Some(after_open) = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n")) else {
        return markdown.to_owned();
    };
    if let Some(rest) = after_open.strip_prefix("---\n").or_else(|| after_open.strip_prefix("---\r\n")) {
        return rest.to_owned();
    }
    if after_open == "---" {
        return String::new();
    }
    // The closing fence starts a line: `\n---\n`, `\r\n---\r\n`, or the fence ending the text.
    let mut at = 0;
    while let Some(found) = after_open[at..].find("\n---") {
        let close = at + found + 1;
        let tail = &after_open[close + 3..];
        let rest = if tail.is_empty() {
            Some(String::new())
        } else if let Some(rest) = tail.strip_prefix("\r\n") {
            Some(rest.to_owned())
        } else if let Some(rest) = tail.strip_prefix('\n') {
            Some(rest.to_owned())
        } else {
            // `---\r` at the end is no fence: JavaScript's `$` does not match before a `\r`,
            // so React's `(?:\r?\n|$)` needs the newline or the exact end.
            None
        };
        if let Some(rest) = rest {
            return if reads_as_yaml_map(&after_open[..close]) { rest } else { markdown.to_owned() };
        }
        at = close + 3;
    }
    markdown.to_owned()
}

/// Whether `yaml` reads as a YAML map: every top-level line is `key:` (a value may follow on
/// later lines, and a key with no value may hold an unindented `- ` list), no top-level list or
/// scalar starts it, and its flow brackets close outside quotes. React's `parse` returns an
/// object for a map, an array for a list and a scalar for the rest; only the map makes the block
/// front matter. A tiny check, not a YAML parser: it rejects the shapes that matter here (a
/// scalar, a list, prose, an unclosed `[` or `{`), and a block that is only comments parses as
/// null, which React also treats as front matter.
fn reads_as_yaml_map(yaml: &str) -> bool {
    let mut keys = 0;
    let mut comments = 0;
    let mut flow = 0i32;
    // The last top-level key ended with no value, so a block sequence may follow at the same
    // indent (`tags:` then `- a`): one of its items is its value, not a list of the document.
    let mut sequence = false;
    for line in yaml.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            comments += 1;
            continue;
        }
        if line.len() != trimmed.len() {
            // A nested value or sequence under the key above.
            if keys == 0 {
                return false;
            }
            // A top-level item after a nested block is a parse error.
            sequence = false;
        } else if trimmed.starts_with("- ") || trimmed == "-" {
            // A list item, under the key above (`tags:` then `- a`) or as the document itself.
            if !sequence {
                return false;
            }
        } else if trimmed.starts_with('{') {
            // A flow mapping (`{a: 1}`) is an object too.
            keys += 1;
            sequence = false;
        } else if let Some((key, value)) = trimmed.split_once(':') {
            let key = key.trim();
            // YAML's block mapping needs a space (or an empty value) after the colon; without
            // one the line is a plain scalar like `key:value`.
            if key.is_empty()
                || key.contains(['[', ']', '{', '}', ','])
                || !(value.is_empty() || value.starts_with([' ', '\t']))
            {
                return false;
            }
            keys += 1;
            sequence = value.trim().is_empty();
        } else {
            return false;
        }
        flow = flow_depth(trimmed, flow);
        if flow < 0 {
            return false;
        }
    }
    (keys > 0 || comments > 0) && flow == 0
}

/// `flow` after `line`'s `[`, `{`, `]` and `}`, leaving out those inside a quoted value: a
/// quote closes nothing (`title: "a ] b"` is a map with a value).
fn flow_depth(line: &str, mut flow: i32) -> i32 {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in line.chars() {
        if let Some(open) = quote {
            if open == '"' && c == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if c == open && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '[' | '{' => flow += 1,
            ']' | '}' => flow -= 1,
            _ => {}
        }
    }
    flow
}

/// `body` without its fenced code blocks, a fence opening at up to three spaces of indent and
/// closing on the same character run (or the text's end). Mirrors `FENCED_BLOCK`.
fn strip_fences(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < lines.len() {
        let content = line_text(lines[i]);
        let Some(open) = lines[i].ends_with('\n').then(|| fence_open(content)).flatten() else {
            out.push_str(lines[i]);
            i += 1;
            continue;
        };
        let mut end = lines.len();
        for (j, line) in lines.iter().enumerate().skip(i + 1) {
            if fence_closes(line_text(line), open) {
                end = j + 1;
                break;
            }
        }
        i = end;
    }
    out
}

/// The line without its `\n` or `\r\n`: JavaScript's `$` matches before the `\r` too.
fn line_text(line: &str) -> &str {
    line.strip_suffix('\n').map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
}

/// A fence opener's character and run length, after up to three spaces.
fn fence_open(line: &str) -> Option<(char, usize)> {
    let rest = fence_line(line);
    let ch = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let run = rest.chars().take_while(|c| *c == ch).count();
    (run >= 3).then_some((ch, run))
}

/// Whether `line` closes the fence `open`: the same character run, then only backticks and
/// tildes, then only spaces and tabs (`\1[`~]*[ \t]*$`). A space before a stray `~` keeps the
/// fence open, as React's regex does.
fn fence_closes(line: &str, (ch, run): (char, usize)) -> bool {
    let rest = fence_line(line);
    let mut chars = rest.chars();
    if !(0..run).all(|_| chars.next() == Some(ch)) {
        return false;
    }
    let mut tail = chars.peekable();
    while tail.peek().is_some_and(|c| matches!(c, '`' | '~')) {
        tail.next();
    }
    tail.all(|c| matches!(c, ' ' | '\t'))
}

/// `line` after up to three spaces of fence indent.
fn fence_line(line: &str) -> &str {
    line.strip_prefix("   ").or_else(|| line.strip_prefix("  ")).or_else(|| line.strip_prefix(' ')).unwrap_or(line)
}

/// `text` with `MARKDOWN_PUNCTUATION`'s runs turned into one space each.
fn strip_markdown_punctuation(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = false;
    for c in text.chars() {
        if matches!(c, '#' | '>' | '*' | '_' | '`' | '~' | '|' | '[' | ']' | '(' | ')' | '!' | '-') {
            if !run {
                out.push(' ');
                run = true;
            }
        } else {
            out.push(c);
            run = false;
        }
    }
    out
}

/// `WORD`'s matches: a letter or number by Unicode general category, then letters, numbers,
/// `'`, `’`, `.` and `-`. `char::is_alphanumeric` also takes Other_Alphabetic marks, which
/// React's `\p{L}\p{N}` does not, so scripts that write vowels as combining marks count a word
/// per letter run here as they do in React.
fn count_words(text: &str) -> usize {
    let mut words = 0;
    let mut in_word = false;
    for c in text.chars() {
        if in_word {
            in_word = is_letter_or_number(c) || matches!(c, '\'' | '’' | '.' | '-');
        } else if is_letter_or_number(c) {
            words += 1;
            in_word = true;
        }
    }
    words
}

/// `\p{L}` or `\p{N}`: the Unicode general categories React's `WORD` matches.
fn is_letter_or_number(c: char) -> bool {
    use unicode_general_category::{GeneralCategory as Gc, get_general_category};
    matches!(
        get_general_category(c),
        Gc::UppercaseLetter
            | Gc::LowercaseLetter
            | Gc::TitlecaseLetter
            | Gc::ModifierLetter
            | Gc::OtherLetter
            | Gc::DecimalNumber
            | Gc::LetterNumber
            | Gc::OtherNumber
    )
}

/// `n.toLocaleString('en-US')`: groups of three with commas.
pub(crate) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stats_props_tests.rs"]
mod props_tests;
