//! File paths in agent prose open in the editor (`chat-markdown-file-links.ts` with
//! `findFilePathMatches` from `lib/file-path-links.ts`). A bare path in the text becomes a
//! Markdown link to `termul-file:<path>`, and a link whose target is a local path opens the
//! file rather than a browser. Inline code, fenced code, link targets and URLs keep their text.

/// The scheme the rewrite gives a bare path's link.
pub const FILE_SCHEME: &str = "termul-file:";

/// What a link in agent prose opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A file, as written (relative paths resolve against the chat's folder), with any
    /// `:line` suffix the text carried.
    File(String),
    /// A web or mail address.
    Url(String),
    /// A `#fragment` inside the message.
    Fragment(String),
}

/// `localLinkPath`, reduced: a `termul-file:` link, a `file:` URL, or a target with no URI
/// scheme names a file; `#x` is a fragment; anything else is a URL.
pub fn classify(url: &str) -> LinkTarget {
    let url = url.trim();
    if let Some(inner) = url.strip_prefix(crate::markdown::EXPLICIT_SCHEME) {
        return LinkTarget::Url(inner.to_owned());
    }
    if let Some(path) = url.strip_prefix(FILE_SCHEME) {
        return LinkTarget::File(percent_decode(path));
    }
    if let Some(fragment) = url.strip_prefix('#') {
        return LinkTarget::Fragment(fragment.to_owned());
    }
    if let Some(rest) = url.strip_prefix("file://").or_else(|| url.strip_prefix("file:")) {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        return LinkTarget::File(percent_decode(rest));
    }
    let drive = url.len() > 2 && url.as_bytes()[0].is_ascii_alphabetic() && url.as_bytes()[1] == b':';
    if !drive && has_scheme(url) {
        return LinkTarget::Url(url.to_owned());
    }
    let (path, fragment) = url.split_once('#').unwrap_or((url, ""));
    let path = percent_decode(path.split('?').next().unwrap_or(path));
    let line = fragment
        .strip_prefix(['L', 'l'])
        .map(|f| f.chars().take_while(char::is_ascii_digit).collect::<String>())
        .filter(|n| !n.is_empty());
    LinkTarget::File(match line {
        Some(n) => format!("{path}:{n}"),
        None => path,
    })
}

fn has_scheme(url: &str) -> bool {
    let Some(colon) = url.find(':') else {
        return false;
    };
    let scheme = &url[..colon];
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        // `App.tsx:12` is a path with a line, not a scheme.
        && !url[colon + 1..].chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// The characters a path segment may not hold (`[^\s\\/:*?"<>|`]`, the separators aside).
fn path_char(c: char) -> bool {
    !c.is_whitespace() && !"*?\"<>|`".contains(c)
}

const WRAPPERS: [(char, char); 5] = [('`', '`'), ('"', '"'), ('\'', '\''), ('(', ')'), ('[', ']')];

/// `unwrapPath`: the part of `s` that is left without the punctuation at its end and without the
/// quotes and brackets around it or around more than it. `(app)/page.tsx` keeps its brackets.
/// One pass from each side: a reply can hold a very long run of brackets.
fn unwrap(s: &str) -> std::ops::Range<usize> {
    let bytes = s.as_bytes();
    // All wrappers are one byte, and no other character holds such a byte.
    let mut opens = WRAPPERS.map(|(open, _)| s.matches(open).count());
    let mut closes = WRAPPERS.map(|(_, close)| s.matches(close).count());
    let is_quote = |of: usize| WRAPPERS[of].0 == WRAPPERS[of].1;
    let ends = bracket_ends(bytes);
    let (mut start, mut end) = (0, bytes.len());
    while start < end {
        let last = bytes[end - 1];
        if b".,;!?".contains(&last) {
            end -= 1;
            continue;
        }
        if let Some(of) = WRAPPERS.iter().position(|w| w.1 as u8 == last) {
            // A quote at both ends is a pair, whatever apostrophes the path has.
            let unpaired = if is_quote(of) { bytes[start] != last && closes[of] % 2 == 1 } else { closes[of] > opens[of] };
            if unpaired {
                end -= 1;
                closes[of] -= 1;
                continue;
            }
        }
        let Some(of) = WRAPPERS.iter().position(|w| w.0 as u8 == bytes[start]) else { break };
        let closed = if is_quote(of) { last == bytes[start] && end - start > 1 } else { ends[start] == end - 1 };
        let unclosed = if is_quote(of) { closes[of] % 2 == 1 } else { ends[start] >= end };
        if !closed && !unclosed {
            break;
        }
        start += 1;
        opens[of] -= 1;
        if is_quote(of) {
            closes[of] -= 1;
        }
        if closed {
            end -= 1;
            closes[of] -= 1;
        }
    }
    start..end
}

/// Where each `(` and `[` closes, by its place; the text's length for one that never does.
fn bracket_ends(bytes: &[u8]) -> Vec<usize> {
    let mut ends = vec![bytes.len(); bytes.len()];
    for (open, close) in [(b'(', b')'), (b'[', b']')] {
        let mut waiting = Vec::new();
        for (at, &byte) in bytes.iter().enumerate() {
            if byte == open {
                waiting.push(at);
            } else if byte == close && let Some(opened) = waiting.pop() {
                ends[opened] = at;
            }
        }
    }
    ends
}

/// `hasPathEvidence`: a path prefix, a line suffix, a lettered extension, a dot directory, or
/// three segments with a letter.
fn has_path_evidence(text: &str) -> bool {
    let normalized = text.replace('\\', "/");
    let n = normalized.as_str();
    let prefixed = n.starts_with("./")
        || n.starts_with("../")
        || n.starts_with("~/")
        || n.starts_with('/')
        || (n.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && n.as_bytes().get(1..3) == Some(b":/"));
    if prefixed {
        return true;
    }
    let (bare, line) = split_line_suffix(n);
    if line {
        return true;
    }
    let segments: Vec<&str> = bare.split('/').filter(|s| !s.is_empty()).collect();
    let last = segments.last().copied().unwrap_or("");
    if let Some(dot) = last.rfind('.')
        && last[dot + 1..].chars().any(char::is_alphabetic)
    {
        return true;
    }
    let first = segments.first().copied().unwrap_or("");
    if first.starts_with('.') && first[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        return true;
    }
    segments.len() >= 3 && segments.iter().any(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
}

/// The text without a `:line[:col]` suffix, and whether it had one.
fn split_line_suffix(text: &str) -> (&str, bool) {
    let mut end = text.len();
    for _ in 0..2 {
        let digits = text[..end].bytes().rev().take_while(u8::is_ascii_digit).count();
        if digits == 0 || end - digits == 0 || text.as_bytes()[end - digits - 1] != b':' {
            break;
        }
        end -= digits + 1;
    }
    (&text[..end], end != text.len())
}

/// The file paths in one run of plain text, as byte ranges.
pub fn find_paths(text: &str) -> Vec<std::ops::Range<usize>> {
    if !text.contains(['/', '\\']) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let Some(start) = rest.find(path_char) else { break };
        let start = i + start;
        let len = text[start..].find(|c: char| !path_char(c)).unwrap_or(text.len() - start);
        let run = &text[start..start + len];
        i = start + len;
        // A URL's host and path are not a file.
        if run.contains("://") {
            continue;
        }
        // A colon that ends a candidate (not a drive's, not a line suffix) does not end the
        // run: `error:src/main.rs:12:4` goes on after it, as React's pattern never spans a
        // `:`. The run's end and its URL check above are found once; its parts are walked by
        // offset, so a long `a:b:c:…` run is scanned once.
        let mut at = 0;
        while at < run.len() {
            let part = &run[at..];
            let cut = cut_at_colon(part);
            push_candidate(&mut out, start + at, cut);
            if cut.len() == part.len() {
                break;
            }
            // The cut ends on ASCII, so it is a char boundary; only a colon there is skipped.
            at += cut.len() + usize::from(part.as_bytes()[cut.len()] == b':');
        }
    }
    out
}

/// `cand`, starting at byte `from` of the text, as a path when it is one, without what stands
/// around it.
fn push_candidate(out: &mut Vec<std::ops::Range<usize>>, from: usize, cand: &str) {
    if !cand.contains(['/', '\\']) {
        return;
    }
    let bare = unwrap(cand);
    let (from, cand) = (from + bare.start, &cand[bare]);
    // React's pattern needs a segment on each side of a separator: a lone `/` (the one in
    // "Page / board") or `~/` is prose, not a path.
    let segments = cand.split(['/', '\\']).filter(|s| !s.is_empty()).count();
    if segments >= 2 && has_path_evidence(cand) {
        out.push(from..from + cand.len());
    }
}

/// A run cut at its first `:`, or before the drive letter there, unless that colon is of a
/// drive at its start or starts a line suffix.
fn cut_at_colon(run: &str) -> &str {
    let mut end = 0;
    let bytes = run.as_bytes();
    while end < bytes.len() {
        if bytes[end] == b':' {
            let letter = end > 0 && bytes[end - 1].is_ascii_alphabetic();
            if letter && matches!(bytes.get(end + 1), Some(b'/' | b'\\')) {
                if end == 1 {
                    end += 1;
                    continue;
                }
                // `(C:/a.rs)`, `at=C:/a.rs`: the path starts at the drive's letter.
                if run[..end - 1].ends_with(|c: char| !c.is_alphanumeric()) {
                    end -= 1;
                    break;
                }
            }
            // A line follows a path, not a word: `fixed:2024/a.md`.
            if !bytes[..end].iter().any(|b| matches!(b, b'/' | b'\\')) {
                break;
            }
            let digits = bytes[end + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
            if digits == 0 {
                break;
            }
            end += 1 + digits;
            if bytes.get(end) == Some(&b':') {
                let col = bytes[end + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
                if col > 0 {
                    end += 1 + col;
                }
            }
            break;
        }
        end += 1;
    }
    &run[..end]
}

/// Escapes what Markdown would read as markup inside a link's text.
fn escape_label(path: &str, out: &mut String) {
    for c in path.chars() {
        if "\\`*_[]<>!#".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
}

fn push_target(path: &str, out: &mut String) {
    out.push_str(FILE_SCHEME);
    for c in path.chars() {
        match c {
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '%' => out.push_str("%25"),
            '\\' => out.push_str("%5C"),
            ' ' => out.push_str("%20"),
            c => out.push(c),
        }
    }
}

/// The reply with every bare file path in its prose written as a `termul-file:` link. Code
/// (fenced or inline), links, images and `<…>` spans keep their text.
pub fn link_file_paths(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    let mut fence: Option<(u8, usize)> = None;
    for line in src.split_inclusive('\n') {
        let trimmed = line.trim_start_matches(' ');
        let marker = super::fences::fence_marker(trimmed);
        let indent = line.len() - trimmed.len();
        match (fence, marker) {
            (Some((ch, n)), Some((mch, m))) if indent <= 3 && ch == mch && m >= n && trimmed[m..].trim().is_empty() => {
                fence = None;
                out.push_str(line);
            }
            (Some(_), _) => out.push_str(line),
            (None, Some(open)) if indent <= 3 => {
                fence = Some(open);
                out.push_str(line);
            }
            (None, _) => link_line(line, &mut out),
        }
    }
    out
}

/// One line outside a fence: plain stretches get their paths linked.
fn link_line(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let mut plain = 0;
    let mut i = 0;
    while i < bytes.len() {
        let skip = match bytes[i] {
            // The escape covers the whole next character, which may be wider than a byte.
            b'\\' => Some(line[i + 1..].chars().next().map_or(bytes.len(), |c| i + 1 + c.len_utf8())),
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                let ticks = &line[i..i + n];
                Some(line[i + n..].find(ticks).map_or(i + n, |close| i + n + close + n))
            }
            b'<' => Some(line[i..].find('>').map_or(i + 1, |close| i + close + 1)),
            b'[' | b'!' => link_end(line, i),
            _ => None,
        };
        match skip {
            Some(end) => {
                link_plain(&line[plain..i], out);
                out.push_str(&line[i..end]);
                i = end;
                plain = end;
            }
            None => i += 1,
        }
    }
    link_plain(&line[plain..], out);
}

/// The end of a `[text](target)` or `![alt](src)` that starts at `i`, if one does.
fn link_end(line: &str, i: usize) -> Option<usize> {
    let open = if line[i..].starts_with("![") { i + 1 } else if line[i..].starts_with('[') { i } else { return None };
    let close = open + line[open..].find("](")?;
    let target = close + 2;
    Some(target + line[target..].find(')')? + 1)
}

fn link_plain(text: &str, out: &mut String) {
    let mut at = 0;
    for range in find_paths(text) {
        out.push_str(&text[at..range.start]);
        let path = &text[range.clone()];
        out.push('[');
        escape_label(path, out);
        out.push_str("](");
        push_target(path, out);
        out.push(')');
        at = range.end;
    }
    out.push_str(&text[at..]);
}
