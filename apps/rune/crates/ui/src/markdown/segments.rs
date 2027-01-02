//! A reply's segments: runs of prose, runs of GFM table lines, and top-level fenced code
//! blocks, each drawn as its own rune-kit `Markdown`. Code is a run of its own so its text
//! never fades in (Streamdown's animate plugin leaves text under `pre` alone), and the seams
//! keep what one document would have had: the margins the toolkit collapses between blocks,
//! and reference-link definitions made in another run.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::fences::{self, Fence};

/// One run of a reply: prose, the lines of one GFM table, or one top-level fenced code block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Segment {
    Prose(String),
    Table(String),
    /// A top-level CommonMark fence (indented 0-3 spaces, outside any list item or block
    /// quote), through its closing fence (or the end, while it is still open). A fence inside a
    /// list item or a block quote stays in its prose run.
    Code(String),
}

impl Segment {
    pub(super) fn text(&self) -> &str {
        let (Segment::Prose(text) | Segment::Table(text) | Segment::Code(text)) = self;
        text
    }

    pub(super) fn push(&mut self, more: &str) {
        let (Segment::Prose(text) | Segment::Table(text) | Segment::Code(text)) = self;
        text.push_str(more);
    }

    /// Nothing of it is drawn.
    pub(super) fn is_blank(&self) -> bool {
        self.text().trim().is_empty()
    }

    /// Whether `next`, right after it, is the same run. Each code block is its own.
    pub(super) fn takes(&self, next: &Segment) -> bool {
        self.kind() == next.kind() && self.kind() != Kind::Code
    }

    pub(super) fn kind(&self) -> Kind {
        match self {
            Segment::Prose(_) => Kind::Prose,
            Segment::Table(_) => Kind::Table,
            Segment::Code(_) => Kind::Code,
        }
    }
}

/// What kind of run it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Prose,
    Table,
    Code,
}

/// Where a line sits: in prose, inside a fence of a prose run (the marker run only), or inside
/// a top-level code run.
#[derive(Clone, Copy)]
enum Open {
    Loose((u8, usize)),
    Code(Fence),
}

/// Splits a reply into prose, table and code runs. A line inside a fence is prose (or code,
/// for a top-level fence, [`blocks`]); a line that starts with `|` outside one is a
/// table line. Blank runs
/// are dropped.
pub fn segments(src: &str) -> Vec<Segment> {
    let mut parts = split(src).parts;
    parts.retain(|part| !part.is_blank());
    parts
}

/// A definition's place in the reply, and its text as [`definitions_outside`] writes it.
pub(super) type Definition = (std::ops::Range<usize>, String);

/// A reply's runs as one pass over it finds them.
pub(super) struct Split {
    /// The runs, blank ones too: together they are the reply.
    pub parts: Vec<Segment>,
    /// The reference definitions, in reply order.
    pub defs: Vec<Definition>,
    /// A fence is still open at the end.
    pub open: bool,
}

pub(super) fn split(src: &str) -> Split {
    let Blocks { starts, indented, defs } = blocks(src);
    let mut out: Vec<Segment> = Vec::new();
    let mut fence: Option<Open> = None;
    let mut at = 0;
    // The indented code blocks come in source order; `next` is the first not yet behind us.
    let mut next = 0;
    for line in src.split_inclusive('\n') {
        let line_start = at;
        at += line.len();
        while indented.get(next).is_some_and(|r| r.end <= line_start) {
            next += 1;
        }
        match fence {
            Some(Open::Code(open)) => {
                if let Some(Segment::Code(buf)) = out.last_mut() {
                    buf.push_str(line);
                }
                if fences::closes(line, open) {
                    fence = None;
                }
                continue;
            }
            _ if starts.binary_search(&line_start).is_ok() => {
                if let Some((open, _)) = fences::parse_fence(line) {
                    fence = Some(Open::Code(open));
                    out.push(Segment::Code(line.to_owned()));
                    continue;
                }
            }
            _ => {}
        }
        let trimmed = line.trim_start();
        // A line of an indented code block is code text: a fence marker there opens nothing.
        let in_indented = indented.get(next).is_some_and(|r| at > r.start);
        let marker = fences::fence_marker(trimmed)
            .filter(|&(ch, n)| !in_indented && (ch != b'`' || !trimmed[n..].contains('`')));
        fence = match (fence, marker) {
            (None, Some(open)) => Some(Open::Loose(open)),
            (Some(Open::Loose((ch, n))), Some((mch, m))) if ch == mch && m >= n && trimmed[m..].trim().is_empty() => None,
            (open, _) => open,
        };
        let table = fence.is_none() && marker.is_none() && !in_indented && trimmed.starts_with('|');
        match (out.last_mut(), table) {
            (Some(Segment::Table(buf)), true) | (Some(Segment::Prose(buf)), false) => buf.push_str(line),
            (_, true) => out.push(Segment::Table(line.to_owned())),
            (_, false) => out.push(Segment::Prose(line.to_owned())),
        }
    }
    Split { parts: out, defs, open: fence.is_some() }
}

/// The parser options rune-kit's `Markdown` renders with.
pub(super) fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS
}

/// What the toolkit's parser says about a reply.
struct Blocks {
    starts: Vec<usize>,
    indented: Vec<std::ops::Range<usize>>,
    defs: Vec<Definition>,
}

/// The byte offsets of the lines that open a top-level fenced code block, ascending, and the
/// byte ranges of every indented code block. The toolkit's parser decides, as one document
/// would: a fence may sit 0-3 spaces in, and one in a list item, a block quote or an HTML
/// block is not top level; four spaces in (past any list item's own indent) make an indented
/// code block, whose lines never open or close a fence.
fn blocks(src: &str) -> Blocks {
    let mut depth = 0usize;
    let mut out = Vec::new();
    let mut indented = Vec::new();
    let parser = Parser::new_ext(src, options());
    let defs = definitions(src, &parser);
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                indented.push(range);
                depth += 1;
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) if depth == 0 => {
                out.push(src[..range.start].rfind('\n').map_or(0, |n| n + 1));
                depth += 1;
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Blocks { starts: out, indented, defs }
}

/// The reference-link definitions (`[label]: destination`) the reply makes outside the run `part`
/// at `range`, as Markdown to put before the run's own source. Each run parses only its own
/// source, so a link defined across a fence would draw as literal text without them. The
/// toolkit's own parser (pulldown-cmark, same options) decides what a definition is and keeps
/// the first of a label, as one document would; each is copied byte for byte from the reply,
/// in reply order. Before the run, never after it: a run that ends inside an open fence would
/// take them as code, and a live run only grows at its end. Code runs get none. A definition
/// inside a block quote or list item is written out from its parsed label, destination and
/// title instead: its own lines carry the container's `>` or marker.
pub(super) fn definitions_outside(defs: &[Definition], range: &std::ops::Range<usize>, part: &Segment) -> String {
    let mut out = String::new();
    if part.kind() == Kind::Code {
        return out;
    }
    for (_, text) in defs.iter().filter(|(d, _)| !range.contains(&d.start)) {
        out.push_str(text);
        out.push('\n');
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Every reference definition in `src`, as Markdown to put before a piece parsed on its own.
/// A gallery splits one reply, so a link before the images still needs a definition that sits after them.
pub(super) fn definition_prefix(src: &str) -> String {
    // Without this there is no definition, and nothing to read the text for.
    if !src.contains("]:") {
        return String::new();
    }
    let defs = definitions(src, &Parser::new_ext(src, options()));
    if defs.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (_, text) in defs {
        out.push_str(&text);
        out.push('\n');
    }
    out.push('\n');
    out
}

fn definitions(src: &str, parser: &Parser<'_>) -> Vec<Definition> {
    let mut defs: Vec<Definition> = parser
        .reference_definitions()
        .iter()
        .filter_map(|(label, d)| {
            let line = src[..d.span.start].rfind('\n').map_or(0, |n| n + 1);
            let text = if src[line..d.span.start].trim().is_empty() {
                src.get(d.span.clone())?.trim().to_owned()
            } else {
                written_definition(label, &d.dest, d.title.as_deref())
            };
            Some((d.span.clone(), text))
        })
        .collect();
    defs.sort_by_key(|(r, _)| r.start);
    defs
}

/// `[label]: <dest> "title"`, escaped so it parses back to the same definition.
fn written_definition(label: &str, dest: &str, title: Option<&str>) -> String {
    let escape = |text: &str, special: &[char]| {
        text.chars().fold(String::new(), |mut out, ch| {
            if ch == '\\' || special.contains(&ch) {
                out.push('\\');
            }
            out.push(ch);
            out
        })
    };
    // The label is the parser's raw text, its backslash escapes kept, and labels match on that
    // raw text: it goes back as it came. `&` is escaped so no entity forms in the decoded text.
    let mut out = format!("[{label}]: <{}>", escape(dest, &['<', '>', '&']));
    if let Some(title) = title {
        out.push_str(&format!(" \"{}\"", escape(title, &['"', '&'])));
    }
    out
}

/// The table card's margin above and below (`my-1`).
pub(super) const TABLE_MARGIN: f32 = 4.0;

/// The space a code run and the prose beside it would have had as one document: the toolkit
/// collapses a block's margins only inside one `Markdown`, and Troupe's code blocks have none
/// of their own (`code_margin(0, 0)`; the card carries its `my-4`), so the seam takes the
/// prose's last bottom margin above a fence, or its first top margin below one. Below a table prose
/// begins as far away as below a paragraph, the card's own margin counted in.
pub(super) fn seam_margin(prev: Option<&Segment>, part: &Segment) -> f32 {
    match (prev, part) {
        (Some(Segment::Prose(p)), Segment::Code(_)) => edge(p, false).unwrap_or(0.0),
        (Some(above), Segment::Prose(p)) => above_prose(above.kind(), edge(p, true).unwrap_or(0.0)),
        _ => 0.0,
    }
}

/// A block of a prose run, as far as its margins go: the toolkit's `Block`s.
enum Node {
    Para,
    Heading(u8),
    /// Code, an HTML block or a table: Troupe gives code and tables no margins
    /// (`code_margin(0, 0)`, `table_margin(0, 0)`).
    Flush,
    Rule,
    Image,
    Quote(Vec<Node>),
    List(Vec<Vec<Node>>),
}

/// An open container while [`blocks_of`] reads: a list or list item carries `Some` (a list's
/// finished items), a block quote or the run itself `None`; then its child blocks.
type Frame = (Option<Vec<Vec<Node>>>, Vec<Node>);

/// The run's blocks as the toolkit's parser (pulldown-cmark, same options) sees them. A
/// reference definition draws nothing, so it makes no block; a Setext underline makes a
/// heading; a paragraph that is one image alone is an image block.
fn blocks_of(src: &str) -> Vec<Node> {
    let mut stack: Vec<Frame> = vec![(None, Vec::new())];
    // The open paragraph's (images, other content) and whether a tight item's text is open.
    let mut para: Option<(usize, bool)> = None;
    let mut image_depth = 0usize;
    let mut loose_text = false;
    // Inside a heading, code block, HTML block or table: their text is theirs.
    let mut leaf = 0usize;
    let push = |stack: &mut Vec<Frame>, node: Node| {
        if let Some((_, children)) = stack.last_mut() {
            children.push(node);
        }
    };
    for event in Parser::new_ext(src, options()) {
        let inline = matches!(event, Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) | Event::SoftBreak | Event::HardBreak)
            || matches!(event, Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }));
        if inline && para.is_none() && leaf == 0 && !loose_text && matches!(stack.last(), Some((Some(_), _))) {
            // A tight list item's text: the toolkit draws it as the item's paragraph.
            loose_text = true;
            push(&mut stack, Node::Para);
        }
        match event {
            Event::Start(Tag::Paragraph) => para = Some((0, false)),
            Event::End(TagEnd::Paragraph) => {
                let image_only = para.take().is_some_and(|(images, other)| images == 1 && !other);
                push(&mut stack, if image_only { Node::Image } else { Node::Para });
            }
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                if let Some((images, _)) = para.as_mut() {
                    *images += 1;
                }
            }
            Event::End(TagEnd::Image) => image_depth = image_depth.saturating_sub(1),
            Event::Text(ref t) if image_depth == 0 && !t.trim().is_empty() => {
                if let Some((_, other)) = para.as_mut() {
                    *other = true;
                }
            }
            _ if inline && image_depth == 0 && !matches!(event, Event::Start(Tag::Image { .. }) | Event::Text(_) | Event::SoftBreak) => {
                if let Some((_, other)) = para.as_mut() {
                    *other = true;
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                loose_text = false;
                leaf += 1;
                push(&mut stack, Node::Heading(level as u8));
            }
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Table(_)) => {
                loose_text = false;
                leaf += 1;
                push(&mut stack, Node::Flush);
            }
            Event::End(TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Table) => leaf = leaf.saturating_sub(1),
            Event::Rule => {
                loose_text = false;
                push(&mut stack, Node::Rule);
            }
            Event::Start(Tag::BlockQuote(_)) => {
                loose_text = false;
                stack.push((None, Vec::new()));
            }
            Event::Start(Tag::List(_)) => {
                loose_text = false;
                stack.push((Some(Vec::new()), Vec::new()));
            }
            Event::Start(Tag::Item) => {
                loose_text = false;
                stack.push((Some(Vec::new()), Vec::new()));
            }
            Event::End(TagEnd::Item) => {
                loose_text = false;
                if let Some((_, item)) = stack.pop()
                    && let Some((Some(items), _)) = stack.last_mut()
                {
                    items.push(item);
                }
            }
            Event::End(TagEnd::List(_)) => {
                loose_text = false;
                if let Some((Some(items), _)) = stack.pop() {
                    push(&mut stack, Node::List(items));
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                loose_text = false;
                if let Some((None, children)) = stack.pop() {
                    push(&mut stack, Node::Quote(children));
                }
            }
            _ => {}
        }
    }
    stack.into_iter().next().map(|(_, top)| top).unwrap_or_default()
}

/// The space above a prose run whose first block has the top margin `edge` ([`seam_margin`]).
pub(super) fn above_prose(above: Kind, edge: f32) -> f32 {
    match above {
        Kind::Code => edge,
        Kind::Table => edge.max(own_margins(&Node::Para, 0, false).1) - TABLE_MARGIN,
        Kind::Prose => 0.0,
    }
}

/// rune-kit's own margins (`markdown::render::margins`/`own_margins`) for block `b`, `i` its
/// place among its siblings and `in_item` whether they are a list item's.
fn own_margins(b: &Node, i: usize, in_item: bool) -> (f32, f32) {
    match b {
        Node::Para if in_item => (if i == 0 { 0.0 } else { 8.0 }, if i == 0 { 0.0 } else { 12.0 }),
        Node::List(_) if in_item => (4.0, 4.0),
        Node::Para => (0.0, 12.0),
        Node::Heading(1) => (28.0, 12.0),
        Node::Heading(2) => (24.0, 10.0),
        Node::Heading(_) => (20.0, 8.0),
        Node::Flush => (0.0, 0.0),
        Node::List(_) => (8.0, 12.0),
        Node::Quote(_) => (16.0, 16.0),
        Node::Rule => (32.0, 32.0),
        Node::Image => (24.0, 24.0),
    }
}

/// The toolkit's list item gap (`MarkdownStyle::list_gap`; Troupe keeps the default).
const LIST_GAP: f32 = 4.0;

/// rune-kit's margin (`markdown::render::collapsed`) at the top or bottom edge of a prose run:
/// a quote or a list has no padding or border, so its first child's top margin and its last
/// child's bottom margin collapse through it. None without a block.
pub(super) fn edge(src: &str, top: bool) -> Option<f32> {
    let blocks = blocks_of(src);
    let mut b = if top { blocks.first() } else { blocks.last() }?;
    let (mut i, mut in_item) = (if top { 0 } else { blocks.len() - 1 }, false);
    let mut edge = 0.0f32;
    loop {
        let (mt, mb) = own_margins(b, i, in_item);
        edge = edge.max(if top { mt } else { mb });
        let next = match b {
            Node::Quote(inner) => {
                let at = if top { 0 } else { inner.len().saturating_sub(1) };
                inner.get(at).map(|n| (n, at, false))
            }
            Node::List(items) => {
                let item = if top { items.first() } else { items.last() };
                if !top && item.is_some() {
                    edge = edge.max(LIST_GAP);
                }
                item.and_then(|item| {
                    let at = if top { 0 } else { item.len().saturating_sub(1) };
                    item.get(at).map(|n| (n, at, true))
                })
            }
            _ => None,
        };
        let Some(n) = next else { return Some(edge) };
        (b, i, in_item) = n;
    }
}
