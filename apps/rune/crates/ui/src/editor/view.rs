//! Drawing one editor tab: the draft conflict bar (`EditorDraftConflictBanner`), then the text
//! in a scroll viewport as `codemirror-theme.ts` styles it: a card-coloured gutter of line
//! numbers with the active line's number in the text colour, the active line washed, the
//! selection a neutral wash, the caret a 2 pt primary bar, find matches in the warning hue.
//! A bracket next to the caret and the other copies of a selection get their own washes.
//!
//! The text is virtualised over 32-line chunks (`docs/rune/decisions.md`, "Code editor"):
//! a chunk is one virtual row, so typing inside a chunk never changes the row count.

use crate::ThinBar as _;
use crate::overlay::FieldMenu as _;
use std::cell::Cell;
use std::ops::Range;

use rune::{Color, Cursor, Drag, El, GrowthSpec, Key, Phase, ScrollSpec, Span, TextStyle, Tx, col, el, row, text, text_input};
use theme::Tokens;
use troupe_editor::highlight::Tag;
use troupe_editor::{Command, line_len, wrap};

use super::keys::Outcome;
use super::{Editors, Field, HtmlMode};
use crate::type_::{TEXT_SM, TEXT_XS, mono};

/// Lines per virtual row.
pub const CHUNK: usize = 32;
/// `.cm-content`'s 0.8125rem at line-height 1.6.
pub const LINE: f32 = 20.8;
const FONT: TextStyle = mono(13.0, 400.0, LINE);
/// `.cm-line`'s left padding and `.cm-content`'s top padding.
pub(super) const PAD_LEFT: f32 = 6.0;
const PAD_TOP: f32 = 4.0;

thread_local! {
    static ADVANCE: Cell<f32> = const { Cell::new(0.0) };
}

/// The width of one character of the editor face.
pub(super) fn advance() -> f32 {
    ADVANCE.with(|a| {
        if a.get() == 0.0 {
            let (w, _) = rune::text::measure(&"0".repeat(100), &[], FONT, None);
            a.set(if w > 0.0 { w / 100.0 } else { 7.8 });
        }
        a.get()
    })
}

pub(super) type Get<S> = fn(&S) -> &Editors;
pub(super) type Lens<S> = fn(&mut S) -> &mut Editors;

/// The key of `path`'s text surface, which takes the keyboard.
#[must_use]
pub fn surface_key(path: &str) -> String {
    format!("editor-surface-{path}")
}

fn chunk_key(path: &str, chunk: usize) -> String {
    format!("editor-chunk-{path}-{chunk}")
}

/// The gutter's width for `lines` lines: `lineNumbers()` sizes to the widest number, with
/// 5 pt before and 3 pt after it, then the fold gutter.
fn gutter_width(lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len().max(2) as f32;
    5.0 + digits * advance() + 3.0 + 14.0
}

/// What the app draws inside an editor tab.
pub struct PreviewHost<'a, S> {
    /// The phone layout: an HTML file's split shows its preview.
    pub phone: bool,
    /// The preview pane of the HTML file at the path.
    pub html: &'a dyn Fn(&S, &str) -> El,
    /// The document view's Mermaid pan and zoom views, as chat replies have them.
    pub diagrams: Option<crate::markdown::DiagramHooks<S>>,
    /// A press on a link in the document view. React sends every link but a `#fragment`
    /// through the app's external-link confirm (`MarkdownEditor.tsx`'s `openLinkWithConfirm`);
    /// None leaves links inert.
    pub on_link: Option<crate::markdown::OnLink<S>>,
    /// Show in File Manager on the unsupported-file view: Some only on the desktop while the
    /// host is this machine (`isTauriContext()`; the app hands it the explorer's `reveal`).
    pub reveal: Option<fn(&mut S, &str)>,
    /// The document view fills the pane instead of the boxed column (`markdownFullWidth`).
    pub full_width: bool,
    /// The toolbar's full-width toggle. None hides it.
    pub on_full_width: Option<fn(&mut S, bool)>,
    /// A code block's Copy and its Copied tick. Without them Copy still writes the clipboard.
    pub on_copy: Option<crate::markdown::OnCopy<S>>,
    pub copied: Option<crate::markdown::Copied>,
}

impl<'a, S> PreviewHost<'a, S> {
    /// The desktop layout with only the app's HTML preview pane.
    pub fn new(html: &'a dyn Fn(&S, &str) -> El) -> Self {
        Self { phone: false, html, diagrams: None, on_link: None, reveal: None, full_width: false, on_full_width: None, on_copy: None, copied: None }
    }
}

/// One editor tab for `path`, or None while the app holds no such file; an HTML file's
/// preview pane draws empty.
pub fn view<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str) -> Option<El> {
    view_with(s, get, lens, t, path, &PreviewHost::new(&|_, _| el()))
}

/// [`view`], with the app's HTML preview pane.
pub fn view_with<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str, host: &PreviewHost<'_, S>) -> Option<El> {
    let editors = get(s);
    let doc = editors.docs.docs.get(path)?;
    let pane = editors.panes.get(path)?;
    let c = &t.colors;
    let width_path = path.to_owned();
    let mut body = col()
        .key(format!("editor-{path}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(crate::glass::pane(c.background))
        .on_layout_tx(move |s: &mut S, [_, _, w, _], _tx| {
            if let Some(pane) = lens(s).panes.get_mut(&width_path) {
                pane.width = w;
            }
        });
    if doc.draft_conflict.is_some() {
        body = body.child(conflict_bar(t, lens, path));
    }
    match &doc.load {
        model::editor::Load::Loading => {
            return Some(body.child(col().grow(1.0).w_full().center().child(text("Loading…").font(TEXT_SM).color(c.muted_foreground))));
        }
        model::editor::Load::Unavailable(why) => return Some(body.child(super::unavailable::unavailable::<S>(t, path, why, host.reveal))),
        model::editor::Load::Ready => {}
    }
    let html = pane.html.then(|| pane.html_mode.on_phone(host.phone));
    let shell = super::markdown::Shell {
        phone: host.phone,
        dirty: doc.is_dirty(),
        saving: doc.saving.is_some(),
        read_only: doc.read_only(),
    };
    if pane.markdown {
        let stats = (!host.phone).then(|| model::editor::stats::format(pane.stats(doc)));
        let width = host.on_full_width.filter(|_| !host.phone).map(|set| super::outline::width_toggle(t, path, host.full_width, pane.preview, set));
        body = body.child(super::markdown::toolbar(t, lens, path, pane.preview, shell, width, editors.toc.open, stats));
    } else if pane.svg {
        body = body.child(super::markdown::svg_toolbar(t, lens, path, pane.preview, shell));
    } else if pane.html {
        body = body.child(super::markdown::html_toolbar(t, lens, path, pane.html_mode, shell));
    } else {
        body = body.child(super::markdown::source_toolbar(t, lens, path, shell));
    }
    if html == Some(HtmlMode::Preview) {
        return Some(body.child(html_pane(s, t, path, host, false)));
    }
    let preview = pane.preview;
    let lines = doc.editor.len_lines();
    let gutter = gutter_width(lines);
    let fold_gen = pane.fold_gen;
    let page = super::document::Page::new(pane.surface, host.phone, host.full_width);
    let (keyed, measured, dragged_path) = (path.to_owned(), path.to_owned(), path.to_owned());
    // Measures the surface for the page's column and the wrap width. A layout report comes once per element and then
    // only when its box changes, so the key names what else the width depends on: switching the
    // view or the column leaves the box alone.
    let ruler = el()
        .key(format!("editor-ruler-{path}-{preview}-{}-{}", page.narrow, page.measure.is_none()))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .transition(rune::Transition::none())
        .a11y_hidden()
        .on_layout_tx(move |s: &mut S, [_, _, w, h], _tx| {
            let text_w = if preview { page.text_width(w) } else { w - gutter };
            let columns = (((text_w - PAD_LEFT - 2.0) / advance()).floor() as usize).max(1);
            let editors = lens(s);
            if let Some(pane) = editors.panes.get_mut(&measured) {
                pane.columns = columns;
                pane.surface = w;
                pane.page = ((h / LINE) as usize).saturating_sub(1).max(1);
            }
            if let Some(doc) = editors.docs.docs.get_mut(&measured) {
                doc.editor.set_wrap(columns);
            }
        });
    let viewport = if pane.svg && preview {
        let text = doc.editor.text();
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let (w, h) = super::markdown::svg_points(&text);
        let image = editors.svg.as_ref().map(|raster| raster(&text));
        super::markdown::svg_preview(t, name, image.as_ref(), w, h)
    } else if preview {
        super::markdown::preview(s, get, lens, t, path, host)
    } else {
        code_viewport(get, lens, t, path, lines, gutter, fold_gen, &pane.toc.progress)
    };
    let mut surface = col()
        .key(surface_key(path))
        .role("textbox")
        .label(path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .focusable(true)
        .cursor(Cursor::Text)
        .on_key(move |s: &mut S, key, tx| on_key(s, lens, &keyed, key, tx))
        .on_drag(move |s: &mut S, d: &mut Drag, _tx| {
            if d.phase == Phase::Down {
                lens(s).focused = Some(dragged_path.clone());
            }
        })
        .child(ruler)
        .child(viewport);
    if let Some(bar) = &pane.find {
        surface = surface.child(super::view_find::bar(t, lens, path, doc, bar));
    }
    if let Some(field) = &pane.goto {
        surface = surface.child(super::view_find::goto(t, lens, path, field));
    }
    if html == Some(HtmlMode::Split) {
        // `EditorPanel`'s html row: source and preview side by side, halves of the width.
        let source = col().key(format!("editor-split-source-{path}")).w_frac(0.5).h_full().min_w(0.0).child(surface);
        let split = row().key(format!("editor-split-{path}")).w_full().grow(1.0).min_h(0.0).child(source).child(html_pane(s, t, path, host, true));
        return Some(body.child(split));
    }
    if pane.markdown && editors.toc.open {
        let narrow = host.phone || (pane.width > 0.0 && pane.width < super::outline::NARROW_PANE);
        let content = if narrow {
            row()
                .key(format!("editor-toc-strip-layout-{path}"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(surface)
                .child(super::outline::strip(editors, doc, lens, t, path))
        } else {
            row()
                .key(format!("editor-toc-layout-{path}"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(surface)
                .child(super::outline::panel(editors, doc, lens, t, path))
        };
        return Some(body.child(content));
    }
    Some(body.child(surface))
}

/// The HTML preview pane: the whole body, or the right half of a split behind a hairline.
fn html_pane<S: 'static>(s: &S, t: &'static Tokens, path: &str, host: &PreviewHost<'_, S>, split: bool) -> El {
    let pane = col().key(format!("editor-html-preview-{path}")).min_w(0.0).min_h(0.0).child((host.html)(s, path));
    if split {
        pane.w_frac(0.5).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
    } else {
        pane.w_full().grow(1.0)
    }
}

/// The code view's scroll viewport: the text in 32-line virtual rows beside the gutter.
#[allow(clippy::too_many_arguments)]
fn code_viewport<S: 'static>(get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str, lines: usize, gutter: f32, fold_gen: u64, progress: &super::outline_progress::Progress) -> El {
    let chunks = lines.div_ceil(CHUNK);
    let rows_path = path.to_owned();
    let text_rows = col()
        .key(format!("editor-lines-{path}"))
        .w_full()
        .pt(PAD_TOP)
        .pb(PAD_TOP)
        .growth(GrowthSpec::default())
        .virtual_rows_version(fold_gen)
        .virtual_rows(
            chunks,
            CHUNK as f32 * LINE,
            move |_s: &S, i| format!("{fold_gen}:{i}").into(),
            move |s: &S, i| chunk(s, get, lens, t, &rows_path, i, gutter),
        );
    col()
        .key(format!("editor-viewport-{path}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset(progress.hook(t.colors.muted_foreground))
        .child(text_rows)
        .thin_bar(t)
}

fn on_key<S: 'static>(s: &mut S, lens: Lens<S>, path: &str, key: &rune::KeyEvent, tx: &mut Tx) -> bool {
    let editors = lens(s);
    // A focused control inside the surface (Copy, Properties) sends its keys here first. It keeps
    // them, so typing or Enter on it never edits the document; save and find still work.
    let outcome = if tx.focused() == Some(surface_key(path).as_str()) {
        editors.focused = Some(path.to_owned());
        editors.key(path, key)
    } else {
        editors.field_chord(path, key)
    };
    let reveal = editors.panes.get_mut(path).is_some_and(|p| std::mem::take(&mut p.reveal));
    if reveal {
        show_caret(editors, path, false, tx);
    }
    match outcome {
        Outcome::Ignored => false,
        Outcome::Handled => true,
        Outcome::Focus(which) => {
            tx.focus(field_key(path, which), false);
            true
        }
        Outcome::Copy(text) => {
            tx.copy(text);
            true
        }
        Outcome::Paste => {
            let path = path.to_owned();
            tx.read_clipboard(move |s: &mut S, content, _tx| {
                lens(s).apply(&path, Command::Insert(content.text().to_owned()));
            });
            true
        }
    }
}

/// The key of `path`'s find, replace or go-to-line field.
#[must_use]
pub fn field_key(path: &str, which: Field) -> String {
    format!("editor-field-{which:?}-{path}")
}

/// Scrolls to the caret's line, which its virtual row may not have drawn yet: just into view, or
/// (`jump`) to the middle of the code and the top of the document (`scrollToLine`,
/// `scrollToBlock`).
pub(super) fn show_caret(editors: &Editors, path: &str, jump: bool, tx: &mut Tx) {
    let (Some(doc), Some(pane)) = (editors.docs.docs.get(path), editors.panes.get(path)) else { return };
    let line = doc.editor.rope().char_to_line(doc.editor.selection().head);
    let caret = caret_key(path, line);
    if pane.preview {
        // The caret's block shows as source while the document has the keyboard.
        if jump { tx.scroll_key_to(caret, 0.0) } else { tx.scroll_into_view(caret) }
        return;
    }
    let (view, row) = (format!("editor-viewport-{path}"), format!("{}:{}/{caret}", pane.fold_gen, line / CHUNK));
    if jump { tx.scroll_center_in(view, row) } else { tx.scroll_into_view_in(view, row) }
}

pub(super) fn caret_key(path: &str, line: usize) -> String {
    format!("editor-line-{path}-{line}")
}

/// The style CodeMirror's `HighlightStyle` gives `tag`.
fn tag_span(t: &Tokens, tag: Tag, range: Range<usize>) -> Span {
    let s = &t.syntax;
    let span = Span::new(range.start, range.end);
    match tag {
        Tag::Keyword => span.color(s.keyword),
        Tag::Comment => span.color(s.comment).italic(),
        Tag::String => span.color(s.string),
        Tag::Number => span.color(s.number),
        Tag::Bool => span.color(s.bool),
        Tag::Function => span.color(s.function),
        Tag::Property => span.color(s.property),
        Tag::Definition => span.color(s.definition),
        Tag::Variable => span.color(s.variable),
        Tag::Type => span.color(s.type_),
        Tag::Operator => span.color(s.operator),
        Tag::Punctuation => span.color(s.punctuation),
        Tag::TagName => span.color(s.tag),
        Tag::AttributeName => span.color(s.attribute_name),
        Tag::AttributeValue => span.color(s.attribute_value),
        Tag::Heading => span.color(s.heading).bold(),
        Tag::Link => span.color(s.link),
        Tag::Emphasis => span.italic(),
        Tag::Strong => span.bold(),
    }
}

/// One 32-line chunk: each line's gutter number beside its wrapped rows.
fn chunk<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str, index: usize, gutter: f32) -> El {
    let first = index * CHUNK;
    let Some(lines) = Lines::read(get(s), path, first..first + CHUNK) else {
        return el();
    };
    let mut out = col().key(chunk_key(path, index)).w_full();
    for line in lines.range.clone() {
        out = out.child(line_row(&lines, lens, t, path, line, Some(gutter)));
    }
    out
}

/// What drawing a run of lines reads once: their colours, the selection, the find matches.
pub(super) struct Lines<'a> {
    editors: &'a Editors,
    pane: &'a super::Pane,
    doc: &'a model::editor::Doc,
    range: Range<usize>,
    spans: Vec<troupe_editor::highlight::LineSpans>,
    matches: Vec<Range<usize>>,
    brackets: Vec<(Range<usize>, bool)>,
    copies: Vec<Range<usize>>,
    fold_spans: Vec<troupe_editor::fold::Span>,
}

impl<'a> Lines<'a> {
    /// Lines `range` of `path` (clamped to the file), or None while the app holds no such file.
    pub(super) fn read(editors: &'a Editors, path: &str, range: Range<usize>) -> Option<Self> {
        let (doc, pane) = (editors.docs.docs.get(path)?, editors.panes.get(path)?);
        let rope = doc.editor.rope();
        let range = range.start..range.end.min(rope.len_lines());
        let spans = pane.highlights.borrow_mut().chunk(rope, range.clone()).to_vec();
        let matches = pane.find.as_ref().map(|bar| bar.matches(doc).ranges).unwrap_or_default();
        // The grammar name collapses SCSS into CSS. Bracket comments follow the file name.
        let lang = troupe_editor::highlight::bracket_language(path);
        let (brackets, copies) = cached_washes(pane, doc, lang, rope, range.clone());
        let fold_spans = pane.fold_spans(doc);
        Some(Self { editors, pane, doc, range, spans, matches, brackets, copies, fold_spans })
    }
}

/// Bracket and copy ranges for one buffer version and one caret. Shared by every chunk
/// and every Markdown code block, so a large file is scanned once per change.
pub(super) struct WashCache {
    revision: (u64, u64),
    anchor: usize,
    head: usize,
    brackets: Vec<(Range<usize>, bool)>,
    copies: Vec<Range<usize>>,
}

/// The washes that overlap `lines`, using the pane's cache when the text and caret are unchanged.
fn cached_washes(
    pane: &super::Pane,
    doc: &model::editor::Doc,
    lang: Option<&str>,
    rope: &troupe_editor::Rope,
    lines: Range<usize>,
) -> (Vec<(Range<usize>, bool)>, Vec<Range<usize>>) {
    let sel = doc.editor.selection();
    let revision = doc.version();
    let cached = pane.washes.borrow().as_ref().and_then(|cache| {
        (cache.revision == revision && cache.anchor == sel.anchor && cache.head == sel.head)
            .then(|| (cache.brackets.clone(), cache.copies.clone()))
    });
    let (brackets, copies) = if let Some(hit) = cached {
        hit
    } else {
        let brackets = if sel.is_empty() { bracket_washes(rope, sel.head, lang) } else { Vec::new() };
        let copies = all_copies(rope, sel);
        *pane.washes.borrow_mut() = Some(WashCache {
            revision,
            anchor: sel.anchor,
            head: sel.head,
            brackets: brackets.clone(),
            copies: copies.clone(),
        });
        (brackets, copies)
    };
    let len = rope.len_chars();
    let from = rope.line_to_char(lines.start.min(rope.len_lines()));
    let to = if lines.end >= rope.len_lines() { len } else { rope.line_to_char(lines.end) };
    let copies = copies.into_iter().filter(|found| found.end > from && found.start < to).collect();
    (brackets, copies)
}

/// The bracket next to an empty caret, and its mate, as char offsets into the file.
fn bracket_washes(rope: &troupe_editor::Rope, head: usize, lang: Option<&str>) -> Vec<(Range<usize>, bool)> {
    let len = rope.len_chars();
    if len == 0 {
        return Vec::new();
    }
    let head = head.min(len);
    // From the start of the file, so a block comment that opened above the scan
    // window is still a comment. The scan itself stops after 10,000 characters.
    let end = (head + 10_000).min(len);
    let window = rope.slice(0..end).to_string();
    let lex = troupe_editor::matching::Lex::for_language(lang);
    let Some(hit) = troupe_editor::matching::bracket_with(&window, head, lex) else {
        return Vec::new();
    };
    let mut out = vec![(hit.at, hit.matched)];
    if let Some(mate) = hit.mate {
        out.push((mate, hit.matched));
    }
    out
}

/// Every other copy of the selection in the file. More than 100 copies is none.
fn all_copies(rope: &troupe_editor::Rope, sel: troupe_editor::Selection) -> Vec<Range<usize>> {
    let range = sel.range();
    let qlen = range.end.saturating_sub(range.start);
    if sel.is_empty() || qlen == 0 || qlen > 200 {
        return Vec::new();
    }
    let query = rope.slice(range.clone()).to_string();
    let full = rope.slice(..).to_string();
    troupe_editor::matching::copies_in(&full, &query, Some(range))
}

/// One line's wrapped rows, beside its gutter number when `gutter` is set: the match and
/// selection washes, the coloured text, the caret and the input method's composition.
pub(super) fn line_row<S: 'static>(lines: &Lines, lens: Lens<S>, t: &'static Tokens, path: &str, line: usize, gutter: Option<f32>) -> El {
    if gutter.is_some() && troupe_editor::fold::hidden(&lines.fold_spans, &lines.pane.closed, line) {
        return row().key(caret_key(path, line)).w_full().h(0.0);
    }
    let (doc, pane) = (lines.doc, lines.pane);
    let rope = doc.editor.rope();
    let sel = doc.editor.selection();
    let caret_line = rope.char_to_line(sel.head);
    let focused = lines.editors.focused.as_deref() == Some(path);
    let c = &t.colors;
    let line_start = rope.line_to_char(line);
    let len = line_len(rope, line);
    let content: String = rope.slice(line_start..line_start + len).to_string();
    let starts = if pane.columns > 0 { wrap::rows(content.chars(), pane.columns) } else { vec![0] };
    let height = starts.len() as f32 * LINE;
    let active = line == caret_line;
    let mut body = el().key(caret_key(path, line)).grow(1.0).h(height).min_w(0.0);
    if active && gutter.is_some() {
        body = body.fill(c.foreground.alpha(0.03));
    }
    let line_spans = lines.spans.get(line - lines.range.start).cloned().unwrap_or_default();
    let width = |from: usize, to: usize| doc.editor.columns_between(line_start + from, line_start + to) as f32 * advance();
    let x_of = |col: usize, row: usize| PAD_LEFT + width(starts[row], col);
    let row_of = |col: usize| starts.iter().rposition(|s| *s <= col).unwrap_or(0);
    // Match washes, then the selection, then the text, then the caret.
    let char_range = line_start..line_start + len;
    let mut washes: Vec<(Range<usize>, Color)> = Vec::new();
    for (range, matched) in &lines.brackets {
        let colour = if *matched { c.primary.alpha(0.28) } else { c.destructive.alpha(0.28) };
        washes.push((range.clone(), colour));
    }
    for range in &lines.copies {
        washes.push((range.clone(), c.success.alpha(0.22)));
    }
    for m in &lines.matches {
        let selected = m.start == sel.range().start && m.end == sel.range().end;
        washes.push((m.clone(), if selected { c.warning.alpha(0.4) } else { c.warning.alpha(0.15) }));
    }
    if !sel.is_empty() {
        washes.push((sel.range(), c.foreground.alpha(0.14)));
    }
    for (range, colour) in washes {
        if range.end < char_range.start || range.start > char_range.end {
            continue;
        }
        let from = range.start.max(char_range.start) - line_start;
        let to = range.end.min(char_range.end) - line_start;
        let past_end = range.end > char_range.end && range.start <= char_range.end;
        if from > to || (from == to && !past_end) {
            continue;
        }
        let (r0, r1) = (row_of(from), row_of(to));
        for r in r0..=r1 {
            let a = if r == r0 { from } else { starts[r] };
            let b = if r == r1 { to } else { starts.get(r + 1).copied().unwrap_or(len) };
            let extra = if r == r1 && past_end { advance() } else { 0.0 };
            let w = width(a, b) + extra;
            if w > 0.0 {
                body = body.child(el().absolute(x_of(a, r), r as f32 * LINE).size(w, LINE).fill(colour));
            }
        }
    }
    // One pass over the line: each row's byte range, and the spans walked in order, so a
    // long line costs its length, not its length times its rows.
    let bytes = row_bytes(&content, &starts);
    let mut first_span = 0;
    for (r, pair) in bytes.windows(2).enumerate() {
        let (byte_start, byte_end) = (pair[0], pair[1]);
        let piece = &content[byte_start..byte_end];
        while line_spans.get(first_span).is_some_and(|(range, _)| range.end <= byte_start) {
            first_span += 1;
        }
        let row_spans: Vec<Span> = line_spans[first_span..]
            .iter()
            .take_while(|(range, _)| range.start < byte_end)
            .filter(|(range, _)| range.end > byte_start)
            .map(|(range, tag)| tag_span(t, *tag, range.start.max(byte_start) - byte_start..range.end.min(byte_end) - byte_start))
            .collect();
        body = body.child(
            text(piece.to_owned())
                .font(FONT)
                .color(c.foreground)
                .spans(row_spans)
                .absolute(PAD_LEFT, r as f32 * LINE),
        );
    }
    if active && focused {
        let col_in = sel.head - line_start;
        let r = row_of(col_in);
        let x = x_of(col_in, r);
        body = body.child(el().absolute(x, r as f32 * LINE + 1.0).size(2.0, LINE - 2.0).fill(c.primary).ime_cursor());
        if let Some(preedit) = &pane.preedit {
            body = body.child(
                text(preedit.clone())
                    .font(FONT)
                    .color(c.foreground)
                    .spans(vec![Span { underline: Some(c.foreground), ..Span::new(0, preedit.len()) }])
                    .fill(c.background)
                    .absolute(x, r as f32 * LINE),
            );
        }
    }
    if gutter.is_some()
        && let Some(span) = troupe_editor::fold::opening(&lines.fold_spans, line)
        && lines.pane.closed.contains(&span.start)
    {
        let last = starts.len().saturating_sub(1);
        let mark = path.to_owned();
        body = body.child(
            text("…")
                .font(FONT)
                .color(c.muted_foreground)
                .key(format!("editor-folded-{path}-{line}"))
                .role("button")
                .label("folded code")
                .help("unfold")
                .absolute(x_of(len, last) + 4.0, last as f32 * LINE)
                .on_press(move |s: &mut S| lens(s).toggle_fold(&mark, line)),
        );
    }
    let pressed = path.to_owned();
    let rows = starts.clone();
    body = body.on_drag(move |s: &mut S, d: &mut Drag, tx| press(s, lens, &pressed, line, &rows, d, tx.mods().shift));
    let mut out = row().w_full().h(height);
    if let Some(gutter) = gutter {
        let number = text((line + 1).to_string())
            .font(FONT)
            .color(if active { c.foreground } else { c.muted_foreground });
        let mut slot = row()
            .w(gutter)
            .h(height)
            .fill(c.card)
            .border_sides([0.0, 1.0, 0.0, 0.0], c.border)
            .items_start()
            .child(row().w(gutter - 14.0 - 3.0).justify_end().child(number));
        if let Some(span) = troupe_editor::fold::opening(&lines.fold_spans, line) {
            let closed = lines.pane.closed.contains(&span.start);
            let phrase = if closed { "Unfold line" } else { "Fold line" };
            let glyph = if closed { "›" } else { "⌄" };
            let mark = path.to_owned();
            slot = slot.child(
                row()
                    .key(format!("editor-fold-{path}-{line}"))
                    .role("button")
                    .label(glyph)
                    .help(phrase)
                    .w(14.0)
                    .h(LINE)
                    .center()
                    .child(text(glyph).font(FONT).color(c.muted_foreground).label(glyph))
                    .on_press(move |s: &mut S| lens(s).toggle_fold(&mark, line)),
            );
        } else {
            slot = slot.child(el().w(14.0).h(LINE));
        }
        out = out.child(slot);
    }
    out.child(body)
}

/// The byte offset of each row start in `content`, then its length: `starts` are char offsets
/// in order, read in one pass.
pub(super) fn row_bytes(content: &str, starts: &[usize]) -> Vec<usize> {
    let mut out = Vec::with_capacity(starts.len() + 1);
    let mut next = starts.iter().peekable();
    for (char_index, (byte, _)) in content.char_indices().enumerate() {
        while next.next_if(|s| **s <= char_index).is_some() {
            out.push(byte);
        }
    }
    out.extend(next.map(|_| content.len()));
    out.push(content.len());
    out
}

/// A press or drag on `line`'s text at the pointer.
fn press<S>(s: &mut S, lens: Lens<S>, path: &str, line: usize, starts: &[usize], d: &Drag, shift: bool) {
    let editors = lens(s);
    let Some(doc) = editors.docs.docs.get(path) else { return };
    let rope = doc.editor.rope();
    // A drag past this line's box keeps counting rows into the lines around it.
    let mut line = line as isize;
    let mut row = (d.y / LINE).floor() as isize;
    let mut starts = starts.to_vec();
    while row < 0 && line > 0 {
        line -= 1;
        starts = row_starts(editors, path, line as usize);
        row += starts.len() as isize;
    }
    while row >= starts.len() as isize && (line as usize) + 1 < rope.len_lines() {
        row -= starts.len() as isize;
        line += 1;
        starts = row_starts(editors, path, line as usize);
    }
    let line = line.max(0) as usize;
    let row = row.clamp(0, starts.len() as isize - 1) as usize;
    let len = line_len(rope, line);
    let row_end = starts.get(row + 1).map_or(len, |n| n.saturating_sub(1).max(starts[row]));
    let start = rope.line_to_char(line);
    let spot = doc.editor.spot_at(start + starts[row], (d.x - PAD_LEFT) / advance(), start + row_end);
    let command = match d.phase {
        Phase::Down => Command::Press { spot, clicks: d.clicks, shift },
        Phase::Move => Command::Drag(spot),
        Phase::Up => return,
    };
    editors.focused = Some(path.to_owned());
    editors.apply(path, command);
}

fn row_starts(editors: &Editors, path: &str, line: usize) -> Vec<usize> {
    let (Some(doc), Some(pane)) = (editors.docs.docs.get(path), editors.panes.get(path)) else {
        return vec![0];
    };
    let rope = doc.editor.rope();
    let start = rope.line_to_char(line);
    let content = rope.slice(start..start + line_len(rope, line));
    if pane.columns == 0 { vec![0] } else { wrap::rows(content.chars(), pane.columns) }
}

/// `EditorDraftConflictBanner`.
fn conflict_bar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str) -> El {
    let c = &t.colors;
    let (keep, disk) = (path.to_owned(), path.to_owned());
    row()
        .key(format!("editor-draft-conflict-{path}"))
        .role("alert")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .fill(c.warning.alpha(0.1))
        .border_sides([0.0, 0.0, 1.0, 0.0], c.warning.alpha(0.5))
        .child(text("An unsaved draft differs from the newer file on disk.").font(TEXT_XS).color(c.warning))
        .child(
            row()
                .gap(8.0)
                .child(crate::Button::new("Keep my draft").size(crate::ButtonSize::Xs).build(t).key("editor-keep-draft").on_press(move |s: &mut S| {
                    lens(s).step(model::editor::Event::ResolveDraft { path: keep.clone(), keep_draft: true });
                }))
                .child(
                    crate::Button::new("Use disk version")
                        .variant(crate::ButtonVariant::Secondary)
                        .size(crate::ButtonSize::Xs)
                        .build(t)
                        .key("editor-use-disk")
                        .on_press(move |s: &mut S| {
                            lens(s).step(model::editor::Event::ResolveDraft { path: disk.clone(), keep_draft: false });
                        }),
                ),
        )
}

/// Whether a key in a find field is the field's own (Enter, Escape).
pub(super) fn on_field_key<S: 'static>(s: &mut S, lens: Lens<S>, path: &str, which: Field, key: &rune::KeyEvent, tx: &mut Tx) -> bool {
    let editors = lens(s);
    match editors.field_chord(path, key) {
        Outcome::Focus(next) => {
            tx.focus(field_key(path, next), false);
            return true;
        }
        Outcome::Ignored => {}
        _ => return true,
    }
    match (&key.key, which) {
        (Key::Escape, _) => {
            editors.close_find(path);
            tx.focus(surface_key(path), false);
            true
        }
        (Key::Enter, Field::GoTo) => {
            if editors.go_to_line(path) {
                tx.focus(surface_key(path), false);
                show_caret(editors, path, true, tx);
            }
            true
        }
        (Key::Enter, Field::Query) => {
            editors.find_step(path, !key.mods.shift);
            show_caret(editors, path, false, tx);
            true
        }
        (Key::Enter, Field::Replace) => {
            editors.replace_next(path);
            true
        }
        _ => false,
    }
}

/// The field for `which`.
pub(super) fn field<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, edit: &rune::TextEdit, which: Field, label: &str, width: f32) -> El {
    let c = &t.colors;
    let (edited, keyed) = (path.to_owned(), path.to_owned());
    text_input(edit, TEXT_XS)
        .key(field_key(path, which))
        .single_line()
        .align_y(rune::Align::Center)
        .label(label.to_owned())
        .placeholder(label.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w(width)
        .px(8.0)
        .py(4.0)
        .on_edit_menu(move |s: &mut S| lens(s).field(&edited, which))
        .on_input_key(move |s: &mut S, key, tx| on_field_key(s, lens, &keyed, which, key, tx))
}
