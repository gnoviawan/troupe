//! The document view's page (`index.css` `.markdown-editor`): its column, the space between two
//! blocks, and the type, code and table look. [`gap`] is the only place that sets vertical space.
//! Each block renders on its own, so a renderer margin at its edge never reaches its neighbour.

use rune::{El, TextStyle, col, row, text};
use rune_kit::MarkdownStyle;
use theme::Tokens;

use crate::IconActionSize;
use crate::markdown::{Hooks, copy_button};
use crate::type_::{TEXT_SM, TEXT_TOUCH, TEXT_XS, mono, sans};
use model::editor::markdown::{Block, Kind};

/// The boxed column's text width (`--markdown-document-width`).
pub(super) const MEASURE: f32 = 720.0;
/// `@container markdown-editor (max-width: 560px)`.
const NARROW: f32 = 560.0;

/// The document column in a pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Page {
    pub narrow: bool,
    /// The widest the text runs. None fills the pane.
    pub measure: Option<f32>,
    pub side: f32,
    pub top: f32,
}

impl Page {
    /// The column for a pane `width` points wide. A pane not laid out yet (0) follows `phone`.
    /// A phone has no width toggle, so its text always fills the pane.
    pub fn new(width: f32, phone: bool, full_width: bool) -> Page {
        let full_width = full_width || phone;
        let narrow = if width > 0.0 { width <= NARROW } else { phone };
        Page {
            narrow,
            measure: (!full_width).then_some(MEASURE),
            side: if narrow { 16.0 } else if full_width { 40.0 } else { 48.0 },
            top: if narrow { 20.0 } else { 40.0 },
        }
    }

    /// The text's width in a surface `width` points wide.
    pub fn text_width(self, width: f32) -> f32 {
        let inner = (width - 2.0 * self.side).max(0.0);
        self.measure.map_or(inner, |measure| inner.min(measure))
    }

    pub fn column(self) -> El {
        let page = col().w_full().px(self.side).pt(self.top).pb(24.0);
        match self.measure {
            Some(measure) => page.max_w(measure + 2.0 * self.side),
            None => page,
        }
    }
}

/// What a block is to its neighbours. [`Kind::Prose`] holds every other shape, so its first
/// lines tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flow {
    Properties,
    Heading(u8),
    /// Code or a diagram.
    Frame,
    Table,
    Rule,
    Quote,
    List,
    Text,
}

pub(super) fn flow(block: &Block, src: &str) -> Flow {
    match block.kind {
        Kind::Frontmatter => Flow::Properties,
        Kind::Heading(level) => Flow::Heading(level),
        Kind::Fence { .. } => Flow::Frame,
        Kind::Prose => prose_flow(src),
    }
}

fn prose_flow(src: &str) -> Flow {
    if is_indented_code(src) {
        return Flow::Frame;
    }
    let mut lines = src.lines().map(str::trim);
    let first = lines.next().unwrap_or("");
    let second = lines.next().unwrap_or("");
    if is_rule(first) {
        return Flow::Rule;
    }
    if first.starts_with('>') {
        return Flow::Quote;
    }
    if is_list_item(first) {
        return Flow::List;
    }
    if first.contains('|') && is_table_delimiter(second) {
        return Flow::Table;
    }
    match setext_level(second) {
        Some(level) => Flow::Heading(level),
        None => Flow::Text,
    }
}

/// The first line starts four or more columns in, a tab reaching the next multiple of four.
fn is_indented_code(src: &str) -> bool {
    let spaces = src.chars().take_while(|c| *c == ' ').count();
    spaces >= 4 || src[spaces..].starts_with('\t')
}

/// `---`, `***` or `___`, spaces allowed between the marks.
fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let Some(mark) = marks.next().filter(|c| matches!(c, '-' | '*' | '_')) else { return false };
    let mut run = 1;
    for c in marks {
        if c != mark {
            return false;
        }
        run += 1;
    }
    run >= 3
}

fn is_list_item(line: &str) -> bool {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = if digits == 0 { line.strip_prefix(['-', '*', '+']) } else { line[digits..].strip_prefix(['.', ')']) };
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn is_table_delimiter(line: &str) -> bool {
    line.contains('-') && line.contains(['|', ':']) && line.chars().all(|c| matches!(c, '|' | ':' | '-' | ' ' | '\t'))
}

fn setext_level(line: &str) -> Option<u8> {
    let mark = line.chars().next()?;
    let level = match mark {
        '=' => 1,
        '-' => 2,
        _ => return None,
    };
    line.chars().all(|c| c == mark).then_some(level)
}

/// The space above `next`, after `prev` (None at the top of the page).
pub(super) fn gap(prev: Option<Flow>, next: Flow) -> f32 {
    let above = match next {
        Flow::Heading(1) => 40.0,
        Flow::Heading(2) => 36.0,
        Flow::Heading(3) => 28.0,
        Flow::Heading(_) => 24.0,
        Flow::Frame | Flow::Table => 20.0,
        Flow::Rule => 32.0,
        Flow::Quote => 18.0,
        Flow::List => 12.0,
        Flow::Text | Flow::Properties => 16.0,
    };
    match prev {
        None => 0.0,
        Some(Flow::Properties) => 28.0,
        Some(Flow::Heading(level)) => {
            let under = match level {
                1 => 14.0,
                2 => 10.0,
                3 => 8.0,
                _ => 4.0,
            };
            match next {
                Flow::Heading(_) => under + 6.0,
                Flow::Frame | Flow::Table => f32::max(under, 12.0),
                _ => under,
            }
        }
        Some(Flow::Rule) => 32.0,
        // A blank line between two items splits their list into two blocks.
        Some(Flow::List) if next == Flow::List => 6.0,
        Some(Flow::Frame | Flow::Table) => f32::max(20.0, above),
        Some(Flow::Quote | Flow::List | Flow::Text) => above,
    }
}

/// The document's type on the chat's Markdown base. The block margins here space the blocks
/// inside one stretch of source, such as a paragraph with a list right under it.
pub(super) fn style(t: &'static Tokens, narrow: bool) -> MarkdownStyle {
    let c = &t.colors;
    let heading = |size: f32, line: f32, tracking: f32| TextStyle { tracking, ..sans(size, 600.0, line) };
    let coarse = crate::pointer::coarse();
    crate::markdown::markdown_style(t)
        .body_font(sans(16.0, 400.0, 26.0))
        .heading_font(1, if narrow { heading(26.0, 32.0, -0.5) } else { heading(28.0, 36.0, -0.56) })
        .heading_font(2, heading(20.0, 28.0, -0.3))
        .heading_font(3, heading(17.0, 24.0, -0.17))
        .heading_font(4, heading(16.0, 24.0, 0.0))
        .heading_color(c.foreground)
        .list(24.0, 6.0)
        .list_margin(12.0, 16.0)
        .paragraph_margin(0.0, 12.0)
        .quote_margin(18.0, 16.0)
        .quote(c.border, 2.0, 16.0, c.muted_foreground)
        .task_checkbox(16.0, 4.0, 0.0, None, c.foreground, c.background, rune::Color::TRANSPARENT, c.field_border)
        .code_block_padding(16.0, 4.0)
        .code_block_font(if coarse { mono(15.0, 400.0, 24.0) } else { mono(13.0, 400.0, 21.0) })
        .table(c.border, c.foreground.alpha(0.03))
        .table_header_text(c.muted_foreground)
        .table_header_weight(500.0)
        .table_cell_padding(16.0, 9.0)
        .table_header_pad(16.0, 7.0)
        .table_margin(20.0, 20.0)
        .table_font(if coarse { TEXT_TOUCH } else { TEXT_SM })
}

/// The hairline frame code and tables share.
fn frame(t: &Tokens) -> El {
    col().w_full().min_w(0.0).radius(10.0).border(1.0, t.colors.border).clip_rounded(10.0)
}

/// A table in [`frame`]. The renderer's own outline is transparent: its 6 point corners cannot
/// change, and dropping it draws a second rule under the last row.
pub(super) fn table(t: &'static Tokens, md: rune_kit::Markdown, style: MarkdownStyle) -> El {
    frame(t).child(md.render(&style.table_outline(Some(rune::Color::TRANSPARENT))))
}

/// A code fence: its language and Copy over the code.
pub(super) fn code<S: 'static>(t: &'static Tokens, code: El, key: &str, language: &str, source: &str, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let coarse = crate::pointer::coarse();
    let label = if language.is_empty() { "text" } else { language };
    let header = row()
        .h(if coarse { 44.0 } else { 32.0 })
        .w_full()
        .pl(16.0)
        .pr(4.0)
        .items_center()
        .justify_between()
        .child(text(label.to_owned()).font(if coarse { TEXT_TOUCH } else { TEXT_XS }).color(c.muted_foreground))
        .child(copy_button(t, IconActionSize::Sm, &format!("copy:{key}"), source.to_owned(), hooks, false));
    frame(t).fill(c.card).pb(12.0).child(header).child(code)
}
