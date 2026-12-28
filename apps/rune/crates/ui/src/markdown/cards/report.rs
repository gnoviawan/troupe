//! Draws a report's components: the names of OpenUI's standard library, its page and its chat
//! lists together, in Troupe's look. What it shares with a tool's list draws from the same code.

use std::cell::RefCell;
use std::rc::Rc;

use openui_lang::{Element, Map, Value};
use rune::{El, TextStyle, col, el, icon, row, text};

use super::buttons::Sending;
use super::draw::{Grid, MAX_ROWS, Pen, cell, elements, fence, list, on_line, string, tone, words};
use super::tool::opened;
use super::{CardEdit, Slot, chart, glyph, paint};
use crate::base::accordion::{Accordion, AccordionItem};
use crate::base::separator::{Orientation, separator};
use crate::markdown::{Hooks, LinkTarget};
use crate::overlay::dialog::Dialog;
use crate::paint::PILL;
use crate::settings::tone_look;
use crate::type_::{TEXT_SM, TEXT_SM_SEMIBOLD, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TITLE, TITLE_LG, floored, sans};
use crate::{Segmented, pointer};

/// The least a cell of a table that holds components is wide.
const CELL_W: f32 = 112.0;

/// `e` as the tool's component `name`, with `props` over its own.
pub(super) fn recast(e: &Element, name: &str, props: impl IntoIterator<Item = (&'static str, Value)>) -> Element {
    let mut out = e.clone();
    out.name = name.to_owned();
    out.props.extend(props.into_iter().map(|(k, v)| (k.to_owned(), v)));
    out
}

pub(super) fn word(s: impl Into<String>) -> Value {
    Value::Str(s.into())
}

/// The component in a prop.
pub(super) fn inner<'e>(e: &'e Element, prop: &str) -> Option<&'e Element> {
    match e.props.get(prop) {
        Some(Value::Element(inner)) => Some(inner),
        _ => None,
    }
}

/// The objects in a list prop.
pub(super) fn maps<'e>(e: &'e Element, prop: &str) -> Vec<&'e Map> {
    list(e, prop)
        .iter()
        .filter_map(|v| match v {
            Value::Map(m) => Some(m),
            _ => None,
        })
        .collect()
}

pub(super) fn word_of(m: &Map, key: &str) -> String {
    m.get(key).map(words).unwrap_or_default()
}

/// Whether a row shares its width among elements like this one; the rest keep their own width.
fn fills(value: &Value) -> bool {
    matches!(value, Value::Element(e) if !matches!(e.name.as_str(), "Tag" | "TagBlock" | "TextContent" | "Separator" | "Button" | "Buttons" | "IconButton" | "Icon" | "Label"))
}

/// A `Table`, written column by column.
fn by_column(e: &Element) -> Grid {
    let columns = elements(e, "columns", "Col");
    let rows = columns.iter().map(|c| list(c, "data").len()).max().unwrap_or(0).min(MAX_ROWS + 1);
    Grid {
        rows: (0..rows).map(|n| columns.iter().map(|c| list(c, "data").get(n).map(cell).unwrap_or_default()).collect()).collect(),
        columns: columns.iter().map(|c| (c.props.get("label").map(cell).unwrap_or_default(), string(c, "type") == "number")).collect(),
    }
}

/// Whether a cell holds something to draw, rather than words or a tag's.
pub(super) fn is_drawn(value: &Value) -> bool {
    match value {
        Value::Element(e) => !matches!(e.name.as_str(), "TextContent"),
        Value::List(items) => items.iter().any(is_drawn),
        _ => false,
    }
}

/// `text` with each `[n]` that names one of `sources` made a link to it.
fn cited(text: &str, sources: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(']').unwrap_or(0);
        let number = rest.get(1..end).and_then(|n| n.parse::<usize>().ok());
        let source = number.and_then(|n| sources.get(n.checked_sub(1)?));
        match source {
            // `[1](…)` is a link already.
            Some((_, url)) if !rest[end + 1..].starts_with('(') && super::is_web(url) => {
                out.push_str(&format!("[\\[{}\\]](<{}>)", &rest[1..end], url.replace(['<', '>', '\n'], "")));
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('[');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// About how wide `words` are in a table's cell, its padding included.
fn text_width(words: &str) -> f32 {
    words.chars().count() as f32 * 9.0 + 16.0
}

/// About how wide a cell with `value` is, so a column of short numbers leaves its room to the
/// others and a button at the end of a row stays in sight on a phone.
fn cell_width(value: &Value) -> f32 {
    match value {
        Value::Element(_) | Value::List(_) => CELL_W,
        value => text_width(&words(value)),
    }
}

impl<S: 'static> Pen<'_, S> {
    /// One of a report's components.
    pub(super) fn report(&self, e: &Element, path: &str) -> Option<El> {
        let t = self.t;
        let el = match e.name.as_str() {
            "Stack" => self.flow(e, path, 12.0),
            "Card" => self.card(e, path),
            "CardHeader" => self.header(&string(e, "title"), &string(e, "subtitle"), TITLE),
            "InlineHeader" => self.header(&string(e, "heading"), &string(e, "description"), TEXT_SM_SEMIBOLD),
            "TextContent" => self.text_content(e, path),
            "MarkDownRenderer" => {
                let body = self.markdown(self.with_sources(&string(e, "textMarkdown")), path);
                match string(e, "variant").as_str() {
                    look @ ("card" | "sunk") => self.framed(col().w_full().min_w(0.0).child(body), look, 12.0),
                    _ => body,
                }
            }
            "CodeBlock" => self.markdown(fence(&string(e, "language"), &string(e, "codeString")), path),
            "Callout" | "TextCallout" => {
                if e.props.contains_key("visible") && !self.truth(e, "visible") {
                    return None;
                }
                self.callout(e, path)
            }
            "Image" | "ImageBlock" => self.image(&string(e, "src"), string(e, "alt"), None, 12.0, true, path),
            "ImageGallery" => self.gallery(e, path)?,
            "Table" => self.sheet_or_table(e, path)?,
            "EditableTable" => self.editable(e, path)?,
            "BarChart" | "LineChart" | "AreaChart" | "HorizontalBarChart" | "RadarChart" | "PieChart" | "RadialChart" | "SingleStackedBarChart" | "ScatterChart" => {
                self.within(chart::view(t, &self.keyed(path), e)?)
            }
            "Tabs" => self.tabs(e, path)?,
            "Accordion" => self.accordion(e, path),
            "SectionBlock" => self.sections(e, path),
            "Steps" => self.steps(e, path),
            "Carousel" => self.slides(e, path),
            "Modal" => return self.dialog(e, path),
            "Separator" if string(e, "orientation") == "vertical" => separator(t, Orientation::Vertical).h(20.0),
            "Separator" => separator(t, Orientation::Horizontal),
            "TagBlock" => row().w_full().min_w(0.0).gap(6.0).flex_wrap().children(opened(list(e, "tags")).into_iter().filter_map(|tag| match tag {
                Value::Element(tag) if tag.name == "Tag" => Some(self.tag(tag)),
                tag => Some(words(tag)).filter(|w| !w.is_empty()).map(|w| self.pill(&w, None)),
            })),
            // In a row of its own, so a column does not stretch it.
            "Tag" => row().min_w(0.0).child(self.tag(e)),
            "Icon" => self.standard_icon(e, 18.0).color(self.fore()).self_start(),
            "Label" => text(string(e, "text")).font(floored(crate::type_::TEXT_SM_MEDIUM)).color(self.fore()).wrap(),
            "Button" => row().child(self.standard_button(e)),
            "Buttons" => {
                let children = opened(list(e, "buttons")).into_iter().enumerate().filter_map(|(n, v)| match v {
                    Value::Element(b) if b.name == "Button" => Some(self.standard_button(b).key(format!("{n}"))),
                    v => Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"))),
                });
                let line = if string(e, "direction") == "column" { col().items_stretch() } else { row().flex_wrap().items_center() };
                line.min_w(0.0).gap(8.0).children(children)
            }
            "IconButton" => row().child(self.standard_icon_button(e)?),
            "FollowUpBlock" => self.follow_ups(e, path),
            "FollowUpItem" => self.follow_up(&string(e, "text"), path),
            "ListBlock" => self.list_block(e, path),
            "EntityList" => self.entities(e),
            "Form" => self.standard_form(e, path),
            "FormControl" => self.control(e, path)?,
            "Input" | "TextArea" | "Select" | "DatePicker" | "Slider" | "CheckBoxGroup" | "RadioGroup" | "SwitchGroup" | "Chips" | "OptionCards" => self.entry(e, path),
            _ => return self.tile(e, path),
        };
        Some(el)
    }

    /// Whether a flag prop is set, read through its `$name` when it is bound to one.
    pub fn truth(&self, e: &Element, prop: &str) -> bool {
        self.page.truth(e, prop)
    }

    /// `body` in the look a `variant` names.
    pub fn framed(&self, body: El, look: &str, padding: f32) -> El {
        let c = &self.t.colors;
        match look {
            "clear" => body,
            "sunk" => body.padding(padding.min(12.0)).radius(12.0).fill(c.muted.alpha(0.4)),
            _ => body.padding(padding).radius(12.0).fill(c.card).border(1.0, c.border),
        }
    }

    /// `Card`. With sources, `[n]` in the texts inside it cites one, and they are listed under it.
    fn card(&self, e: &Element, path: &str) -> El {
        let given = if matches!(e.props.get("variant"), Some(Value::List(_))) { "variant" } else { "sources" };
        let sources: Vec<(String, String)> = maps(e, given)
            .into_iter()
            .map(|m| {
                let (title, from) = (word_of(m, "title"), word_of(m, "sourceName"));
                (if from.is_empty() || from == title { title } else { format!("{title} ({from})") }, word_of(m, "url").trim().to_owned())
            })
            .collect();
        let listed = !sources.is_empty();
        let before = listed.then(|| self.sources.replace(sources));
        let mut body = self.flow(e, path, 12.0);
        if let Some(before) = before {
            body = body.child(self.sources_list());
            self.sources.replace(before);
        }
        self.framed(body, &string(e, "variant"), 16.0)
    }

    fn sources_list(&self) -> El {
        let c = &self.t.colors;
        let sources = self.sources.borrow();
        let lines = sources.iter().enumerate().map(|(n, (title, url))| {
            let number = text(format!("{}", n + 1)).font(floored(TEXT_XS_MEDIUM)).color(c.muted_foreground).single_line().w(16.0);
            let name = text(title.clone()).font(floored(TEXT_XS)).wrap().shrink();
            let line = row().key(format!("source{n}")).role("listitem").w_full().min_w(0.0).gap(6.0).items_center().child(number);
            if !super::is_web(url) {
                return line.child(name.color(c.muted_foreground));
            }
            let (open, url) = (self.hooks.on_link.clone(), url.clone());
            let link = row().role("link").label(title.clone()).help(url.clone()).min_w(0.0).shrink().radius(4.0).focusable(true).focus_ring(2.0, 1.0, c.focus_ring).child(name.color(c.primary));
            let link = if pointer::coarse() { link.items_center().min_h(pointer::TOUCH_TARGET) } else { link };
            line.child(link.on_press(move |s: &mut S, tx: &mut rune::Tx| open(s, LinkTarget::Url(url.clone()), tx)))
        });
        let head = text("Sources").font(floored(TEXT_XS_MEDIUM)).color(c.foreground);
        col().key("sources").role("list").label("Sources").w_full().min_w(0.0).gap(4.0).pt(4.0).child(head).children(lines.collect::<Vec<_>>())
    }

    /// Markdown with its citations linked.
    fn with_sources(&self, src: &str) -> String {
        let sources = self.sources.borrow();
        if sources.is_empty() { src.to_owned() } else { cited(src, &sources) }
    }

    /// Text that may hold inline Markdown, in one font.
    pub fn rich(&self, src: &str, path: &str, font: TextStyle, ink: rune::Color) -> El {
        let (src, font) = (self.with_sources(src), floored(font));
        if src.contains(['*', '`', '[', '\n']) {
            return self.markdown_with(src, path, &Hooks { body_font: Some(font), ..self.hooks.clone() });
        }
        text(src).font(font).color(ink).wrap().selectable(true)
    }

    fn children(&self, values: &[Value], path: &str) -> Vec<El> {
        opened(values).into_iter().enumerate().filter_map(|(n, v)| Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}")))).collect()
    }

    pub fn column(&self, values: &[Value], path: &str) -> El {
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
            "2xl" => 32.0,
            _ => default_gap,
        };
        let values = list(e, "children");
        let across = string(e, "direction") == "row";
        let mut out = if across {
            let share = |(n, v): (usize, &Value)| {
                let child = self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"));
                Some(if fills(v) { child.grow(1.0).flex_basis(160.0).min_w(0.0) } else { child.max_w_full() })
            };
            row().flex_wrap().children(opened(values).into_iter().enumerate().filter_map(share))
        } else {
            col().children(self.children(values, path))
        };
        out = out.w_full().min_w(0.0).gap(gap);
        out = match string(e, "align").as_str() {
            "start" | "baseline" => out.items_start(),
            "center" => out.items_center(),
            "end" => out.items_end(),
            _ => out.items_stretch(),
        };
        match string(e, "justify").as_str() {
            "center" => out.justify_center(),
            "end" => out.justify_end(),
            "between" => out.justify_between(),
            "around" => out.justify_around(),
            "evenly" => out.justify_evenly(),
            _ => out,
        }
    }

    fn header(&self, title: &str, under: &str, font: TextStyle) -> El {
        let mut out = col().w_full().min_w(0.0).gap(2.0);
        if !title.is_empty() {
            out = out.child(text(title.to_owned()).font(floored(font)).color(self.fore()).wrap().selectable(true).role("heading"));
        }
        if !under.is_empty() {
            out = out.child(text(under.to_owned()).font(floored(TEXT_SM)).color(self.quiet()).wrap().selectable(true));
        }
        out
    }

    fn text_content(&self, e: &Element, path: &str) -> El {
        let (font, ink) = match string(e, "size").as_str() {
            "small" => (TEXT_XS, self.quiet()),
            "small-heavy" => (TEXT_XS_MEDIUM, self.fore()),
            "large" => (sans(TITLE_LG.size, 400.0, TITLE_LG.line_height), self.fore()),
            "large-heavy" => (TITLE_LG, self.fore()),
            _ => (TEXT_SM, self.fore()),
        };
        self.rich(&string(e, "text"), path, font, ink)
    }

    fn callout(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let (sign, ink, edge, wash) = tone_look(self.t, tone(&string(e, "variant")));
        let mut words = col().grow(1.0).min_w(0.0).gap(2.0);
        let title = string(e, "title");
        if !title.is_empty() {
            words = words.child(text(title).font(floored(TEXT_SM_SEMIBOLD)).color(c.foreground).wrap().selectable(true));
        }
        let description = string(e, "description");
        if !description.is_empty() {
            words = words.child(self.rich(&description, &format!("{path}.d"), TEXT_SM, c.secondary_foreground));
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
            .child(on_line(icon(sign, 14.0).color(ink)).a11y_hidden())
            .child(words)
    }

    /// `Tag`: its icon, or a dot in the colour of what it stands for.
    pub fn tag(&self, e: &Element) -> El {
        let variant = string(e, "variant");
        let ink = Some(variant.as_str()).filter(|v| !matches!(*v, "" | "neutral")).and_then(|v| paint::ink(self.t, v));
        let drawn = inner(e, "icon").map(|i| self.standard_icon(i, 12.0).color(ink.unwrap_or(self.quiet())));
        let dot = || ink.map(|ink| el().size(6.0, 6.0).radius(PILL).fill(ink).a11y_hidden());
        self.pill(&string(e, "text"), drawn.or_else(dot))
    }

    /// An `Icon`: the one it names, or its category's.
    pub fn standard_icon(&self, e: &Element, size: f32) -> El {
        let name = string(e, "name");
        let name = if glyph::known(&name) { name } else { glyph::of_category(&string(e, "category")).to_owned() };
        glyph::glyph(&name, size).unwrap_or_else(el).a11y_hidden()
    }

    fn gallery(&self, e: &Element, path: &str) -> Option<El> {
        let images = maps(e, "images");
        if images.is_empty() {
            return None;
        }
        let cells = images.into_iter().enumerate().map(|(n, m)| {
            let picture = self.image(&word_of(m, "src"), word_of(m, "alt"), Some(4.0 / 3.0), 10.0, false, &format!("{path}.{n}"));
            let details = Some(word_of(m, "details")).filter(|d| !d.is_empty()).map(|d| text(d).font(floored(TEXT_XS)).color(self.quiet()).wrap().selectable(true));
            col().key(format!("{n}")).role("listitem").grow(1.0).flex_basis_frac(0.3).min_w(140.0).gap(4.0).child(picture).children(details)
        });
        Some(row().role("list").w_full().min_w(0.0).flex_wrap().items_start().gap(8.0).children(cells))
    }

    /// `Table`: as the reply's own tables, unless a cell holds a component to draw.
    fn sheet_or_table(&self, e: &Element, path: &str) -> Option<El> {
        let columns = elements(e, "columns", "Col");
        if !columns.iter().any(|c| list(c, "data").iter().any(is_drawn)) {
            return self.table(&by_column(e), path);
        }
        let heads = columns.iter().map(|c| (string(c, "label"), string(c, "type") == "number")).collect();
        let rows = columns.iter().map(|c| list(c, "data").len()).max().unwrap_or(0);
        Some(self.drawn_table(path, heads, rows, |r, n| list(columns[n], "data").get(r)))
    }

    /// A table whose cells hold components: `at` gives the cell of a row and a column.
    pub fn drawn_table<'v>(&self, path: &str, heads: Vec<(String, bool)>, rows: usize, at: impl Fn(usize, usize) -> Option<&'v Value>) -> El {
        if rows > MAX_ROWS {
            self.leave_out();
        }
        let cell = |r: usize, n: usize| match at(r, n) {
            Some(Value::List(parts)) => row().min_w(0.0).flex_wrap().gap(6.0).items_center().children(self.children(parts, &format!("{path}.{r}.{n}"))),
            Some(v) => self.value(v, &format!("{path}.{r}.{n}")).unwrap_or_else(el),
            None => el(),
        };
        let shown = rows.min(MAX_ROWS);
        let cells = (0..shown).map(|r| (0..heads.len()).map(|n| cell(r, n)).collect()).collect();
        let heads = heads.into_iter().enumerate().map(|(n, (name, number))| {
            let longest = (0..shown).filter_map(|r| at(r, n)).map(cell_width).fold(text_width(&name), f32::max);
            (name, longest.min(CELL_W), number)
        });
        self.sheet(path, heads.collect(), cells)
    }

    /// A table of drawn cells that scrolls sideways when it is wider than the card. Each column
    /// has its name, its least width, and whether it holds numbers. What room is left is shared by
    /// those widths.
    pub fn sheet(&self, path: &str, heads: Vec<(String, f32, bool)>, rows: Vec<Vec<El>>) -> El {
        let c = &self.t.colors;
        let place = |cell: El, (_, width, number): &(String, f32, bool)| {
            let out = row().grow(*width).flex_basis(*width).min_w(0.0).px(8.0).py(5.0).items_center().child(cell.shrink().min_w(0.0));
            if *number { out.justify_end() } else { out }
        };
        let names = heads.iter().map(|head| place(text(head.0.clone()).font(floored(TEXT_SM_SEMIBOLD)).color(c.foreground).wrap(), head).role("columnheader"));
        let head = row().role("row").w_full().children(names);
        let body = rows.into_iter().enumerate().map(|(n, cells)| {
            let cells = cells.into_iter().zip(&heads).enumerate().map(|(m, (cell, head))| place(cell, head).key(format!("{m}")).role("cell"));
            col().key(format!("r{n}")).child(el().w_full().h(1.0).fill(c.border).a11y_hidden()).child(row().role("row").w_full().children(cells))
        });
        let least: f32 = heads.iter().map(|h| h.1).sum();
        let table = col().role("table").grow(1.0).flex_basis(least).child(head).children(body);
        row().key(self.keyed(path)).w_full().min_w(0.0).radius(6.0).clip_rounded(6.0).border(1.0, c.border.alpha(0.4)).scroll_x().child(table)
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

    /// `SectionBlock`: any number of sections open at once. All are while the reply arrives;
    /// after that the first one, until the reader opens another.
    fn sections(&self, e: &Element, path: &str) -> El {
        let widget = self.widget(e, path);
        let items = elements(e, "sections", "SectionItem");
        if matches!(e.props.get("isFoldable"), Some(Value::Bool(false))) {
            let sections = items.into_iter().enumerate().map(|(n, item)| {
                let head = text(string(item, "trigger")).font(floored(TEXT_SM_SEMIBOLD)).color(self.fore()).wrap().role("heading");
                col().key(format!("{n}")).w_full().min_w(0.0).gap(8.0).child(head).child(self.column(list(item, "content"), &format!("{path}.{n}")))
            });
            return col().w_full().min_w(0.0).gap(16.0).children(sections);
        }
        let own = |n: usize| format!("{widget}#{n}");
        let open: Vec<bool> = (0..items.len()).map(|n| self.view.pick(&own(n), (self.streaming || n == 0).then_some(n)).is_some()).collect();
        let folds = items.into_iter().zip(&open).enumerate().map(|(n, (item, open))| {
            let body = if *open { self.column(list(item, "content"), &format!("{path}.{n}")) } else { el() };
            AccordionItem::holding(string(item, "trigger"), body).open(*open)
        });
        let folds = folds.collect();
        let edit = self.edit();
        Accordion::new(folds).build(self.t, &format!("{}-{path}-section", self.key), move |s: &mut S, n: usize| {
            edit(s, CardEdit::Open { widget: format!("{widget}#{n}"), item: (!open[n]).then_some(n) });
        })
    }

    fn steps(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let steps = elements(e, "items", "StepsItem").into_iter().enumerate().map(|(n, step)| {
            let number = row().size(20.0, 20.0).center().radius(PILL).fill(c.muted).child(text((n + 1).to_string()).font(floored(TEXT_XS_MEDIUM)).color(c.foreground));
            let words = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(string(step, "title")).font(floored(TEXT_SM_SEMIBOLD)).color(self.fore()).wrap().selectable(true))
                .child(self.rich(&string(step, "details"), &format!("{path}.{n}"), TEXT_SM, self.quiet()));
            row().key(format!("{n}")).role("listitem").w_full().gap(10.0).items_start().child(on_line(number)).child(words)
        });
        col().role("list").w_full().gap(12.0).children(steps)
    }

    /// `Carousel`: each list of components is one slide.
    fn slides(&self, e: &Element, path: &str) -> El {
        let look = Some(string(e, "variant")).filter(|v| !v.is_empty()).unwrap_or_else(|| "card".to_owned());
        let slides = list(e, "children").iter().enumerate().map(|(n, slide)| {
            let parts = if let Value::List(parts) = slide { parts.as_slice() } else { std::slice::from_ref(slide) };
            let body = self.column(parts, &format!("{path}.{n}"));
            col().key(format!("{n}")).role("listitem").w(SLIDE_W).child(self.framed(body, &look, 16.0).grow(1.0))
        });
        let track = row().role("list").gap(12.0).items_stretch().children(slides);
        row().key(self.keyed(path)).w_full().min_w(0.0).scroll_x().child(track)
    }

    /// `Modal`: its children over the page while its `$name` is true. Drawn into the window's
    /// layer, under the panels its own controls open.
    fn dialog(&self, e: &Element, path: &str) -> Option<El> {
        let Some(Value::Bind(name)) = e.props.get("open") else { return None };
        if !self.truth(e, "open") {
            return None;
        }
        let under = self.with_layer(|layer| layer.len());
        let body = self.column(list(e, "children"), path);
        let close = self.enter(&Slot::State(name.clone()));
        let width = match string(e, "size").as_str() {
            "sm" => 384.0,
            "lg" => 720.0,
            _ => 512.0,
        };
        let mut drawn = Vec::new();
        Dialog::new(self.keyed(path), string(e, "title")).width(width).child(body).open(true).on_close(move |s: &mut S| close(s, Value::Bool(false))).build(self.t, &mut drawn);
        self.with_layer(|layer| drop(layer.splice(under..under, drawn)));
        None
    }

    /// `Form`: its fields, then the buttons that send them.
    fn standard_form(&self, e: &Element, path: &str) -> El {
        let sending = Sending { form: self.widget(e, path), ..Sending::default() };
        let before = self.sending.replace(Some(Rc::new(RefCell::new(sending))));
        let fields = self.children(list(e, "fields"), path);
        let buttons = e.props.get("buttons").and_then(|v| match v {
            Value::List(_) => Some(row().min_w(0.0).flex_wrap().gap(8.0).children(self.children(list(e, "buttons"), &format!("{path}.b")))),
            v => self.value(v, &format!("{path}.b")),
        });
        self.sending.replace(before);
        col().role("form").w_full().min_w(0.0).gap(16.0).children(fields).children(buttons.map(|b| b.key("buttons")))
    }
}

/// How wide one slide is; the next one shows at the edge of a phone.
const SLIDE_W: f32 = 280.0;

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
