//! The first words of an answer in one line, for a notification. An answer is Markdown and a
//! notification is not, so its marks go and its words stay. Code, tables and pictures are left out, and
//! of a web address only the site stays: nobody reads those on a lock screen.
//!
//! It reads Markdown as far as that takes. What it does not know stays as it was written.

use std::iter::once;

/// The most letters of a notification, with the "…" of what was cut.
pub const MOST: usize = 140;
/// How much of an answer is looked at, in bytes. The host keeps no more of it.
const OPENING: usize = 4096;

/// The part of `answer` that [`first_words`] looks at.
#[must_use]
pub fn opening(answer: &str) -> &str {
    if answer.len() <= OPENING {
        return answer;
    }
    let start = &answer[..answer.floor_char_boundary(OPENING)];
    start.rfind(char::is_whitespace).map_or(start, |end| &start[..end])
}

/// How `answer` begins, in at most [`MOST`] letters. None when nothing in it is for reading here.
#[must_use]
pub fn first_words(answer: &str) -> Option<String> {
    let mut out = String::new();
    let mut before: Option<Block> = None;
    for block in blocks(opening(answer)) {
        let Some(words) = plain(&block.text).map(|words| visible(&words)) else {
            if let Some(before) = &mut before {
                before.leaves_out = true;
            }
            continue;
        };
        if let Some(before) = &before {
            let words_between = between(&out, before, &block);
            out.push_str(words_between);
        }
        out.push_str(&words);
        before = Some(block);
    }
    if before.is_some_and(|last| last.leaves_out) && leads_on(&out) {
        out.push_str(" …");
    }
    (!out.is_empty()).then(|| cut(&out, MOST))
}

/// `text`, which is no Markdown, in one line of at most `most` letters.
#[must_use]
pub fn one_line(text: &str, most: usize) -> String {
    cut(&visible(text), most)
}

/// A paragraph, a heading or an entry of a list, with its marks inside.
#[derive(Default)]
struct Block {
    text: String,
    is_entry: bool,
    /// It names what comes next: a heading, or a line that is all bold.
    is_heading: bool,
    /// Something stood behind it that is not told here: a table, code, a picture.
    leaves_out: bool,
}

/// What stands between two blocks so that they read as one text. `out` ends with the first of them.
fn between(out: &str, before: &Block, next: &Block) -> &'static str {
    // What it leads to is not what comes next, and the two together could say something wrong.
    if before.leaves_out && leads_on(out) {
        " … "
    } else if ends_itself(out) {
        " "
    } else if before.is_entry && next.is_entry {
        "; "
    } else if before.leaves_out && before.is_heading {
        ": … "
    } else if before.is_heading || next.is_entry {
        ": "
    } else {
        ". "
    }
}

/// The marks that close what stands before them.
const CLOSES: [char; 9] = ['"', '\'', ')', ']', '”', '’', '»', '*', '_'];

/// Whether `text` promises that something comes next.
fn leads_on(text: &str) -> bool {
    text.trim_end_matches(CLOSES).ends_with([':', '：'])
}

/// Whether `text` needs no sign before what comes next.
fn ends_itself(text: &str) -> bool {
    text.trim_end_matches(CLOSES).ends_with(['.', '!', '?', ':', ';', ',', '…', '。', '！', '？', '：', '；', '、', '،', '؟', '।'])
}

fn blocks(markdown: &str) -> Vec<Block> {
    let lines: Vec<&str> = markdown.lines().map(unquoted).collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut in_table = false;
    // Whether the next line goes on with the last block, and whether the last line was empty.
    let (mut goes_on, mut after_empty) = (false, true);
    for (n, line) in lines.iter().enumerate() {
        let text = line.trim();
        if let Some(mark) = fence {
            if text.starts_with(mark) && text.trim_start_matches(&mark[..1]).is_empty() {
                fence = None;
            }
            continue;
        }
        fence = opens_code(text);
        in_table = text.contains('|') && (in_table || lines.get(n + 1).is_some_and(|next| is_under_table_head(next)));
        let is_code = after_empty && is_indented(line) && blocks.last().is_none_or(|last| !last.is_entry);
        if text.is_empty() || fence.is_some() || in_table || is_code || is_row(text) {
            if let Some(last) = blocks.last_mut().filter(|_| !text.is_empty()) {
                last.leaves_out = true;
            }
            goes_on = false;
            after_empty = text.is_empty() || is_code;
            continue;
        }
        after_empty = false;
        if is_line(text) {
            // Under a paragraph it makes a heading of that.
            if let Some(last) = blocks.last_mut().filter(|last| goes_on && !last.is_entry && !text.starts_with(['*', '_'])) {
                last.is_heading = true;
            }
            goes_on = false;
            continue;
        }
        if !goes_on && is_address_of_a_link(text) {
            continue;
        }
        if let Some(heading) = heading(text) {
            blocks.push(Block { text: heading.to_owned(), is_heading: true, ..Block::default() });
            goes_on = false;
            continue;
        }
        let entry = entry(text, goes_on && blocks.last().is_some_and(|last| !last.is_entry));
        let is_entry = entry.is_some();
        let (is_open, words) = entry.unwrap_or((false, text));
        let is_heading = is_all_bold(words);
        match blocks.last_mut() {
            Some(last) if goes_on && !is_entry => {
                let leads = std::mem::take(&mut last.is_heading) && !ends_itself(&last.text);
                last.text.push_str(if leads { ": " } else { " " });
                last.text.push_str(words.trim_end_matches('\\'));
            }
            _ => {
                let mark = if is_open { "☐ " } else { "" };
                let text = format!("{mark}{}", words.trim_end_matches('\\'));
                blocks.push(Block { text, is_entry, is_heading, leaves_out: false });
            }
        }
        // A line that ends so is not filled up with the next one.
        goes_on = !(line.ends_with("  ") || text.ends_with('\\'));
    }
    blocks
}

/// `line` without the marks of a quote before it.
fn unquoted(line: &str) -> &str {
    let mut line = line;
    while let Some(rest) = line.trim_start().strip_prefix('>') {
        line = rest.strip_prefix(' ').unwrap_or(rest);
    }
    line
}

fn is_indented(line: &str) -> bool {
    line.starts_with('\t') || line.starts_with("    ")
}

/// The mark that ends the code which begins with this line.
fn opens_code(text: &str) -> Option<&str> {
    let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let after = text.trim_start_matches(sign);
    let mark = &text[..text.len() - after.len()];
    (mark.len() >= 3 && (sign == '~' || !after.contains('`'))).then_some(mark)
}

/// `|---|:---:|`, the line that makes a table of the one before it.
fn is_under_table_head(line: &str) -> bool {
    let line = line.trim();
    line.contains('|') && line.contains('-') && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// A row of a table whose head is missing.
fn is_row(text: &str) -> bool {
    text.len() > 1 && text.starts_with('|') && text.ends_with('|')
}

/// A line across the page, or one under a heading.
fn is_line(text: &str) -> bool {
    let is_of = |sign: char, most: usize| text.matches(sign).count() >= most && text.chars().all(|c| c == sign || c == ' ');
    is_of('=', 3) || ['-', '*', '_'].iter().any(|sign| is_of(*sign, 3))
}

/// `[1]: https://…` and `[^1]: a note`, which a page does not show where they stand.
fn is_address_of_a_link(text: &str) -> bool {
    let Some((name, rest)) = text.strip_prefix('[').and_then(|text| text.split_once("]:")) else { return false };
    name.starts_with('^') || (rest.contains(['/', '.', '#']) && is_where_a_link_goes(rest))
}

/// Whether `text` is one word, or one and a title, as the address of a link is.
fn is_where_a_link_goes(text: &str) -> bool {
    text.split_whitespace().nth(1).is_none_or(|title| title.starts_with(['"', '\'', '(']))
}

fn heading(text: &str) -> Option<&str> {
    let after = text.trim_start_matches('#');
    let is_heading = (1..=6).contains(&(text.len() - after.len())) && (after.is_empty() || after.starts_with([' ', '\t']));
    let words = after.trim();
    let open = words.trim_end_matches('#');
    is_heading.then(|| if open.is_empty() || open.ends_with(' ') { open.trim_end() } else { words })
}

/// Whether an entry of a list is a task that is still to be done, and its words. A number in the middle
/// of a paragraph (`in_text`) begins none, except 1.
fn entry(text: &str, in_text: bool) -> Option<(bool, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = if (1..=9).contains(&digits) && (!in_text || &text[..digits] == "1") {
        text[digits..].strip_prefix(['.', ')'])?
    } else {
        text.strip_prefix(['-', '*', '+', '•'])?
    };
    if !after.starts_with([' ', '\t']) {
        return None;
    }
    let after = after.trim_start();
    let open = after.strip_prefix("[ ] ");
    let done = || ["[x] ", "[X] "].iter().find_map(|tick| after.strip_prefix(tick));
    let words = open.or_else(done).unwrap_or(after).trim_start();
    // An entry may begin with an entry or a heading of its own.
    let (is_open, words) = entry(words, false).unwrap_or_else(|| (false, heading(words).unwrap_or(words)));
    Some((open.is_some() || is_open, words))
}

/// `**Prices**` alone in its line.
fn is_all_bold(text: &str) -> bool {
    let inside = |mark: &str| text.strip_prefix(mark)?.strip_suffix(mark).filter(|inside| !inside.is_empty() && !inside.contains(mark));
    inside("**").or_else(|| inside("__")).is_some()
}

/// A letter of a text that is read, and whether it may be a mark around words.
#[derive(Clone, Copy)]
struct Sign {
    c: char,
    is_mark: bool,
    /// It is of the site of a web address.
    is_site: bool,
}

impl Sign {
    fn plain(c: char) -> Self {
        Self { c, is_mark: false, is_site: false }
    }
}

/// `text` without the marks inside it. None when it says nothing, or no more than a web address.
fn plain(text: &str) -> Option<String> {
    let mut signs = Vec::new();
    read(text, &mut signs);
    let signs = without_marks(&signs);
    let says = |sign: &Sign| !sign.is_site && !is_unseen(sign.c) && is_of_a_word(sign.c);
    signs.iter().any(says).then(|| signs.iter().map(|sign| sign.c).collect())
}

/// Takes `text` apart into `out`: the words of links stay without their addresses, an address that has
/// no words leaves its site, and what is no text goes.
fn read(text: &str, out: &mut Vec<Sign>) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let in_word = out.last().is_some_and(|sign| sign.c.is_alphanumeric());
        rest = match c {
            '\\' if after.starts_with(|c: char| c.is_ascii_punctuation()) => {
                out.push(Sign::plain(after.as_bytes()[0].into()));
                &after[1..]
            }
            '`' => code(rest, out),
            '!' => match link(after) {
                Some((_, after, true)) => leave_out(after, out),
                _ => push(c, after, out),
            },
            '[' => match link(rest) {
                Some((note, after, _)) if note.starts_with('^') => leave_out(after, out),
                Some((words, after, true)) => {
                    let had = out.len();
                    read(words, out);
                    if out.len() <= had { leave_out(after, out) } else { after }
                }
                _ => push(c, after, out),
            },
            '<' => {
                if let Some(after) = struck(after) {
                    leave_out(after, out)
                } else if let Some((site, after)) = address_in_brackets(after) {
                    put_site(site, after, out)
                } else if let Some((is_break, after)) = tag(rest) {
                    out.extend(is_break.then_some(Sign::plain(' ')));
                    leave_out(after, out)
                } else {
                    push(c, after, out)
                }
            }
            '&' => match ENTITIES.iter().find_map(|(name, c)| Some((*c, after.strip_prefix(name)?))) {
                Some((c, after)) => {
                    out.push(Sign::plain(c));
                    after
                }
                None => push(c, after, out),
            },
            'h' | 'H' | 'w' | 'W' if !in_word => match address(rest) {
                Some((site, after)) => put_site(site, after, out),
                None => push(c, after, out),
            },
            _ => push(c, after, out),
        };
    }
}

const ENTITIES: [(&str, char); 6] = [("amp;", '&'), ("lt;", '<'), ("gt;", '>'), ("quot;", '"'), ("#39;", '\''), ("nbsp;", ' ')];

fn push<'a>(c: char, after: &'a str, out: &mut Vec<Sign>) -> &'a str {
    out.push(Sign { is_mark: matches!(c, '*' | '_' | '~'), ..Sign::plain(c) });
    after
}

/// Puts the `site` of an address into `out`, and goes on with `after`.
fn put_site<'a>(site: &str, after: &'a str, out: &mut Vec<Sign>) -> &'a str {
    if site.is_empty() {
        return leave_out(after, out);
    }
    out.extend(site.chars().map(|c| Sign { is_site: true, ..Sign::plain(c) }));
    after
}

/// Goes on with `after` where something was left out: without the space before it when none is needed
/// any more, and without the marks and brackets around it.
fn leave_out<'a>(after: &'a str, out: &mut Vec<Sign>) -> &'a str {
    let mut after = after;
    while let Some(rest) = out.last().filter(|sign| sign.is_mark).and_then(|sign| after.strip_prefix(sign.c)) {
        out.pop();
        after = rest;
    }
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some(rest) = after.strip_prefix(close).filter(|_| out.last().is_some_and(|sign| sign.c == open)) {
            out.pop();
            after = rest;
        }
    }
    let ends = after.is_empty() || after.starts_with([' ', '.', ',', ';', ':', '!', '?', ')']);
    if ends && out.last().is_some_and(|sign| sign.c == ' ') {
        out.pop();
    }
    after
}

/// Puts the words between the `\`` at the start of `text` into `out` as they are.
fn code<'a>(text: &'a str, out: &mut Vec<Sign>) -> &'a str {
    let after = text.trim_start_matches('`');
    let mark = &text[..text.len() - after.len()];
    let mut from = 0;
    while let Some(at) = after[from..].find(mark).map(|at| at + from) {
        let behind = after[at..].trim_start_matches('`');
        if after.len() - at - behind.len() == mark.len() {
            out.extend(after[..at].trim().chars().map(Sign::plain));
            return behind;
        }
        from = after.len() - behind.len();
    }
    out.extend(mark.chars().map(Sign::plain));
    after
}

/// What stands in the brackets at the start of `text`, what comes after all of it, and whether it is
/// a link.
fn link(text: &str) -> Option<(&str, &str, bool)> {
    let (words, after) = in_brackets(text, '[', ']')?;
    let address = in_brackets(after, '(', ')').filter(|(address, _)| is_where_a_link_goes(address)).or_else(|| in_brackets(after, '[', ']'));
    Some((words, address.map_or(after, |(_, after)| after), address.is_some()))
}

/// What stands between the bracket at the start of `text` and the one that closes it, and the rest.
fn in_brackets(text: &str, open: char, close: char) -> Option<(&str, &str)> {
    let inside = text.strip_prefix(open)?;
    let (mut depth, mut is_literal) = (1, false);
    for (at, c) in inside.char_indices() {
        if is_literal {
            is_literal = false;
            continue;
        }
        is_literal = c == '\\';
        depth += i32::from(c == open) - i32::from(c == close);
        if depth == 0 {
            return Some((&inside[..at], &inside[at + 1..]));
        }
    }
    None
}

/// The tags that answers have. Any other word in such brackets was written for the reader.
const TAGS: [&str; 34] = [
    "a", "b", "i", "u", "s", "p", "em", "strong", "del", "ins", "sub", "sup", "kbd", "mark", "small", "code", "pre", "br",
    "hr", "div", "span", "img", "h1", "h2", "h3", "h4", "ul", "ol", "li", "details", "summary", "center", "blockquote", "picture",
];

/// The rest behind words that are struck out, whose tag goes on with `text`.
fn struck(text: &str) -> Option<&str> {
    ["s", "del", "strike"].iter().find_map(|name| {
        let words = text.strip_prefix(name)?.strip_prefix('>')?;
        words.split_once(&format!("</{name}>")).map(|(_, after)| after)
    })
}

/// The site of an address that a `>` ends, and the rest behind that.
fn address_in_brackets(text: &str) -> Option<(&str, &str)> {
    let (inside, after) = text.split_once('>')?;
    address(inside).filter(|(_, more)| more.is_empty()).map(|(site, _)| (site, after))
}

/// Whether what stands in `<>` at the start of `text` is a break between two lines, and the rest behind
/// it. None when it is no tag and no comment.
fn tag(text: &str) -> Option<(bool, &str)> {
    if let Some(comment) = text.strip_prefix("<!--") {
        return Some((false, comment.split_once("-->").map_or("", |(_, after)| after)));
    }
    let (inside, after) = text[1..].split_once('>')?;
    let all = inside.strip_prefix('/').unwrap_or(inside);
    let name = all.split([' ', '/', '\t']).next().unwrap_or(all);
    let is_whole = matches!(all[name.len()..].trim(), "" | "/") || all.contains('=');
    let name = name.to_ascii_lowercase();
    let is_block = matches!(name.as_str(), "br" | "p" | "div" | "li" | "hr" | "summary");
    (is_whole && TAGS.contains(&name.as_str())).then_some((is_block, after))
}

/// The site of a web address at the start of `text`, "shop.example.com", and the rest behind the address.
/// Marks and full stops at its end are none of it.
fn address(text: &str) -> Option<(&str, &str)> {
    let begins = |start: &&str| text.get(..start.len()).is_some_and(|had| had.eq_ignore_ascii_case(start)) && text.len() > start.len();
    let start = ["https://www.", "http://www.", "https://", "http://", "www."].into_iter().find(begins)?;
    let is_end = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '”' | '|' | '。' | '，' | '、' | '）' | '」');
    let all = text.split(is_end).next().unwrap_or(text);
    let mut address = all.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '’', '*', '_', '~', '`', ']', '…']);
    while address.ends_with(')') && address.matches(')').count() > address.matches('(').count() {
        address = address[..address.len() - 1].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~']);
    }
    let site = address.get(start.len()..).and_then(|all| all.split(['/', '?', '#']).next()).unwrap_or_default();
    // A name before the "@" is not of the site.
    let site = site.rsplit('@').next().unwrap_or(site);
    Some((site, &text[address.len()..]))
}

/// A row of the same mark, which may begin and end words that are bold, slanted or struck out.
struct Run {
    c: char,
    at: usize,
    left: usize,
}

/// The text without each mark that has its other half, and without the words that are struck out. The
/// other marks were written for the reader: "5 * 3", "a_name".
fn without_marks(signs: &[Sign]) -> Vec<Sign> {
    let mut is_gone = vec![false; signs.len()];
    let mut open: Vec<Run> = Vec::new();
    let mut at = 0;
    while at < signs.len() {
        let Sign { c, is_mark, .. } = signs[at];
        let count = signs[at..].iter().take_while(|sign| is_mark && sign.is_mark && sign.c == c).count();
        if count == 0 {
            at += 1;
            continue;
        }
        let before = at.checked_sub(1).map(|at| signs[at].c);
        let after = signs.get(at + count).map(|sign| sign.c);
        let is_letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let is_text = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
        let in_word = c == '_' && is_letter(before) && is_letter(after);
        let mut run = Run { c, at, left: count };
        if is_text(before) && !in_word {
            while let Some(n) = open.iter().rposition(|had| had.c == c).filter(|_| run.left > 0) {
                let had = &mut open[n];
                let both = had.left.min(run.left);
                if c == '~' && both < 2 {
                    break;
                }
                // The inner ones of the first half belong to the outer ones of the second.
                let (from, to) = (had.at + had.left - both, run.at + both);
                if c == '~' {
                    is_gone[from..to].fill(true);
                    // Nor the space before them, when none is needed any more.
                    let ends = signs.get(to).is_none_or(|sign| matches!(sign.c, '.' | ',' | ';' | ':' | '!' | '?' | ')'));
                    if ends && let Some(space) = from.checked_sub(1).filter(|at| signs[*at].c == ' ') {
                        is_gone[space] = true;
                    }
                } else {
                    is_gone[from..had.at + had.left].fill(true);
                    is_gone[run.at..to].fill(true);
                }
                had.left -= both;
                run = Run { c, at: run.at + both, left: run.left - both };
                let is_used_up = had.left == 0;
                open.truncate(if is_used_up { n } else { n + 1 });
            }
        }
        if run.left > 0 && is_text(after) && !in_word {
            open.push(run);
        }
        at += count;
    }
    signs.iter().zip(is_gone).filter(|(_, is_gone)| !is_gone).map(|(sign, _)| *sign).collect()
}

/// `text` with one space between its words, and without the letters that nobody sees or that turn the
/// words around them.
fn visible(text: &str) -> String {
    let seen: String = text.chars().filter(|c| c.is_whitespace() || !is_unseen(*c)).collect();
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether nobody sees `c`, and it is no blank.
#[must_use]
pub fn is_unseen(c: char) -> bool {
    c.is_control() || is_hidden(c)
}

/// Signs that nobody sees, among them those for the direction of a text. The two that join and part
/// letters stay: emoji and some alphabets are written with them.
fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffc}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Whether `c` says something, unlike a space, a full stop or a line.
fn is_of_a_word(c: char) -> bool {
    !(c.is_whitespace() || c.is_ascii_punctuation() || goes_with_the_last(c) || matches!(c, '–' | '—' | '…' | '•' | '·' | '☐'))
}

/// At most `most` letters of `text`, with "…" for the rest. It ends between two words, unless one is
/// so long that little would be left.
fn cut(text: &str, most: usize) -> String {
    let starts = letters(text);
    if starts.len() <= most {
        return text.to_owned();
    }
    let end = starts[most.saturating_sub(1)];
    let kept = &text[..end];
    let space = if text[end..].starts_with(' ') { Some(end) } else { kept.rfind(' ') };
    let kept = match space {
        Some(space) if starts.partition_point(|start| *start < space) * 2 >= most => &text[..space],
        _ => kept,
    };
    let is_loose = |c: char| c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '-' | '–' | '—' | '(' | '[' | '"' | '“' | '‘' | '«' | '…');
    kept.trim_end_matches(is_loose).chars().chain(once('…')).collect()
}

/// Where each letter of `text` begins, as a person counts them: "é" is one however it is written, and
/// so is a flag or a family.
fn letters(text: &str) -> Vec<usize> {
    let is_of_flag = |c: char| matches!(c, '\u{1f1e6}'..='\u{1f1ff}');
    let mut starts = Vec::new();
    let mut before = None;
    let mut is_half_flag = false;
    for (at, c) in text.char_indices() {
        let ends_flag = is_half_flag && is_of_flag(c);
        if !(ends_flag || goes_with_the_last(c) || before == Some('\u{200d}')) || starts.is_empty() {
            starts.push(at);
        }
        is_half_flag = is_of_flag(c) && !ends_flag;
        before = Some(c);
    }
    starts
}

/// Whether `c` is written over, under or into the letter before it.
fn goes_with_the_last(c: char) -> bool {
    // The alphabets of India have these signs at the same places, 128 letters apart.
    let of_india = matches!(c, '\u{900}'..='\u{dff}') && matches!(u32::from(c) % 0x80, 0..=3 | 0x3c | 0x3e..=0x4d | 0x51..=0x57 | 0x62 | 0x63);
    of_india
        || matches!(
            c,
            '\u{300}'..='\u{36f}'
                | '\u{483}'..='\u{489}'
                | '\u{591}'..='\u{5bd}'
                | '\u{5bf}'..='\u{5c7}'
                | '\u{610}'..='\u{61a}'
                | '\u{64b}'..='\u{65f}'
                | '\u{670}'
                | '\u{6d6}'..='\u{6dc}'
                | '\u{6df}'..='\u{6e4}'
                | '\u{e31}'
                | '\u{e34}'..='\u{e3a}'
                | '\u{e47}'..='\u{e4e}'
                | '\u{eb1}'
                | '\u{eb4}'..='\u{ebc}'
                | '\u{ec8}'..='\u{ece}'
                | '\u{102b}'..='\u{103e}'
                | '\u{1161}'..='\u{11ff}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{3099}'
                | '\u{309a}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{fe20}'..='\u{fe2f}'
                | '\u{1f3fb}'..='\u{1f3ff}'
        )
}

#[cfg(test)]
#[path = "first_words_tests.rs"]
mod tests;
