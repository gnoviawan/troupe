//! The words of a page, line by line: only its main part, without menus, forms,
//! side columns and what is hidden. Nothing of the page is run or loaded.

use std::sync::LazyLock;

use dom_query::{Document, NodeRef};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::ParseOpts;
use regex::Regex;

use super::look::Patience;

/// All lines together. What stands after that is not looked at.
const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Less than this, in letters and digits, is no page a person would read.
pub(super) const LITTLE: usize = 50;

/// Never a part of what a page says.
const SKIPPED: [&str; 31] = [
    "script", "style", "noscript", "template", "nav", "aside", "button", "select", "option",
    "input", "textarea", "label", "iframe", "object", "embed", "svg", "math", "canvas", "video",
    "audio", "picture", "time", "head", "dialog", "menu", "map", "progress", "meter",
    // Crossed out: the price of last week.
    "del", "s", "strike",
];
const SKIPPED_ROLES: [&str; 13] = [
    "navigation",
    "banner",
    "contentinfo",
    "search",
    "complementary",
    "dialog",
    "alertdialog",
    "menu",
    "menubar",
    "status",
    "timer",
    "marquee",
    "log",
];
/// What a cookie notice is named after, and how long one is at most.
const COOKIES: [&str; 2] = ["cookie", "consent"];
const NOTICE_BYTES: usize = 2_000;
const NOTICE_NODES: usize = 500;
/// How far up an article is looked for.
const ABOVE: usize = 50;
/// Runs on in the same line. Every other element begins a new one.
const INLINE: [&str; 24] = [
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "data", "dfn", "em", "font", "i", "ins", "kbd",
    "mark", "q", "small", "span", "strong", "sub", "sup", "u", "var", "wbr",
];

/// What is read of a page before it is looked at how long that took.
const PIECE_BYTES: usize = 4096;
/// Tags that a browser opens again in each paragraph after one that was not
/// closed. A small page can grow to many gigabytes that way.
static REOPENED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<(/?)(?:(s|strike)|a|b|big|code|em|font|i|nobr|small|strong|tt|u)([\s/>])")
        .expect("a fixed pattern")
});

/// `html` as a tree, or `None` when it takes too long.
pub(super) fn parse(html: &str, patience: &Patience) -> Option<Document> {
    let html = REOPENED.replace_all(html, |found: &regex::Captures| {
        let name = if found.get(2).is_some() {
            "del"
        } else {
            "span"
        };
        format!("<{}{name}{}", &found[1], &found[3])
    });
    let mut parser = html5ever::parse_document(Document::default(), ParseOpts::default());
    let mut rest: &str = &html;
    while !rest.is_empty() {
        let mut end = rest.len().min(PIECE_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, after) = rest.split_at(end);
        parser.process(StrTendril::from(piece));
        rest = after;
        if patience.is_over() {
            return None;
        }
    }
    Some(parser.finish())
}

/// The lines of the main part of `page`.
pub(super) fn lines(page: &Document, patience: &Patience) -> Vec<String> {
    for main in ["main", "[role=\"main\"]", "article"] {
        let found = page.select(main);
        if let [one] = found.nodes() {
            let lines = lines_of(*one, true, patience);
            if letters(&lines) >= LITTLE {
                return lines;
            }
        }
    }
    let body = page.body();
    body.map(|body| lines_of(body, false, patience))
        .unwrap_or_default()
}

/// How many letters and digits `lines` have.
pub(super) fn letters(lines: &[String]) -> usize {
    let chars = lines.iter().flat_map(|line| line.chars());
    chars.filter(|c| c.is_alphanumeric()).count()
}

/// Whether the page asks for a password.
pub(super) fn asks_password(page: &Document) -> bool {
    page.select("input[type=\"password\"]").exists()
}

enum Step<'a> {
    Into(NodeRef<'a>),
    /// The element that began a line is over.
    End,
}

/// With a stack of its own: a page may be nested as deep as it likes.
fn lines_of(root: NodeRef<'_>, is_main: bool, patience: &Patience) -> Vec<String> {
    let mut out = Lines::default();
    let mut steps: Vec<Step> = root.children_it(true).map(Step::Into).collect();
    while let Some(step) = steps.pop() {
        if out.bytes >= MAX_TEXT_BYTES || patience.is_over() {
            break;
        }
        let node = match step {
            Step::Into(node) => node,
            Step::End => {
                out.end();
                continue;
            }
        };
        if node.is_text() {
            out.say(&node.text());
            continue;
        }
        let Some(name) = node.node_name() else {
            continue;
        };
        let name: &str = &name;
        // The head and the foot of the whole page, not those of its article.
        let is_frame = matches!(name, "header" | "footer") && !is_main && !is_in_article(&node);
        if SKIPPED.contains(&name) || is_frame || is_hidden(&node) {
            continue;
        }
        if name == "sup" {
            out.raise(&node.text());
            continue;
        }
        if !INLINE.contains(&name) {
            out.end();
            steps.push(Step::End);
        }
        steps.extend(node.children_it(true).map(Step::Into));
    }
    out.end();
    out.lines
}

fn is_in_article(node: &NodeRef<'_>) -> bool {
    let mut above = node.ancestors_it(Some(ABOVE));
    above.any(|node| {
        node.node_name()
            .is_some_and(|name| matches!(&*name, "article" | "section" | "main"))
    })
}

fn is_hidden(node: &NodeRef<'_>) -> bool {
    let has = |name: &str, words: &[&str]| {
        node.attr(name).is_some_and(|value| {
            let value = value.to_ascii_lowercase();
            words.iter().any(|word| value.contains(word))
        })
    };
    node.has_attr("hidden")
        || node
            .attr("aria-hidden")
            .is_some_and(|value| &*value == "true")
        || node
            .attr("role")
            .is_some_and(|role| SKIPPED_ROLES.contains(&&*role))
        || has(
            "style",
            &[
                "display:none",
                "display: none",
                "visibility:hidden",
                "visibility: hidden",
            ],
        )
        || is_crossed_out(node)
        // The page itself may be named after the notice on it.
        || ((has("id", &COOKIES) || has("class", &COOKIES)) && is_short(node))
}

/// By its own style, as `del` is by its name. What a style sheet says is not read.
fn is_crossed_out(node: &NodeRef<'_>) -> bool {
    let style = node.attr("style");
    let class = node.attr("class");
    style.is_some_and(|style| style.to_ascii_lowercase().contains("line-through"))
        || class.is_some_and(|class| class.split_whitespace().any(|name| name == "line-through"))
}

fn is_short(node: &NodeRef<'_>) -> bool {
    let (mut nodes, mut bytes) = (0, 0);
    for node in node.descendants_it() {
        nodes += 1;
        if node.is_text() {
            bytes += node.text().len();
        }
        if nodes > NOTICE_NODES || bytes > NOTICE_BYTES {
            return false;
        }
    }
    true
}

#[derive(Default)]
struct Lines {
    lines: Vec<String>,
    line: String,
    bytes: usize,
}

impl Lines {
    /// Adds `text`; any white space in it is one space.
    fn say(&mut self, text: &str) {
        for c in text.chars() {
            if !c.is_whitespace() {
                self.line.push(c);
            } else if !self.line.is_empty() && !self.line.ends_with(' ') {
                self.line.push(' ');
            }
        }
    }

    /// "12" with a raised "99" is a price of 12.99 and not of 1,299.
    fn raise(&mut self, text: &str) {
        let text = text.trim();
        let is_cents = text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit());
        if is_cents && self.line.ends_with(|c: char| c.is_ascii_digit()) {
            self.line.push('.');
        } else {
            self.say(" ");
        }
        self.say(text);
    }

    fn end(&mut self) {
        let line = std::mem::take(&mut self.line);
        let line = line.trim();
        if !line.contains(char::is_alphanumeric) {
            return;
        }
        let mut end = line
            .len()
            .min(MAX_TEXT_BYTES - self.bytes.min(MAX_TEXT_BYTES));
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        self.bytes += line.len();
        if end > 0 {
            self.lines.push(line[..end].to_string());
        }
    }
}
