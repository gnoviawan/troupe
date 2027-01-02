//! Link chips in agent prose (`chat-markdown-bare-links.ts` and `LinkChip.tsx`):
//! bare web URLs become Markdown links whose visible label is the preview title,
//! while explicit Markdown links keep their author's label and get no chip icon.
//!
//! rune-kit cannot tell the two link forms apart after parsing, so an explicit
//! link's destination is rewritten behind `termul-explicit:` here and unwrapped
//! in [`classify`](super::classify). That scheme is not `http(s)`, so rune-kit's
//! icon pass leaves the link alone.

use model::link_previews;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use rune::Pixels;

/// The hidden destination scheme of an explicit Markdown web link.
pub const EXPLICIT_SCHEME: &str = "termul-explicit:";

/// What one bare URL's chip draws.
#[derive(Clone, Debug)]
pub struct LinkChipView {
    pub label: String,
    pub icon: Option<Pixels>,
}

/// The source an image should resolve after explicit-link hiding. Reference-style
/// images share their definition with links, so the hidden scheme can reach an
/// image even though only links use it to stay chipless.
pub(super) fn image_source(src: &str) -> &str {
    src.strip_prefix(EXPLICIT_SCHEME).unwrap_or(src)
}

struct Replacement {
    start: usize,
    end: usize,
    text: String,
}

fn parser_options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS
}

/// `src` with bare web URLs rewritten as `[chip label](url)`. Markdown's own
/// parse decides what is prose: fences, indented code, inline code, explicit
/// links, reference labels and HTML keep their text byte for byte.
pub fn rewrite_chips(
    src: &str,
    resolve: bool,
    lookup: &mut dyn FnMut(&str, bool) -> Option<LinkChipView>,
) -> String {
    if !may_have_web_url(src) {
        return src.to_owned();
    }
    rewrite_all(src, resolve, lookup)
}

/// [`rewrite_chips`] for a text that may hold a web URL.
pub(super) fn rewrite_all(src: &str, resolve: bool, lookup: &mut dyn FnMut(&str, bool) -> Option<LinkChipView>) -> String {
    let mut replacements = Vec::new();
    parser_replacements(src, resolve, lookup, &mut replacements);
    apply_replacements(src, replacements)
}

/// Whether `src` can hold a web address at all: one begins with `http` or `www.`. In a link's
/// destination an entity can stand for a letter, and a tab between angle brackets is skipped.
fn may_have_web_url(src: &str) -> bool {
    let bytes = src.as_bytes();
    let ends = |at: usize, word: &[u8]| at >= word.len() && bytes[at - word.len()..at].eq_ignore_ascii_case(word);
    memchr::memchr3_iter(b'p', b'P', b'.', bytes).any(|at| if bytes[at] == b'.' { ends(at, b"www") } else { ends(at, b"htt") })
        || src.contains('&')
        || src.contains('\t') && src.contains('<')
}

/// Every bare web URL prose would chip. Streaming replies are complete lines
/// only because their caller passes `resolve = false` for the tail; this scan
/// is for settled text.
pub fn bare_urls(src: &str) -> Vec<String> {
    let mut urls = Vec::new();
    rewrite_chips(src, true, &mut |url, _| {
        urls.push(url.to_owned());
        None
    });
    urls
}

/// One parser-recognized reference definition's hidden destination, if its
/// source span yields the destination token. The parser's first pass decides
/// whether the definition and its suffix are valid.
fn reference_replacement(src: &str, span: std::ops::Range<usize>, dest: &str) -> Option<Replacement> {
    if !link_previews::is_http_url(dest) {
        return None;
    }
    let (start, end) = reference_destination_span(src, span)?;
    Some(Replacement {
        start,
        end,
        text: hidden_destination(dest),
    })
}

fn reference_destination_span(src: &str, span: std::ops::Range<usize>) -> Option<(usize, usize)> {
    let mut i = span.start;
    while i < span.end && src.as_bytes().get(i) == Some(&b' ') {
        i += 1;
    }
    if i >= span.end || !src[i..].starts_with('[') {
        return None;
    }
    let close = close_reference_label(src, i, span.end)?;
    if close + 1 >= span.end || !src[close + 1..].starts_with(':') {
        return None;
    }
    i = close + 2;
    while i < span.end {
        let c = src[i..].chars().next()?;
        if c.is_whitespace() {
            i += c.len_utf8();
        } else if c == '>' {
            i += 1;
            if src.as_bytes().get(i) == Some(&b' ') {
                i += 1;
            }
        } else {
            break;
        }
    }
    if i >= span.end {
        return None;
    }
    if src[i..].starts_with('<') {
        let mut at = i + 1;
        while at < span.end {
            let c = src[at..].chars().next()?;
            if c == '\\' {
                at += c.len_utf8();
                if at < span.end {
                    at += src[at..].chars().next()?.len_utf8();
                }
                continue;
            }
            if c == '>' {
                return Some((i, at + 1));
            }
            at += c.len_utf8();
        }
        return None;
    }
    let mut end = i;
    while end < span.end {
        let c = src[end..].chars().next()?;
        if c.is_whitespace() || c.is_control() {
            break;
        }
        end += c.len_utf8();
    }
    (end > i).then_some((i, end))
}

/// Chip and explicit-link replacements, using pulldown's source offsets. Bare
/// GFM autolinks are not a pulldown link event (rune-kit implements that GFM
/// extension itself), so ordinary text events get the same small GFM scanner.
fn parser_replacements(
    src: &str,
    resolve: bool,
    lookup: &mut dyn FnMut(&str, bool) -> Option<LinkChipView>,
    replacements: &mut Vec<Replacement>,
) {
    let parser = Parser::new_ext(src, parser_options());
    let refs: Vec<_> = parser
        .reference_definitions()
        .iter()
        .map(|(_, def)| (def.span.clone(), def.dest.to_string()))
        .collect();
    for (span, dest) in refs {
        if let Some(replacement) = reference_replacement(src, span, &dest) {
            replacements.push(replacement);
        }
    }
    let mut linked = 0usize;
    let mut blocked = 0usize;
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                blocked += 1;
            }
            Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock) => {
                blocked = blocked.saturating_sub(1);
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            })
            | Event::Start(Tag::Image {
                link_type,
                dest_url,
                ..
            }) => {
                if linked == 0 {
                    if link_type == LinkType::Autolink {
                        if link_previews::is_http_url(&dest_url)
                            && let Some(text) = chip_markdown(&dest_url, resolve, lookup)
                        {
                            replacements.push(Replacement {
                                start: range.start,
                                end: range.end,
                                text,
                            });
                        }
                    } else {
                        let raw = &src[range.start..range.end];
                        if let Some((end, rewritten, valid)) = explicit_link(raw, 0, &dest_url)
                            && valid
                        {
                            replacements.push(Replacement {
                                start: range.start,
                                end: range.start + end,
                                text: rewritten,
                            });
                        }
                    }
                }
                linked += 1;
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                linked = linked.saturating_sub(1);
            }
            Event::Text(_) if linked == 0 && blocked == 0 => {
                for link in scan_gfm_links(src, range.start, range.end) {
                    if let Some(text) = chip_markdown(&link.dest, resolve, lookup) {
                        replacements.push(Replacement {
                            start: link.start,
                            end: link.end,
                            text,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

fn apply_replacements(src: &str, mut replacements: Vec<Replacement>) -> String {
    replacements.sort_by_key(|r| (r.start, r.end));
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for replacement in replacements {
        if replacement.start < at || replacement.end > src.len() {
            continue;
        }
        out.push_str(&src[at..replacement.start]);
        out.push_str(&replacement.text);
        at = replacement.end;
    }
    out.push_str(&src[at..]);
    out
}

struct BareLink {
    start: usize,
    end: usize,
    dest: String,
}

fn scan_gfm_links(text: &str, seg_start: usize, seg_end: usize) -> Vec<BareLink> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = seg_start;
    while i < seg_end {
        let rest = &text[i..seg_end];
        let (prefix_len, www) = if rest
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        {
            (8, false)
        } else if rest
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        {
            (7, false)
        } else if rest
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case("www."))
        {
            (4, true)
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let valid_prev = if www {
            i == 0
                || matches!(
                    bytes[i - 1],
                    b' ' | b'\t' | b'\n' | b'\r' | b'(' | b'*' | b'_' | b'[' | b']' | b'~'
                )
        } else {
            i == 0 || !bytes[i - 1].is_ascii_alphabetic()
        };
        if !valid_prev {
            i += prefix_len;
            continue;
        }
        let raw_len = rest
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
            .unwrap_or(rest.len());
        let mut end = i + raw_len;
        trim_gfm_autolink(text, i, prefix_len, &mut end);
        let matched = &text[i..end];
        if valid_autolink_domain(&matched[prefix_len..]) {
            let dest = if www {
                format!("http://{matched}")
            } else {
                matched.to_owned()
            };
            out.push(BareLink {
                start: i,
                end,
                dest,
            });
            i = end;
        } else {
            i += prefix_len;
        }
    }
    out
}

fn trim_gfm_autolink(text: &str, start: usize, prefix_len: usize, end: &mut usize) {
    loop {
        let slice = &text[start..*end];
        if slice.len() <= prefix_len {
            break;
        }
        let Some(last) = slice.chars().next_back() else {
            break;
        };
        if matches!(
            last,
            '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"'
        ) {
            *end -= last.len_utf8();
            continue;
        }
        if last == ')' {
            let body = &slice[prefix_len..];
            let opens = body.bytes().filter(|&b| b == b'(').count();
            let closes = body.bytes().filter(|&b| b == b')').count();
            if closes > opens {
                *end -= 1;
                continue;
            }
            break;
        }
        if last == ']' {
            let body = &slice[prefix_len..];
            let opens = body.bytes().filter(|&b| b == b'[').count();
            let closes = body.bytes().filter(|&b| b == b']').count();
            if closes > opens {
                *end -= 1;
                continue;
            }
            break;
        }
        if last == ';' {
            let before_semi = &slice[..slice.len() - 1];
            if let Some(amp) = before_semi.rfind('&') {
                let entity = &before_semi[amp + 1..];
                if !entity.is_empty()
                    && entity.bytes().all(|b| b.is_ascii_alphanumeric())
                    && amp >= prefix_len
                {
                    *end = start + amp;
                    continue;
                }
            }
            *end -= 1;
            continue;
        }
        break;
    }
}

fn valid_autolink_domain(after_prefix: &str) -> bool {
    let len = after_prefix
        .char_indices()
        .find(|(_, c)| {
            !matches!(c, '-' | '.' | '_')
                && (c.is_whitespace() || c.is_control() || c.is_ascii_punctuation())
        })
        .map_or(after_prefix.len(), |(i, _)| i);
    let domain = &after_prefix[..len];
    if domain.is_empty() {
        return false;
    }
    let segments: Vec<&str> = domain.split('.').collect();
    !segments
        .iter()
        .rev()
        .take(2)
        .any(|segment| segment.contains('_'))
}

fn chip_markdown(
    dest: &str,
    resolve: bool,
    lookup: &mut dyn FnMut(&str, bool) -> Option<LinkChipView>,
) -> Option<String> {
    let chip = lookup(dest, resolve)?;
    let mut out = String::new();
    out.push('[');
    out.push_str(&label_escape(&chip.label));
    out.push_str("](<");
    out.push_str(&destination_escape(dest));
    out.push_str(">)");
    Some(out)
}

fn hidden_destination(dest: &str) -> String {
    format!("<{EXPLICIT_SCHEME}{}>", destination_escape(dest))
}

/// Markdown treats backslash escapes and entity references inside an inline
/// destination. Escape the characters that would otherwise change the URL when
/// the generated chip link is parsed again.
fn destination_escape(dest: &str) -> String {
    let mut out = String::with_capacity(dest.len());
    for c in dest.chars() {
        if matches!(c, '\\' | '<' | '>' | '&') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn label_escape(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for c in label.chars() {
        if matches!(c, '\\' | '[' | ']' | '*' | '_' | '`' | '&' | '<' | '>') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `(end, rewritten, valid)`. The parser hands this only complete inline
/// links, so their event range supplies the closing delimiter; the scan here
/// only has to find where the label ends and where the destination token sits.
fn explicit_link(line: &str, at: usize, dest: &str) -> Option<(usize, String, bool)> {
    let open = at + usize::from(line[at..].starts_with('!'));
    if !line[open..].starts_with('[') {
        return None;
    }
    let close = close_bracket(line, open)?;
    if !line[close + 1..].starts_with('(') {
        return None;
    }
    if !line.ends_with(')') {
        return Some((line.len(), line[at..].to_owned(), false));
    }
    let paren = close + 1;
    let endparen = line.len() - 1;
    let original = &line[at..endparen + 1];
    let inner_start = paren + 1;
    let inner_end = endparen;
    let inner = &line[inner_start..inner_end];
    let lead = inner.len() - inner.trim_start().len();
    let body = &inner[lead..];
    let token_len = if body.starts_with('<') {
        angle_close(body)? + 1
    } else {
        body.find(char::is_whitespace).unwrap_or(body.len())
    };
    if !link_previews::is_http_url(dest) {
        return Some((endparen + 1, original.to_owned(), true));
    }
    let token_start = inner_start + lead;
    let token_end = token_start + token_len;
    if token_end > endparen {
        return Some((endparen + 1, original.to_owned(), true));
    }
    let mut rewritten = String::with_capacity(original.len() + EXPLICIT_SCHEME.len() + 2);
    rewritten.push_str(&line[at..token_start]);
    rewritten.push_str(&hidden_destination(dest));
    rewritten.push_str(&line[token_end..endparen + 1]);
    Some((endparen + 1, rewritten, true))
}

fn angle_close(body: &str) -> Option<usize> {
    let mut i = 1;
    while i < body.len() {
        let c = body[i..].chars().next()?;
        if c == '\\' {
            i += c.len_utf8();
            if i < body.len() {
                i += body[i..].chars().next()?.len_utf8();
            }
            continue;
        }
        if c == '>' {
            return Some(i);
        }
        i += c.len_utf8();
    }
    None
}

/// Reference labels are literal labels, not inline content: backslashes escape
/// brackets, while backticks have no code-span meaning here.
fn close_reference_label(src: &str, open: usize, end: usize) -> Option<usize> {
    let mut i = open + 1;
    while i < end {
        let c = src[i..].chars().next()?;
        if c == '\\' {
            i += c.len_utf8();
            if i < end {
                i += src[i..].chars().next()?.len_utf8();
            }
            continue;
        }
        if c == ']' {
            return Some(i);
        }
        i += c.len_utf8();
    }
    None
}

/// The close bracket of an inline link label. Brackets inside a complete code
/// span do not delimit the label; an unmatched backtick run is literal text.
fn close_bracket(line: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < line.len() {
        let c = line[i..].chars().next()?;
        if c == '\\' {
            i += c.len_utf8();
            if i < line.len() {
                i += line[i..].chars().next()?.len_utf8();
            }
            continue;
        }
        if c == '`' {
            let run = backtick_run(line, i);
            i = match matching_backticks(line, i + run, run) {
                Some(close) => close + run,
                None => i + run,
            };
            continue;
        }
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += c.len_utf8();
    }
    None
}

fn backtick_run(line: &str, at: usize) -> usize {
    line[at..].bytes().take_while(|&b| b == b'`').count()
}

fn matching_backticks(line: &str, mut i: usize, run: usize) -> Option<usize> {
    while i < line.len() {
        if line.as_bytes()[i] == b'`' {
            let n = backtick_run(line, i);
            if n == run {
                return Some(i);
            }
            i += n;
        } else {
            i += line[i..].chars().next()?.len_utf8();
        }
    }
    None
}

#[cfg(test)]
#[path = "chips_tests.rs"]
mod tests;
