//! A reply as the reader sees it: the text the rendered bubble shows (`innerText`), with no
//! Markdown syntax and no `termul-plan` fence, and whether the whole reply is one code block.
//! `messageExcerpt` saves this, not the Markdown source, when a whole message goes to Notes.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::fences::agent_prose;

/// What a whole message saves as an excerpt: its shown text and whether it is code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    /// The message is one code block and nothing else (`isCode`).
    pub is_code: bool,
}

/// `raw` (a settled reply as the store holds it) as the bubble shows it. Paragraphs end in a
/// blank line, other blocks (headings, list items, code, table rows, quotes) on their own
/// line, table cells split by a tab, soft breaks as a space; link text stays, images and raw
/// HTML shows nothing but a `<br>` line break, as `innerText` reads them.
#[must_use]
pub fn rendered_text(raw: &str) -> Rendered {
    rendered_text_with_cell_breaks(raw, None)
}

/// `rendered_text` with a table cell's line breaks behind `CELL_BREAK`, so the table extraction
/// can tell them apart from the ends of its rows.
pub(super) fn rendered_table_text(raw: &str) -> Rendered {
    rendered_text_with_cell_breaks(raw, Some(CELL_BREAK))
}

/// One table cell's line break while the table is extracted: a private-use sentinel the row
/// split survives, replaced with a newline once the cell is its own string.
pub(super) const CELL_BREAK: char = '\u{f0000}';

/// The table extraction's cell boundary: a private-use sentinel, not a tab, so an empty edge
/// cell survives trimming and a tab in the cell's own text stays inside its cell.
pub(super) const CELL_SPLIT: char = '\u{f0001}';

/// The start of a table row while the table is extracted: a private-use sentinel before its
/// first cell, so a row whose cells are all empty still has a line of its own.
pub(super) const CELL_ROW: char = '\u{f0002}';

fn rendered_text_with_cell_breaks(raw: &str, cell_break: Option<char>) -> Rendered {
    let src = agent_prose(raw, false);
    let mut out = Out { cell_sep: if cell_break.is_some() { CELL_SPLIT } else { '\t' }, row_mark: cell_break.map(|_| CELL_ROW), ..Out::default() };
    let mut depth = 0usize;
    let (mut top_blocks, mut code_blocks, mut in_code, mut in_image, mut in_cell) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut outside_code = false;
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(&src, options) {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    top_blocks += 1;
                }
                depth += 1;
                match tag {
                    Tag::Paragraph => out.block(2),
                    Tag::CodeBlock(_) => {
                        out.block(1);
                        in_code += 1;
                        if depth == 1 {
                            code_blocks += 1;
                        }
                    }
                    Tag::TableCell => {
                        in_cell += 1;
                        out.cell();
                    }
                    Tag::Image { .. } => in_image += 1,
                    Tag::Heading { .. } | Tag::BlockQuote(_) | Tag::List(_) | Tag::Item | Tag::Table(_) | Tag::TableHead | Tag::TableRow | Tag::HtmlBlock => out.block(1),
                    _ => {}
                }
            }
            Event::End(tag) => {
                depth = depth.saturating_sub(1);
                match tag {
                    TagEnd::Paragraph => out.block(2),
                    TagEnd::CodeBlock => {
                        in_code = in_code.saturating_sub(1);
                        out.trim_line_end();
                        out.block(1);
                    }
                    TagEnd::Image => in_image = in_image.saturating_sub(1),
                    TagEnd::TableCell => in_cell = in_cell.saturating_sub(1),
                    TagEnd::Heading(_) | TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item | TagEnd::Table | TagEnd::TableHead | TagEnd::TableRow | TagEnd::HtmlBlock => out.block(1),
                    _ => {}
                }
            }
            Event::Text(t) | Event::Code(t) if in_image == 0 => {
                if in_code == 0 && !t.trim().is_empty() {
                    outside_code = true;
                }
                match cell_break {
                    // A newline in a cell's own text (`&#10;`) stays in its cell. Streamdown's
                    // `textContent` keeps it there. A raw newline would end the row and drop
                    // the cells after it (#2479).
                    Some(break_) if in_cell > 0 && t.contains('\n') => out.push(&t.replace('\n', &break_.to_string()), in_code > 0),
                    _ => out.push(&t, in_code > 0),
                }
            }
            Event::SoftBreak if in_image == 0 => out.push(" ", false),
            Event::HardBreak if in_image == 0 => line_break(&mut out, in_cell > 0, cell_break),
            Event::InlineHtml(html) if in_image == 0 && html_break(&html) => line_break(&mut out, in_cell > 0, cell_break),
            Event::Rule => out.block(1),
            _ => {}
        }
    }
    let text = out.text.trim().to_owned();
    let is_code = !text.is_empty() && top_blocks == 1 && code_blocks == 1 && !outside_code;
    Rendered { text, is_code }
}

/// The text so far and the line breaks the next text owes (the larger of two block edges).
#[derive(Default)]
struct Out {
    text: String,
    breaks: usize,
    cell: bool,
    cell_sep: char,
    /// Table extraction's row sentinel, written before a row's first cell.
    row_mark: Option<char>,
}

impl Out {
    fn block(&mut self, breaks: usize) {
        self.breaks = self.breaks.max(breaks);
        self.cell = false;
    }

    /// A table cell after the first in its row starts after a tab; while a table is
    /// extracted, the first starts after the row sentinel.
    fn cell(&mut self) {
        if self.cell {
            self.flush();
            self.text.push(self.cell_sep);
        } else if let Some(mark) = self.row_mark {
            self.flush();
            self.text.push(mark);
        }
        self.cell = true;
    }

    /// Writes the line breaks owed so far.
    fn flush(&mut self) {
        if !self.text.is_empty() {
            for _ in 0..self.breaks {
                self.text.push('\n');
            }
        }
        self.breaks = 0;
    }

    /// Prose collapses the spaces that start a line, as `innerText` does; code keeps them.
    fn push(&mut self, s: &str, keep_spaces: bool) {
        let line_start = self.breaks > 0 || self.text.is_empty() || self.text.ends_with('\n');
        let s = if line_start && !keep_spaces { s.trim_start_matches([' ', '\t']) } else { s };
        if s.is_empty() {
            return;
        }
        self.flush();
        self.text.push_str(s);
    }

    fn trim_line_end(&mut self) {
        while self.text.ends_with('\n') {
            self.text.pop();
        }
    }
}

/// A hard line break, or a cell's sentinel while a table is extracted.
fn line_break(out: &mut Out, in_cell: bool, cell_break: Option<char>) {
    match (in_cell, cell_break) {
        (true, Some(break_)) => out.push(&break_.to_string(), true),
        _ => out.push("\n", true),
    }
}

/// A raw `<br>` tag in its spellings (`<br>`, `<br/>`, `<br />`): in the shown HTML it is a
/// line break, as a hard break is.
fn html_break(html: &str) -> bool {
    html.trim()
        .strip_prefix('<')
        .map(|tag| tag.split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or(""))
        .is_some_and(|tag| tag.eq_ignore_ascii_case("br"))
}
