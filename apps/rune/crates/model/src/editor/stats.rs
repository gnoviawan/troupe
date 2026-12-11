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

/// The document after its leading `---` … `---` block, as `splitFrontmatter` returns it. A
/// block that no closing fence follows is not front matter. React additionally keeps the
/// whole text when the YAML between the fences does not parse; this reads the fences only.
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
    // The closing fence starts a line: `\n---\n`, `\r\n---\r\n`, or `\n---` at the end.
    let mut at = 0;
    while let Some(found) = after_open[at..].find("\n---") {
        let close = at + found + 1;
        let tail = &after_open[close + 3..];
        if tail.is_empty() {
            return String::new();
        }
        if let Some(rest) = tail.strip_prefix('\n') {
            return rest.to_owned();
        }
        if let Some(rest) = tail.strip_prefix("\r\n") {
            return rest.to_owned();
        }
        at = close + 3;
    }
    markdown.to_owned()
}

/// `body` without its fenced code blocks, a fence opening at up to three spaces of indent and
/// closing on the same character run (or the text's end). Mirrors `FENCED_BLOCK`.
fn strip_fences(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < lines.len() {
        let content = lines[i].strip_suffix('\n').unwrap_or(lines[i]);
        let Some(open) = lines[i].ends_with('\n').then(|| fence_open(content)).flatten() else {
            out.push_str(lines[i]);
            i += 1;
            continue;
        };
        let mut end = lines.len();
        for (j, line) in lines.iter().enumerate().skip(i + 1) {
            let content = line.strip_suffix('\n').unwrap_or(line);
            if fence_closes(content, open) {
                end = j + 1;
                break;
            }
        }
        i = end;
    }
    out
}

/// A fence opener's character and run length, after up to three spaces.
fn fence_open(line: &str) -> Option<(char, usize)> {
    let rest = line.strip_prefix("   ").or_else(|| line.strip_prefix("  ")).or_else(|| line.strip_prefix(' ')).unwrap_or(line);
    let ch = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let run = rest.chars().take_while(|c| *c == ch).count();
    (run >= 3).then_some((ch, run))
}

/// Whether `line` closes the fence `open`: the same character at least as many times, then
/// only backticks, tildes, spaces and tabs.
fn fence_closes(line: &str, (ch, run): (char, usize)) -> bool {
    let rest = line.strip_prefix("   ").or_else(|| line.strip_prefix("  ")).or_else(|| line.strip_prefix(' ')).unwrap_or(line);
    let count = rest.chars().take_while(|c| *c == ch).count();
    count >= run && rest[count..].chars().all(|c| matches!(c, '`' | '~' | ' ' | '\t'))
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

/// `WORD`'s matches: a letter or digit, then letters, digits, `'`, `’`, `.` and `-`.
fn count_words(text: &str) -> usize {
    let mut words = 0;
    let mut in_word = false;
    for c in text.chars() {
        if in_word {
            in_word = c.is_alphanumeric() || matches!(c, '\'' | '’' | '.' | '-');
        } else if c.is_alphanumeric() {
            words += 1;
            in_word = true;
        }
    }
    words
}

/// `n.toLocaleString('en-US')`: groups of three with commas.
fn grouped(n: usize) -> String {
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
