//! Draws a card's element tree in Troupe's components.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openui_lang::{Element, Value};
use rune::{Color, El, col, el, icon, row, text};
use theme::Tokens;

use super::buttons::Sending;
use super::{CardEdit, CardHooks, CardView, Float, Page, chart, paint};
use crate::base::accordion::{Accordion, AccordionItem};
use crate::base::separator::{Orientation, separator};
use crate::markdown::{Hooks, Live, render_markdown, table};
use crate::paint::PILL;
use crate::settings::{Tone, tone_look};
use crate::type_::{TEXT_SM, TEXT_SM_SEMIBOLD, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TITLE, TITLE_LG, sans};
use crate::{Segmented, pointer};

/// How many elements one card draws, counting each use of a shared one.
const MAX_ELEMENTS: usize = 1500;
/// How deep a card's containers nest.
const MAX_DEPTH: usize = 24;
/// How many rows one table draws.
const MAX_ROWS: usize = 300;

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
    /// The form being drawn: its fields leave what they hold here, its buttons send it.
    pub sending: RefCell<Option<Rc<RefCell<Sending>>>>,
    floating: RefCell<Vec<El>>,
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

/// Whether a row shares its width among elements like this one; the rest keep their own width.
fn fills(value: &Value) -> bool {
    matches!(value, Value::Element(e) if !matches!(e.name.as_str(), "Tag" | "TagBlock" | "TextContent" | "Separator"))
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

/// A report's `Table`, written column by column.
fn by_column(e: &Element) -> Grid {
    let columns = elements(e, "columns", "Col");
    let rows = columns.iter().map(|c| list(c, "data").len()).max().unwrap_or(0).min(MAX_ROWS + 1);
    Grid {
        rows: (0..rows).map(|n| columns.iter().map(|c| list(c, "data").get(n).map(cell).unwrap_or_default()).collect()).collect(),
        columns: columns.iter().map(|c| (c.props.get("label").map(cell).unwrap_or_default(), string(c, "type") == "number")).collect(),
    }
}

/// `code` as a fence no line of it can close.
pub(super) fn fence(language: &str, code: &str) -> String {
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
        Pen { t, key, program, page, view, streaming, hooks, cards, drawn: Cell::default(), cut: Cell::default(), ink: Cell::default(), sending: RefCell::default(), floating: RefCell::default() }
    }

    /// The colour of text here.
    pub fn fore(&self) -> Color {
        self.ink.get().unwrap_or(self.t.colors.foreground)
    }

    /// The colour of text that steps back.
    pub fn quiet(&self) -> Color {
        self.ink.get().unwrap_or(self.t.colors.muted_foreground)
    }

    /// What `inside` draws on a box of the colour `name`, and that box's fill.
    pub fn on_ground<R>(&self, name: &str, inside: impl FnOnce() -> R) -> (R, Option<Color>) {
        let Some((fill, ink)) = paint::ground(self.t, name) else { return (inside(), None) };
        let before = self.ink.replace(ink);
        let out = inside();
        self.ink.set(before);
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

    /// One of a report's components.
    fn report(&self, e: &Element, path: &str) -> Option<El> {
        let t = self.t;
        let c = &t.colors;
        let el = match e.name.as_str() {
            "Stack" => self.flow(e, path, 12.0),
            "Card" => {
                let body = self.flow(e, path, 12.0);
                match string(e, "variant").as_str() {
                    "clear" => body,
                    "sunk" => body.padding(12.0).radius(12.0).fill(c.muted.alpha(0.4)),
                    _ => body.padding(16.0).radius(12.0).fill(c.card).border(1.0, c.border),
                }
            }
            "CardHeader" => self.header(e),
            "TextContent" => self.text_content(e),
            "MarkDownRenderer" => self.markdown(string(e, "textMarkdown"), path),
            "CodeBlock" => self.markdown(fence(&string(e, "language"), &string(e, "codeString")), path),
            "Callout" => {
                if matches!(e.props.get("visible"), Some(Value::Bool(false))) {
                    return None;
                }
                self.callout(e)
            }
            "Table" => self.table(&by_column(e), path)?,
            "BarChart" | "LineChart" => self.within(chart::view(t, &self.keyed(path), e)?),
            "Tabs" => self.tabs(e, path)?,
            "Accordion" => self.accordion(e, path),
            "Steps" => self.steps(e),
            "Separator" => separator(t, Orientation::Horizontal),
            "TagBlock" => row().w_full().gap(6.0).flex_wrap().children(list(e, "tags").iter().filter_map(|tag| match tag {
                Value::Element(tag) if tag.name == "Tag" => Some(self.tag(&string(tag, "text"), &string(tag, "variant"))),
                tag => Some(words(tag)).filter(|w| !w.is_empty()).map(|w| self.tag(&w, "neutral")),
            })),
            // In a row of its own, so a column does not stretch it.
            "Tag" => row().w_full().min_w(0.0).child(self.tag(&string(e, "text"), &string(e, "variant"))),
            _ => return None,
        };
        Some(el)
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
        render_markdown(self.t, &self.keyed(path), src, self.live(), self.streaming, hooks)
    }

    /// A child: an element, or bare text.
    pub fn value(&self, value: &Value, path: &str) -> Option<El> {
        match value {
            Value::Element(e) => self.element(e, path),
            v => Some(words(v)).filter(|w| !w.is_empty()).map(|w| text(w).font(TEXT_SM).color(self.fore()).wrap().selectable(true)),
        }
    }

    fn children(&self, values: &[Value], path: &str) -> Vec<El> {
        values.iter().enumerate().filter_map(|(n, v)| Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}")))).collect()
    }

    fn column(&self, values: &[Value], path: &str) -> El {
        col().w_full().min_w(0.0).gap(12.0).children(self.children(values, path))
    }

    /// `Stack` and `Card` lay their children out. A row always wraps: the chat column is narrow,
    /// and on a phone its cards sit one above the other.
    fn flow(&self, e: &Element, path: &str, default_gap: f32) -> El {
        let gap = match string(e, "gap").as_str() {
            "none" => 0.0,
            "xs" => 4.0,
            "s" => 8.0,
            "m" => 12.0,
            "l" => 16.0,
            "xl" => 24.0,
            _ => default_gap,
        };
        let values = list(e, "children");
        let across = string(e, "direction") == "row";
        let mut out = if across {
            let share = |(n, v): (usize, &Value)| {
                let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
                Some(if fills(v) { child.grow(1.0).flex_basis(160.0).min_w(0.0) } else { child.max_w_full() })
            };
            row().flex_wrap().children(values.iter().enumerate().filter_map(share))
        } else {
            col().children(self.children(values, path))
        };
        out = out.w_full().min_w(0.0).gap(gap);
        out = match string(e, "align").as_str() {
            "start" => out.items_start(),
            "center" => out.items_center(),
            "end" => out.items_end(),
            _ => out.items_stretch(),
        };
        match string(e, "justify").as_str() {
            "center" => out.justify_center(),
            "end" => out.justify_end(),
            "between" => out.justify_between(),
            _ => out,
        }
    }

    fn header(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let mut out = col().w_full().min_w(0.0).gap(2.0);
        let (title, subtitle) = (string(e, "title"), string(e, "subtitle"));
        if !title.is_empty() {
            out = out.child(text(title).font(TITLE).color(c.foreground).wrap().selectable(true).role("heading"));
        }
        if !subtitle.is_empty() {
            out = out.child(text(subtitle).font(TEXT_SM).color(c.muted_foreground).wrap().selectable(true));
        }
        out
    }

    fn text_content(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let (font, ink) = match string(e, "size").as_str() {
            "small" => (TEXT_XS, c.muted_foreground),
            "small-heavy" => (TEXT_XS_MEDIUM, c.foreground),
            "large" => (sans(18.0, 400.0, 28.0), c.foreground),
            "large-heavy" => (TITLE_LG, c.foreground),
            _ => (TEXT_SM, c.foreground),
        };
        text(string(e, "text")).font(font).color(ink).wrap().selectable(true)
    }

    fn callout(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let (glyph, ink, edge, wash) = tone_look(self.t, tone(&string(e, "variant")));
        let mut words = col().grow(1.0).min_w(0.0).gap(2.0);
        for (line, font, ink) in [(string(e, "title"), TEXT_SM_SEMIBOLD, c.foreground), (string(e, "description"), TEXT_SM, c.secondary_foreground)] {
            if !line.is_empty() {
                words = words.child(text(line).font(font).color(ink).wrap().selectable(true));
            }
        }
        row()
            .role("note")
            .w_full()
            .gap(10.0)
            .px(12.0)
            .py(10.0)
            .radius(8.0)
            .border(1.0, edge)
            .fill(wash)
            .items_start()
            .child(icon(glyph, 14.0).color(ink).mt(3.0).a11y_hidden())
            .child(words)
    }

    pub fn tag(&self, label: &str, variant: &str) -> El {
        let ink = match variant {
            "info" => Some(self.t.colors.primary),
            "success" | "warning" | "danger" => Some(tone_look(self.t, tone(variant)).1),
            _ => None,
        };
        self.pill(label, ink.map(|ink| el().size(6.0, 6.0).radius(PILL).fill(ink).a11y_hidden()))
    }

    /// A short label with `mark` before it.
    pub fn pill(&self, label: &str, mark: Option<El>) -> El {
        let c = &self.t.colors;
        // A long label wraps inside its card, so the ends are not full pills.
        let out = row().shrink().max_w_full().gap(6.0).px(8.0).py(2.0).radius(10.0).items_center().fill(c.muted).children(mark);
        out.child(text(label.to_owned()).font(TEXT_XS).color(c.foreground).wrap().shrink())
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

    fn tabs(&self, e: &Element, path: &str) -> Option<El> {
        let items = elements(e, "items", "TabItem");
        let last = items.len().checked_sub(1)?;
        let widget = self.widget(e, path);
        let active = self.view.pick(&widget, Some(0)).unwrap_or(0).min(last);
        let names: Vec<String> = items.iter().map(|i| string(i, "trigger")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut strip = Segmented::new("Tabs", &names, active);
        if pointer::coarse() {
            strip = strip.touch(TEXT_TOUCH_MEDIUM);
        }
        let strip = strip.build(self.t, &format!("{}-{path}-tab", self.key), false, self.picks(widget, false, Some(active)));
        let panel = self.column(list(items[active], "content"), &format!("{path}.{active}"));
        Some(
            col()
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .child(row().w_full().min_w(0.0).scroll_x().child(row().child(strip)))
                .child(panel.key(format!("panel{active}")).role("tabpanel")),
        )
    }

    fn accordion(&self, e: &Element, path: &str) -> El {
        let widget = self.widget(e, path);
        let open = self.view.pick(&widget, None);
        let items = elements(e, "items", "AccordionItem")
            .into_iter()
            .enumerate()
            .map(|(n, item)| {
                let body = if open == Some(n) { self.column(list(item, "content"), &format!("{path}.{n}")) } else { el() };
                AccordionItem::holding(string(item, "trigger"), body).open(open == Some(n))
            })
            .collect();
        Accordion::new(items).build(self.t, &format!("{}-{path}-section", self.key), self.picks(widget, true, open))
    }

    fn steps(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let steps = elements(e, "items", "StepsItem").into_iter().enumerate().map(|(n, step)| {
            let number = row().size(20.0, 20.0).center().radius(PILL).fill(c.muted).child(text((n + 1).to_string()).font(TEXT_XS_MEDIUM).color(c.foreground));
            let words = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(string(step, "title")).font(TEXT_SM_SEMIBOLD).color(c.foreground).wrap().selectable(true))
                .child(text(string(step, "details")).font(TEXT_SM).color(c.muted_foreground).wrap().selectable(true));
            row().key(format!("{n}")).role("listitem").w_full().gap(10.0).items_start().child(number).child(words)
        });
        col().role("list").w_full().gap(12.0).children(steps)
    }
}
