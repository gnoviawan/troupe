//! Folds of text that is structured by its lines: Markdown's sections and blocks, and YAML's keys
//! and list items.

use std::collections::{BTreeMap, BTreeSet};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};

use super::{Lex, Span, code};

/// A heading folds its section, up to the next heading of its level or above. Any other block
/// (`foldNodeProp` in `@codemirror/lang-markdown`) folds the lines after its first.
pub(super) fn markdown(text: &str) -> Vec<Span> {
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line_of = |at: usize| starts.partition_point(|start| *start <= at) - 1;
    let last_line = |from: usize, to: usize| line_of((from + text[from..to].trim_end().len()).saturating_sub(1).max(from));
    // The longest fold of each line.
    let mut folds: BTreeMap<usize, usize> = BTreeMap::new();
    let mut headings: Vec<(HeadingLevel, usize)> = Vec::new();
    let mut depth = 0;
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS).into_offset_iter() {
        let tag = match event {
            Event::Start(tag) => tag,
            Event::End(_) => {
                depth -= 1;
                continue;
            }
            _ => continue,
        };
        depth += 1;
        match tag {
            Tag::Heading { level, .. } if depth == 1 => headings.push((level, range.start)),
            Tag::Paragraph | Tag::BlockQuote(_) | Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Item | Tag::Table(_) => {
                let (start, end) = (line_of(range.start), last_line(range.start, range.end));
                let fold = folds.entry(start).or_insert(end);
                *fold = end.max(*fold);
            }
            _ => {}
        }
    }
    for (i, (level, at)) in headings.iter().enumerate() {
        let next = headings[i + 1..].iter().find(|(other, _)| other <= level).map_or(text.len(), |(_, at)| *at);
        folds.insert(line_of(*at), last_line(*at, next));
    }
    folds.into_iter().filter(|(start, end)| end > start).map(|(start, end)| Span { start, end: end + 1 }).collect()
}

/// A key or a list item folds the lines that belong to it.
pub(super) fn yaml(lines: &[String]) -> Vec<Span> {
    let indent = |line: &str| line.chars().take_while(|c| *c == ' ').count();
    let is_item = |line: &str| line == "-" || line.starts_with("- ");
    let mut out: Vec<Span> = Vec::new();
    // The folds that are open, each with its line, indent, if a list on its indent is its own,
    // and its last line.
    let mut open: Vec<(usize, usize, bool, usize)> = Vec::new();
    // The indent of the key whose text (`|` or `>`) these lines are.
    let mut literal: Option<usize> = None;
    let mut flow = String::new();
    let mut close = |open: &mut Vec<(usize, usize, bool, usize)>, keep: &dyn Fn(usize, bool) -> bool| {
        while let Some((start, _, _, end)) = open.pop_if(|(_, indent, list, _)| !keep(*indent, *list)) {
            if end > start {
                out.push(Span { start, end: end + 1 });
            }
        }
    };
    for (i, line) in lines.iter().enumerate() {
        flow.push('\n');
        let (depth, text) = (indent(line), line.trim());
        if text.is_empty() {
            continue;
        }
        if literal.is_some_and(|key| depth > key) {
            open.iter_mut().for_each(|fold| fold.3 = i);
            continue;
        }
        literal = None;
        if text.starts_with('#') {
            continue;
        }
        let item = is_item(text);
        let ends = text.starts_with([']', '}']);
        close(&mut open, &|indent, list| indent < depth || (indent == depth && (ends || (list && item))));
        open.iter_mut().for_each(|fold| fold.3 = i);
        let text = text.find(" #").map_or(text, |at| text[..at].trim_end());
        let key = text.ends_with(':') || text.contains(": ");
        if item || key {
            open.push((i, depth, key && !item, i));
        }
        let value = text.rsplit(' ').next().unwrap_or_default();
        let is_literal = value.starts_with(['|', '>']) && value[1..].chars().all(|c| c == '-' || c == '+' || c.is_ascii_digit());
        if is_literal && (key || item) {
            literal = Some(depth);
        }
        flow.push_str(&line[..line.len() - line.trim_start().len() + text.len()]);
    }
    close(&mut open, &|_, _| false);
    // Brackets over several lines where no key opens. The first `\n` is not in the file.
    let flow: Vec<char> = flow.chars().skip(1).collect();
    let taken: BTreeSet<usize> = out.iter().map(|span| span.start).collect();
    out.extend(code::scan(&flow, Lex::Yaml, 0).into_iter().filter(|span| !taken.contains(&span.start)));
    out
}
