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
/// HTML show nothing, as `innerText` reads them.
#[must_use]
pub fn rendered_text(raw: &str) -> Rendered {
    let src = agent_prose(raw, false);
    let mut out = Out::default();
    let mut depth = 0usize;
    let (mut top_blocks, mut code_blocks, mut in_code, mut in_image) = (0usize, 0usize, 0usize, 0usize);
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
                    Tag::TableCell => out.cell(),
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
                    TagEnd::TableCell => {}
                    TagEnd::Heading(_) | TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item | TagEnd::Table | TagEnd::TableHead | TagEnd::TableRow | TagEnd::HtmlBlock => out.block(1),
                    _ => {}
                }
            }
            Event::Text(t) | Event::Code(t) if in_image == 0 => {
                if in_code == 0 && !t.trim().is_empty() {
                    outside_code = true;
                }
                out.push(&t, in_code > 0);
            }
            Event::SoftBreak if in_image == 0 => out.push(" ", false),
            Event::HardBreak if in_image == 0 => out.push("\n", true),
            Event::InlineHtml(html) if in_image == 0 && html_break(&html) => out.push("\n", true),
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
}

impl Out {
    fn block(&mut self, breaks: usize) {
        self.breaks = self.breaks.max(breaks);
        self.cell = false;
    }

    /// A table cell after the first in its row starts after a tab.
    fn cell(&mut self) {
        if self.cell {
            self.flush();
            self.text.push('\t');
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

/// A raw `<br>` tag in its spellings (`<br>`, `<br/>`, `<br />`): in the shown HTML it is a
/// line break, as a hard break is.
fn html_break(html: &str) -> bool {
    html.trim()
        .strip_prefix('<')
        .map(|tag| tag.split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or(""))
        .is_some_and(|tag| tag.eq_ignore_ascii_case("br"))
}
