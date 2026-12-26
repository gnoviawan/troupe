//! What every component of a card draws with: its place, its colours, its hooks and its limits.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openui_lang::{Element, Value};
use rune::{Color, El, row, text};
use theme::Tokens;

use super::buttons::Sending;
use super::{CardEdit, CardHooks, CardView, Float, Page, paint};
use crate::markdown::{Hooks, Live, render_markdown, table};
use crate::settings::Tone;
use crate::paint::readable;
use crate::pointer;
use crate::type_::{TEXT_SM, TEXT_XS, floored};

/// How many elements one card draws, counting each use of a shared one.
const MAX_ELEMENTS: usize = 1500;
/// How deep a card's containers nest.
const MAX_DEPTH: usize = 24;
/// How many rows one table draws.
pub(super) const MAX_ROWS: usize = 300;

/// Draws one card: what every component of it reads, and how much it may still draw.
pub(super) struct Pen<'a, S> {
    pub t: &'static Tokens,
    pub key: &'a str,
    pub program: &'a str,
    pub page: &'a Page,
    pub view: &'a CardView,
    pub streaming: bool,
    pub hooks: &'a Hooks<S>,
    pub cards: &'a CardHooks<S>,
    drawn: Cell<usize>,
    cut: Cell<bool>,
    /// The text colour on the coloured box being drawn, where the theme's own would not read.
    ink: Cell<Option<Color>>,
    /// The colour behind what draws now.
    ground: Cell<Color>,
    /// The form being drawn: its fields leave what they hold here, its buttons send it.
    pub sending: RefCell<Option<Rc<RefCell<Sending>>>>,
    floating: RefCell<Vec<El>>,
    /// What the card being drawn cites: each source's name and address.
    pub sources: RefCell<Vec<(String, String)>>,
}

/// `value` as text; a list, an object or a component has none.
pub(super) fn words(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        Value::Num(_) | Value::Bool(_) => value.to_json().to_string(),
        _ => String::new(),
    }
}

pub(super) fn string(e: &Element, prop: &str) -> String {
    e.props.get(prop).map(words).unwrap_or_default()
}

pub(super) fn list<'e>(e: &'e Element, prop: &str) -> &'e [Value] {
    match e.props.get(prop) {
        Some(Value::List(items)) => items,
        _ => &[],
    }
}

/// The elements named `name` in a list prop, with their places in it.
pub(super) fn elements<'e>(e: &'e Element, prop: &str, name: &str) -> Vec<&'e Element> {
    list(e, prop)
        .iter()
        .filter_map(|v| match v {
            Value::Element(item) if item.name == name => Some(&**item),
            _ => None,
        })
        .collect()
}

/// A cell's text in a GFM table: every character Markdown would read is escaped.
pub(super) fn cell(value: &Value) -> String {
    let shown = match value {
        Value::Element(e) => string(e, "text"),
        v => words(v),
    };
    let mut out = String::with_capacity(shown.len());
    for c in shown.trim().chars() {
        match c {
            '\r' => {}
            '\n' => out.push_str("<br>"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\\' | '|' | '*' | '_' | '`' | '[' | ']' | '~' | '!' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// A table to write as GFM: each column's heading and whether it holds numbers, and the cells,
/// already escaped.
pub(super) struct Grid {
    pub columns: Vec<(String, bool)>,
    pub rows: Vec<Vec<String>>,
}

impl Grid {
    /// The GFM source, and whether it left rows out. None without a column.
    fn source(&self) -> Option<(String, bool)> {
        if self.columns.is_empty() {
            return None;
        }
        let line = |cells: Vec<&str>| format!("| {} |\n", cells.join(" | "));
        let mut out = line(self.columns.iter().map(|(label, _)| label.as_str()).collect());
        out += &line(self.columns.iter().map(|(_, number)| if *number { "---:" } else { "---" }).collect());
        for row in self.rows.iter().take(MAX_ROWS) {
            out += &line((0..self.columns.len()).map(|n| row.get(n).map_or("", String::as_str)).collect());
        }
        Some((out, self.rows.len() > MAX_ROWS))
    }
}

/// `code` as a fence no line of it can close.
pub(in crate::markdown) fn fence(language: &str, code: &str) -> String {
    let language: String = language.chars().filter(|c| c.is_ascii_alphanumeric() || "_+#.-".contains(*c)).collect();
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest.max(2) + 1);
    format!("{ticks}{language}\n{code}\n{ticks}\n")
}

pub(super) fn tone(variant: &str) -> Tone {
    match variant {
        "success" => Tone::Success,
        "warning" => Tone::Warning,
        "error" | "danger" => Tone::Danger,
        _ => Tone::Info,
    }
}

/// How a thing on the page that can be pressed answers the pointer.
pub(super) fn washed(t: &Tokens, e: El) -> El {
    e.hover(t.colors.foreground.alpha(0.03)).press(t.colors.foreground.alpha(0.05))
}

/// `mark` centred on the first line of the 14 px text beside it.
pub(super) fn on_line(mark: El) -> El {
    row().h(floored(TEXT_SM).line_height).items_center().child(mark)
}

/// `e`, one line of words that can be pressed: a finger reaches 44 points of it, and nothing
/// around it moves.
pub(super) fn reached(e: El) -> El {
    if pointer::coarse() { e.py(10.0).my(-10.0) } else { e }
}

impl<'a, S: 'static> Pen<'a, S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        t: &'static Tokens,
        key: &'a str,
        program: &'a str,
        page: &'a Page,
        view: &'a CardView,
        streaming: bool,
        hooks: &'a Hooks<S>,
        cards: &'a CardHooks<S>,
    ) -> Pen<'a, S> {
        Pen { t, key, program, page, view, streaming, hooks, cards, drawn: Cell::default(), cut: Cell::default(), ink: Cell::default(), ground: Cell::new(t.colors.card), sending: RefCell::default(), floating: RefCell::default(), sources: RefCell::default() }
    }

    /// The colour of text here.
    pub fn fore(&self) -> Color {
        self.ink.get().unwrap_or(self.t.colors.foreground)
    }

    /// The colour of text that steps back.
    pub fn quiet(&self) -> Color {
        self.ink.get().unwrap_or(self.t.colors.muted_foreground)
    }

    /// The colour `name` as text here, moved in lightness where it would not read.
    pub fn text_ink(&self, name: &str) -> Option<Color> {
        Some(readable(paint::ink(self.t, name)?, self.ground.get()))
    }

    /// What `inside` draws on a box of the colour `name`, and that box's fill.
    pub fn on_ground<R>(&self, name: &str, inside: impl FnOnce() -> R) -> (R, Option<Color>) {
        let Some((fill, ink)) = paint::ground(self.t, name) else { return (inside(), None) };
        let under = self.ground.get();
        let before = (self.ink.replace(ink), self.ground.replace(under.mix(fill.alpha(1.0), fill.a)));
        let out = inside();
        self.ink.set(before.0);
        self.ground.set(before.1);
        (out, Some(fill))
    }

    /// Changes this card alone.
    pub fn edit(&self) -> impl Fn(&mut S, CardEdit) + Clone + 'static + use<S> {
        let (card, key) = (self.cards.card.clone(), self.key.to_owned());
        move |s: &mut S, edit: CardEdit| card(s, &key).apply(edit)
    }

    /// Whether the panel of the widget at `path` is open.
    pub fn floats(&self, path: &str) -> bool {
        self.view.float().is_some_and(|f| f.widget == path)
    }

    /// Opens the panel of the widget at `path`, or closes it.
    pub fn float(&self, path: &str, open: bool) -> impl Fn(&mut S) + Clone + 'static + use<S> {
        let edit = self.edit();
        let float = open.then(|| Float { widget: path.to_owned(), program: self.program.to_owned() });
        move |s: &mut S| edit(s, CardEdit::Float(float.clone()))
    }

    /// Draws something that opens a panel over the page.
    pub fn with_layer<R>(&self, build: impl FnOnce(&mut Vec<El>) -> R) -> R {
        build(&mut self.floating.borrow_mut())
    }

    /// The panels drawn, for the window.
    pub fn floating(&self) -> Vec<El> {
        self.floating.take()
    }

    /// Whether the card left something out to stay within its limits.
    pub fn cut(&self) -> bool {
        self.cut.get()
    }

    /// Notes that something was too much to draw.
    pub fn leave_out(&self) {
        self.cut.set(true);
    }

    /// `e` drawn at `path`, its place in the tree (`0.2.1`). None when it shows nothing.
    pub fn element(&self, e: &Element, path: &str) -> Option<El> {
        self.drawn.set(self.drawn.get() + 1);
        if self.drawn.get() > MAX_ELEMENTS || path.split('.').count() > MAX_DEPTH {
            self.cut.set(true);
            return None;
        }
        if self.page.tool { self.tool(e, path) } else { self.report(e, path) }
    }

    /// The key of what draws at `path`.
    pub fn keyed(&self, path: &str) -> String {
        format!("{}-{path}", self.key)
    }

    /// What drew, noting whether it left something out.
    pub fn within(&self, (drawn, cut): (El, bool)) -> El {
        self.cut.set(self.cut.get() || cut);
        drawn
    }

    pub fn table(&self, grid: &Grid, path: &str) -> Option<El> {
        let (src, cut) = grid.source()?;
        Some(self.within((table::framed(self.t, &src, &src, self.live(), self.hooks, &self.keyed(path)), cut)))
    }

    /// A finished fence or table inside the card: nothing left to parse, its actions inert
    /// while the reply streams.
    pub fn live(&self) -> Live {
        Live { parse: false, fade: self.streaming }
    }

    pub fn markdown(&self, src: String, path: &str) -> El {
        self.markdown_with(src, path, self.hooks)
    }

    pub fn markdown_with(&self, src: String, path: &str, hooks: &Hooks<S>) -> El {
        let hooks = Hooks { formulas: true, ..hooks.clone() };
        render_markdown(self.t, &self.keyed(path), src, self.live(), self.streaming, &hooks)
    }

    /// A child: an element, or bare text.
    pub fn value(&self, value: &Value, path: &str) -> Option<El> {
        match value {
            Value::Element(e) => self.element(e, path),
            v => Some(words(v)).filter(|w| !w.is_empty()).map(|w| text(w).font(floored(TEXT_SM)).color(self.fore()).wrap().selectable(true)),
        }
    }

    /// A short label with `mark` before it.
    pub fn pill(&self, label: &str, mark: Option<El>) -> El {
        let c = &self.t.colors;
        // A long label wraps inside its card, so the ends are not full pills.
        let out = row().shrink().max_w_full().gap(6.0).px(8.0).py(2.0).radius(10.0).items_center().fill(c.muted).children(mark);
        out.child(text(label.to_owned()).font(floored(TEXT_XS)).color(c.foreground).wrap().shrink())
    }

    /// What names a widget's pick: the statement it was written as, which holds while the reply
    /// still grows around it, else its place.
    pub fn widget(&self, e: &Element, path: &str) -> String {
        e.statement.clone().unwrap_or_else(|| path.to_owned())
    }

    pub fn picks(&self, widget: String, toggles: bool, open: Option<usize>) -> impl Fn(&mut S, usize) + Clone + 'static + use<S> {
        let edit = self.edit();
        move |s: &mut S, i: usize| {
            let item = if toggles && open == Some(i) { None } else { Some(i) };
            edit(s, CardEdit::Open { widget: widget.clone(), item });
        }
    }
}
