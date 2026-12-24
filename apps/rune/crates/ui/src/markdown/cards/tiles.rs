//! The standard library's lists of things: entities, follow-ups, and the blocks of small cards
//! with the lines they are made of.

use openui_lang::{Element, Map, Value};
use rune::{El, TextStyle, col, el, row, text};

use super::buttons::with_item;
use super::draw::{Pen, elements, list, on_line, string, washed, words};
use super::report::{inner, maps, recast, word, word_of};
use super::tool::{number, on, opened};
use super::{CardRun, glyph, paint};
use crate::base::diff_stat_counts::tabular;
use crate::pointer;
use crate::type_::{TEXT_BASE, TEXT_SM, TEXT_SM_MEDIUM, TEXT_SM_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM, TITLE_XL, floored, sans};

/// The least one card of a grid is wide, so two never crowd a phone.
const TILE_W: f32 = 200.0;
const SLIDE_W: f32 = 240.0;

/// The words that stand for a card: its first line, and what it says under that.
fn titled(item: &Element) -> [String; 3] {
    let head = ["lhs", "top", "header", "title", "body"].iter().find_map(|p| inner(item, p));
    let of = |e: Option<&Element>, props: &[&str]| e.and_then(|e| props.iter().map(|p| string(e, p)).find(|w| !w.is_empty())).unwrap_or_default();
    let title = Some(string(item, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| of(head, &["title", "value", "text", "alt"]));
    let value = ["rhs", "bottom"].iter().find_map(|p| inner(item, p));
    [title, of(head, &["subtitle", "subtext"]), of(value, &["value"])]
}

impl<S: 'static> Pen<'_, S> {
    /// A press on a whole line or card, or None where it can do nothing.
    fn pressed(&self, e: El, label: &str, run: Option<CardRun>) -> El {
        let Some(run) = run else { return e };
        washed(self.t, e).role("button").label(label.to_owned()).focusable(true).focus_ring(2.0, 2.0, self.t.colors.focus_ring).on_press(self.pressing(run))
    }

    /// `FollowUpBlock`: what the reader may ask next.
    pub fn follow_ups(&self, e: &Element, path: &str) -> El {
        let items = opened(list(e, "items")).into_iter().enumerate().filter_map(|(n, v)| {
            let said = if let Value::Element(item) = v { string(item, "text") } else { words(v) };
            (!said.is_empty()).then(|| self.follow_up(&said, &format!("{path}.{n}")).key(format!("{n}")))
        });
        col().role("group").label("Follow-ups").w_full().min_w(0.0).gap(6.0).children(items)
    }

    pub fn follow_up(&self, said: &str, path: &str) -> El {
        let c = &self.t.colors;
        let touch = pointer::coarse();
        let run = CardRun { card: self.key.to_owned(), program: self.program.to_owned(), plan: None, label: said.to_owned(), entries: Vec::new(), checks: false };
        let mark = glyph::glyph("corner-down-right", 14.0).map(|g| on_line(g.color(c.muted_foreground)).a11y_hidden());
        let line = row().w_full().min_w(0.0).gap(8.0).px(12.0).py(if touch { 11.0 } else { 7.0 }).radius(8.0).border(1.0, c.border).items_start();
        let line = line.children(mark).child(text(said.to_owned()).font(floored(TEXT_SM)).color(self.fore()).wrap().shrink());
        self.pressed(line.key(self.keyed(path)), said, (!self.streaming).then_some(run))
    }

    /// `ListBlock`: numbered lines, or lines with a picture. One with an action is a button.
    pub fn list_block(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let small = string(e, "size") == "small";
        let pictures = string(e, "variant") == "image";
        let lines = elements(e, "items", "ListItem").into_iter().enumerate().map(|(n, item)| {
            let title = string(item, "title");
            let image = match item.props.get("image") {
                Some(Value::Map(m)) if pictures => Some(m),
                _ => None,
            };
            let mark = match image {
                Some(m) => el().w(if small { 32.0 } else { 40.0 }).child(self.image(&word_of(m, "src"), word_of(m, "alt"), Some(1.0), 6.0, false, &format!("{path}.{n}"))),
                None => row().size(20.0, 20.0).center().radius(999.0).fill(c.muted).child(text((n + 1).to_string()).font(floored(TEXT_XS_MEDIUM)).color(c.foreground)),
            };
            let mut body = col().grow(1.0).min_w(0.0).child(text(title.clone()).font(floored(if small { TEXT_SM } else { TEXT_SM_MEDIUM })).color(self.fore()).wrap());
            let under = string(item, "subtitle");
            if !under.is_empty() {
                body = body.child(text(under).font(floored(TEXT_XS)).color(self.quiet()).wrap());
            }
            let run = self.run_of(item, title.clone(), false);
            let hint = run.as_ref().map(|_| {
                let label = Some(string(item, "actionLabel")).filter(|l| !l.is_empty()).map(|l| text(l).font(floored(TEXT_XS)).color(c.muted_foreground).wrap().shrink());
                row().gap(4.0).items_center().shrink().children(label).children(glyph::glyph("chevron-right", 14.0).map(|g| g.color(c.muted_foreground).a11y_hidden()))
            });
            let line = row().key(format!("{n}")).w_full().min_w(0.0).gap(10.0).px(8.0).py(if small { 4.0 } else { 8.0 }).radius(8.0).items_center().child(mark).child(body).children(hint);
            let line = if run.is_some() && pointer::coarse() { line.min_h(pointer::TOUCH_TARGET) } else { line };
            match run {
                None => line.role("listitem"),
                run => self.pressed(line, &title, run),
            }
        });
        col().role("list").w_full().min_w(0.0).gap(2.0).children(lines)
    }

    /// `EntityList`: names on the left, their values on the right.
    pub fn entities(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let small = string(e, "size") == "small";
        let edge = |prop: &str| match e.props.get(prop) {
            Some(Value::Map(m)) if !small => Some(m),
            _ => None,
        };
        let line = |m: &Map, strong: bool| {
            let font = floored(match (small, strong) {
                (true, _) => TEXT_XS,
                (_, true) => TEXT_SM_MEDIUM,
                _ => TEXT_SM,
            });
            let right = if word_of(m, "rightVariant") == "number" { tabular(font) } else { font };
            let left = text(word_of(m, "left")).font(font).color(if strong { self.fore() } else { self.quiet() }).wrap().shrink();
            let right = text(word_of(m, "right")).font(right).color(self.fore()).wrap().shrink().selectable(true);
            row().role("listitem").w_full().min_w(0.0).gap(16.0).py(if small { 3.0 } else { 7.0 }).justify_between().items_start().child(left).child(right)
        };
        let rows = maps(e, "rows");
        let all = edge("header").map(|m| (m, true)).into_iter().chain(rows.into_iter().map(|m| (m, false))).chain(edge("footer").map(|m| (m, true)));
        let lines = all.enumerate().map(|(n, (m, strong))| {
            let rule = (n > 0).then(|| el().w_full().h(1.0).fill(c.border).a11y_hidden());
            col().key(format!("{n}")).w_full().min_w(0.0).children(rule).child(line(m, strong))
        });
        col().role("list").w_full().min_w(0.0).children(lines)
    }

    /// The blocks of cards and the lines in them. None for a name that draws nothing by itself.
    pub fn tile(&self, e: &Element, path: &str) -> Option<El> {
        Some(match e.name.as_str() {
            "Text" => self.lines_of(e, false),
            "BoldText" => self.lines_of(e, true),
            "IconText" => {
                let c = &self.t.colors;
                let size = match string(e, "iconSize").as_str() {
                    "xs" => 12.0,
                    "s" | "sm" => 14.0,
                    "l" | "lg" => 20.0,
                    "xl" => 24.0,
                    _ => 16.0,
                };
                let look = string(e, "iconVariant");
                let (ink, fill) = match look.as_str() {
                    "inverted" | "filled" => (c.background, c.foreground),
                    "info" | "success" | "warning" | "danger" => paint::ink(self.t, &look).zip(paint::ground(self.t, &look).map(|g| g.0))?,
                    _ => (c.foreground, c.muted),
                };
                let icon = inner(e, "icon").map_or_else(el, |i| self.standard_icon(i, size).color(ink));
                self.beside(e, row().size(size * 2.0, size * 2.0).center().radius(8.0).fill(fill).child(icon))
            }
            "ImageText" => {
                let side = number(e, "imageSize").map_or(36.0, |s| (s as f32).clamp(16.0, 120.0));
                self.beside(e, el().w(side).child(self.image(&string(e, "src"), string(e, "alt"), Some(1.0), 8.0, false, path)))
            }
            "ImageTextLarge" => {
                let picture = self.image(&string(e, "src"), string(e, "alt"), Some(16.0 / 9.0), 8.0, false, path);
                col().w_full().min_w(0.0).gap(8.0).child(picture).child(self.titles(e))
            }
            "MetricIndicatorInline" | "MetricIndicatorWithStrikethrough" => self.metric(e),
            "SnippetCardBlock" | "OverviewCardBlock" | "ContextCardBlock" | "CompositeCardBlock" | "VisualCardBlock" => self.tiles(e, path),
            "SnippetCardItem" | "OverviewCardItem" | "ContextCardItem" | "CompositeCardItem" | "VisualCardItem" => self.framed(self.face(e, path), "card", 12.0),
            _ => return None,
        })
    }

    /// `Text` and `BoldText`: a value, and what is under it.
    fn lines_of(&self, e: &Element, bold: bool) -> El {
        let c = &self.t.colors;
        let size = match string(e, "size").as_str() {
            "xs" => TEXT_XS,
            "md" => TEXT_BASE,
            "lg" => sans(TITLE_XL.size, 400.0, TITLE_XL.line_height),
            _ => TEXT_SM,
        };
        let font: TextStyle = floored(if bold { sans(size.size, 600.0, size.line_height) } else { size });
        let font = if string(e, "variant") == "number" { tabular(font) } else { font };
        let under = string(e, "subtext");
        let kind = string(e, "subtextVariant");
        let ink = match (kind.as_str(), under.chars().next()) {
            ("metric", Some('+')) => c.success,
            ("metric", Some('-' | '−')) => c.destructive,
            _ => self.quiet(),
        };
        let small = if kind == "text" { TEXT_XS } else { tabular(floored(TEXT_XS)) };
        let mut out = col().min_w(0.0).child(text(string(e, "value")).font(font).color(self.fore()).wrap().selectable(true));
        if !under.is_empty() {
            out = out.child(text(under).font(small).color(ink).wrap().selectable(true));
        }
        out
    }

    /// The `title` and `subtitle` of `e`.
    fn titles(&self, e: &Element) -> El {
        let font = floored(if on(e, "bold") { TEXT_SM_SEMIBOLD } else { TEXT_SM_MEDIUM });
        let mut out = col().min_w(0.0).shrink().child(text(string(e, "title")).font(font).color(self.fore()).wrap());
        let under = string(e, "subtitle");
        if !under.is_empty() {
            out = out.child(text(under).font(floored(TEXT_XS)).color(self.quiet()).wrap());
        }
        out
    }

    /// `mark` with the titles of `e` beside it, or under it.
    fn beside(&self, e: &Element, mark: El) -> El {
        let line = if string(e, "layout") == "vertical" { col().gap(8.0).items_start() } else { row().gap(10.0).items_center() };
        line.min_w(0.0).child(mark).child(self.titles(e))
    }

    /// A value with how it moved. The arrow and the sign say which way; the colour only helps.
    fn metric(&self, e: &Element) -> El {
        let c = &self.t.colors;
        let value = text(string(e, "value")).font(tabular(TITLE_XL)).color(self.fore()).wrap().shrink().selectable(true);
        let before = Some(string(e, "previousValue")).filter(|v| !v.is_empty()).map(|v| {
            let end = v.len();
            text(v.clone()).label(format!("Before: {v}")).font(tabular(floored(TEXT_SM))).color(self.quiet()).single_line().strike(0, end, None)
        });
        let trend = match e.props.get("trend") {
            Some(Value::Map(m)) => {
                let up = word_of(m, "direction") != "down";
                let (sign, ink) = if up { ("trending-up", c.success) } else { ("trending-down", c.destructive) };
                let by = word_of(m, "value").trim_start_matches(['-', '+']).to_owned();
                let said = text(format!("{}{by}%", if up { "+" } else { "−" })).font(tabular(floored(TEXT_XS_MEDIUM))).color(ink).single_line();
                Some(row().gap(3.0).items_center().children(glyph::glyph(sign, 13.0).map(|g| g.color(ink).a11y_hidden())).child(said))
            }
            _ => None,
        };
        let under = Some(string(e, "subtext")).filter(|s| !s.is_empty()).map(|s| text(s).font(floored(TEXT_XS)).color(self.quiet()).wrap().shrink());
        let line = row().min_w(0.0).flex_wrap().gap(8.0).items_center().child(value).children(before).children(trend);
        if e.name == "MetricIndicatorInline" { line.children(under) } else { col().min_w(0.0).gap(2.0).child(line).children(under) }
    }

    /// A block of cards: two to a line where they fit, or one line that scrolls.
    fn tiles(&self, e: &Element, path: &str) -> El {
        let name = format!("{}Item", e.name.trim_end_matches("Block"));
        let slides = string(e, "layout") == "carousel";
        let gap = number(e, "gap").map_or(12.0, |g| g.clamp(0.0, 48.0) as f32);
        let least = if matches!(e.props.get("responsive"), Some(Value::Bool(false))) { 0.0 } else { TILE_W };
        let cards = elements(e, "items", &name).into_iter().enumerate().map(|(n, item)| {
            let [title, under, value] = titled(item);
            let label = [title.clone(), string(item, "id"), format!("Card {}", n + 1)].into_iter().find(|w| !w.is_empty()).unwrap_or_default();
            let known = [("itemId", string(item, "id")), ("itemTitle", title), ("itemSubtitle", under), ("itemValue", value)];
            let mut about: Map = [("itemIndex".to_owned(), Value::Num(n as f64))].into_iter().collect();
            about.extend(known.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_owned(), Value::Str(v))));
            let asks = recast(item, &item.name, [("action", with_item(e.props.get("action"), &label, &about))]);
            let run = self.run_of(&asks, label.clone(), false);
            let gray = string(item, "bgColor") == "gray";
            let face = self.framed(self.face(item, &format!("{path}.{n}")), if gray { "sunk" } else { "card" }, 12.0);
            let card = self.pressed(face, &label, run).key(format!("{n}"));
            if slides { card.w(SLIDE_W) } else { card.grow(1.0).flex_basis_frac(0.42).min_w(least) }
        });
        let cards: Vec<El> = cards.collect();
        let line = row().role("group").gap(gap).items_stretch().children(cards);
        if slides { row().key(self.keyed(path)).w_full().min_w(0.0).scroll_x().child(line) } else { line.w_full().min_w(0.0).flex_wrap() }
    }

    /// What is on one card of a block.
    fn face(&self, item: &Element, path: &str) -> El {
        let part = |prop: &str, size: Option<&'static str>| {
            let e = inner(item, prop)?;
            let sized = size.map(|size| recast(e, &e.name, [("size", word(size))]));
            Some(self.element(sized.as_ref().unwrap_or(e), &format!("{path}.{prop}"))?.key(prop))
        };
        let picture = |alt: &str| {
            let src = string(item, "bgImageSrc");
            (!src.is_empty()).then(|| self.image(&src, string(item, alt), Some(16.0 / 10.0), 8.0, false, &format!("{path}.p")).key("picture"))
        };
        match item.name.as_str() {
            "SnippetCardItem" => row().w_full().min_w(0.0).gap(12.0).justify_between().items_center().children(part("lhs", None).map(|e| e.shrink())).children(part("rhs", Some("xs"))),
            "OverviewCardItem" => col().w_full().min_w(0.0).gap(12.0).justify_between().children(part("top", None)).children(part("bottom", None)),
            "ContextCardItem" => {
                let title = part("title", None).or_else(|| Some(string(item, "title")).filter(|t| !t.is_empty()).map(|t| text(t).font(floored(TEXT_XS_MEDIUM)).color(self.quiet()).wrap()));
                let body = Some(string(item, "body")).filter(|b| !b.is_empty()).map(|b| self.rich(&b, &format!("{path}.b"), TEXT_SM_MEDIUM, self.fore()));
                col().w_full().min_w(0.0).gap(8.0).children(picture("bgImageAlt")).children(title).children(body)
            }
            "VisualCardItem" => col().w_full().min_w(0.0).gap(8.0).children(picture("bgImageAlt")).children(part("tag", None)).children(part("body", None)),
            _ => {
                let body = opened(list(item, "body")).into_iter().enumerate().filter_map(|(n, v)| Some(self.value(v, &format!("{path}.{n}"))?.key(format!("{n}"))));
                let mut out = col().w_full().min_w(0.0).gap(12.0).children(part("header", None)).children(body);
                if let Some(Value::Map(footer)) = item.props.get("footer") {
                    let mut line = row().w_full().min_w(0.0).flex_wrap().gap(8.0).items_center().justify_between();
                    for key in ["price", "button"] {
                        line = line.children(footer.get(key).and_then(|v| self.value(v, &format!("{path}.{key}"))).map(|e| e.key(key)));
                    }
                    out = out.child(el().grow(1.0)).child(line);
                }
                out
            }
        }
    }
}
