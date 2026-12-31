//! The Markdown editor (`MarkdownEditor.tsx`, which is BlockNote on the web): the file drawn
//! as a document, one top-level block at a time (`model::editor::markdown`). Every block is
//! rendered, mermaid fences as diagrams, except the block under the caret, which shows its
//! source lines in the code editor's rows and takes the keys. The buffer is the file's text,
//! so an edit changes only what was typed and an unedited file saves byte for byte.

use rune::{Drag, El, Phase, ScrollSpec, Tx, col, el, row, text};
use theme::Tokens;
use troupe_editor::{Command, Selection};

use crate::ThinBar as _;
use super::document::{self, Flow, Page};
use super::{Editors, HtmlMode};
use super::view::{Get, Lens, Lines, PreviewHost, line_row};
use crate::base::diff_stat_counts::tabular;
use crate::type_::{TEXT_TOUCH, TEXT_XS, TEXT_XS_MEDIUM};
use model::editor::markdown::{self as md, Block, Kind};

/// What one stretch of the document draws as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    /// Block `index`, rendered.
    Rendered(usize),
    /// Lines in source: the block under the caret, or the blank line it sits on.
    Source(std::ops::Range<usize>),
}

/// The document's pieces in order, with the caret's block (or blank line) in source when
/// `editing`.
pub(super) fn pieces(blocks: &[Block], caret_line: usize, editing: bool) -> Vec<Piece> {
    let active = editing.then(|| md::at_line(blocks, caret_line)).flatten();
    let mut out = Vec::with_capacity(blocks.len() + 1);
    let mut blank_shown = !editing || active.is_some();
    for (i, block) in blocks.iter().enumerate() {
        if !blank_shown && caret_line < block.lines.start {
            out.push(Piece::Source(caret_line..caret_line + 1));
            blank_shown = true;
        }
        // Front matter stays the properties editor. React never turns it into source lines.
        let source = active == Some(i) && block.kind != Kind::Frontmatter;
        out.push(if source { Piece::Source(block.lines.clone()) } else { Piece::Rendered(i) });
    }
    if !blank_shown {
        out.push(Piece::Source(caret_line..caret_line + 1));
    }
    out
}

/// The document view of `path`, below the toolbar.
pub(super) fn preview<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str, host: &PreviewHost<'_, S>) -> El {
    let editors = get(s);
    let (Some(doc), Some(pane)) = (editors.docs.docs.get(path), editors.panes.get(path)) else {
        return el();
    };
    let c = &t.colors;
    let rope = doc.editor.rope();
    let blocks = pane.blocks(doc);
    let caret_line = rope.char_to_line(doc.editor.selection().head);
    let editing = editors.focused.as_deref() == Some(path);
    let layout = Page::new(pane.surface, host.phone, host.full_width);
    let mut page = layout.column().key(format!("markdown-page-{path}"));
    // Each Mermaid fence's ordinal, so its zoom stays with the diagram and not with the line
    // it starts on: editing above it moves the line but not the diagram.
    let mut diagrams = 0usize;
    let diagram_at: Vec<Option<usize>> = blocks
        .iter()
        .map(|block| match block.kind {
            Kind::Fence { mermaid: true } => {
                diagrams += 1;
                Some(diagrams - 1)
            }
            _ => None,
        })
        .collect();
    let mut prev = None;
    for (n, piece) in pieces(&blocks, caret_line, editing).into_iter().enumerate() {
        let (flow, drawn) = match piece {
            Piece::Source(lines) => {
                let flow = md::at_line(&blocks, lines.start).map_or(Flow::Text, |i| document::flow(&blocks[i], &md::source(rope, &blocks[i])));
                (flow, source(editors, lens, t, path, lines, n, document::gap(prev, flow)))
            }
            Piece::Rendered(i) => {
                let src = md::source(rope, &blocks[i]);
                let flow = document::flow(&blocks[i], &src);
                let block = Drawn { index: i, block: &blocks[i], src, flow, diagram: diagram_at[i], narrow: layout.narrow };
                (flow, rendered(editors, t, lens, path, rope, block, host).mt(document::gap(prev, flow)))
            }
        };
        page = page.child(drawn);
        prev = Some(flow);
    }
    let end = path.to_owned();
    let tail = el().key(format!("markdown-tail-{path}")).w_full().h(120.0).on_drag(move |s: &mut S, d: &mut Drag, tx| {
        if d.phase == Phase::Down {
            let editors = lens(s);
            let at = editors.docs.docs.get(&end).map_or(0, |doc| doc.editor.rope().len_chars());
            editors.press(&end, at, false);
            tx.focus(super::surface_key(&end), false);
        }
    });
    let viewport = col()
        .key(format!("editor-viewport-{path}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset(pane.toc.progress.hook(c.muted_foreground))
        .child(row().w_full().justify_center().child(page))
        .child(tail)
        .thin_bar(t);
    col().w_full().grow(1.0).min_h(0.0).fill(crate::glass::pane(c.background)).child(viewport)
}

/// Lines in source, as the code editor draws them without its gutter, `gap` below what is above.
/// The wash runs past the column on every side, so the text stays where the block had it.
#[allow(clippy::too_many_arguments)]
fn source<S: 'static>(editors: &Editors, lens: Lens<S>, t: &'static Tokens, path: &str, lines: std::ops::Range<usize>, n: usize, gap: f32) -> El {
    let Some(read) = Lines::read(editors, path, lines.clone()) else {
        return el();
    };
    // No `w_full`: the column stretches it, and the negative margins widen that.
    let mut out = col()
        .key(format!("markdown-source-{n}"))
        .mx(-12.0)
        .px(12.0 - super::view::PAD_LEFT)
        .mt(gap - 4.0)
        .mb(-4.0)
        .py(4.0)
        .radius(6.0)
        .fill(t.colors.foreground.alpha(0.04));
    for line in lines {
        out = out.child(line_row(&read, lens, t, path, line, None));
    }
    out
}

/// One block to draw, and what the page knows about it.
struct Drawn<'a> {
    index: usize,
    block: &'a Block,
    src: String,
    flow: Flow,
    /// Its place among the page's Mermaid diagrams.
    diagram: Option<usize>,
    narrow: bool,
}

/// A block drawn as the reader sees it; a press puts the caret at its start.
fn rendered<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, rope: &troupe_editor::Rope, drawn: Drawn<'_>, host: &PreviewHost<'_, S>) -> El {
    let Drawn { index, block, src, flow, diagram, narrow } = drawn;
    let start = rope.line_to_char(block.lines.start);
    let body = if flow == Flow::Properties {
        super::frontmatter::panel(editors, t, lens, path, &src, narrow)
    } else {
        let mut hooks = hooks(path, editors.images.as_ref(), host.on_link.as_ref());
        hooks.copied = host.copied.clone();
        hooks.on_copy = host.on_copy.clone();
        let mut markdown = crate::markdown::markdown::<S>(t, src, false, &hooks);
        if let (Some(diagrams), Some(ordinal)) = (host.diagrams.as_ref(), diagram) {
            let key = format!("editor-diagram-{path}-{ordinal}");
            markdown = crate::markdown::diagram_controls(t, markdown, &key, diagrams);
        }
        let style = document::style(t, narrow);
        if flow == Flow::Table {
            document::table(t, markdown, style)
        } else {
            let key = format!("{path}:{index}");
            markdown.code_frame(move |code, frame| document::code::<S>(t, code, &format!("{key}:{}", frame.index), frame.language.unwrap_or(""), frame.source, &hooks)).render(&style)
        }
    };
    let pressed = path.to_owned();
    let mut block_el = col()
        .key(format!("markdown-block-{index}-{}", block.lines.start))
        .w_full()
        .min_w(0.0)
        .child(body);
    // A press on the properties editor stays in its fields. Other blocks put the caret
    // at their start so the block becomes source. A Mermaid diagram's stage takes the press
    // for its pan and its zoom controls, so it stays a diagram until the view switches.
    if flow != Flow::Properties && diagram.is_none() {
        block_el = block_el.on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                lens(s).press(&pressed, start, false);
                tx.focus(super::surface_key(&pressed), false);
            }
        });
    }
    block_el
}

/// The preview's Markdown hooks: images resolve against `path` through the app's store, and a
/// link press goes to the app's `on_link` (`createExternalLinkClickExtension`: the click is
/// claimed so the link never opens itself). A Mermaid fence gets the document view's pan and
/// zoom from [`crate::markdown::diagram_controls`], so `Hooks::diagrams` stays unset (that is
/// chat's stage).
pub(super) fn hooks<S>(path: &str, images: Option<&super::Images>, on_link: Option<&crate::markdown::OnLink<S>>) -> crate::markdown::Hooks<S> {
    let mut hooks = crate::markdown::Hooks::default();
    if let Some(on_link) = on_link {
        hooks.on_link = on_link.clone();
        hooks.href_as_written = true;
    }
    if let Some(images) = images.cloned() {
        let file = path.to_owned();
        hooks.images = std::rc::Rc::new(move |src: &str| images(&file, src));
    }
    hooks
}

/// The phone shell's editor state the toolbar's Save button reads (`EditorToolbar`).
#[derive(Clone, Copy)]
pub(super) struct Shell {
    pub phone: bool,
    pub dirty: bool,
    pub saving: bool,
    /// A locked buffer (an unresolved draft conflict, or not loaded): Save stays disabled.
    pub read_only: bool,
}

/// The toolbar of a Markdown file (`EditorToolbar`): its folder and name, the
/// Preview / Source switch, `width` (the full-width toggle, where the page has one), the
/// outline toggle, and the phone shell's Save button.
#[allow(clippy::too_many_arguments)]
pub(super) fn toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, preview: bool, shell: Shell, width: Option<El>, toc_open: bool, stats: Option<String>) -> El {
    let picked = path.to_owned();
    let switch = icon_switch(t, path, &[PREVIEW, SOURCE], usize::from(!preview), move |s: &mut S, i| lens(s).set_preview(&picked, i == 0));
    let outline = super::outline::toggle(t, lens, path, shell.phone, toc_open);
    let tools = width.into_iter().chain([outline]).collect();
    bar(t, lens, path, switch, shell, tools, stats)
}

/// The toolbar of an HTML file: Preview / Split / Source, without Split on a phone, where
/// a split file shows its preview (`EditorToolbar`'s mobile shell).
pub(super) fn html_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, mode: HtmlMode, shell: Shell) -> El {
    let modes: Vec<HtmlMode> = HtmlMode::ALL.into_iter().filter(|m| !shell.phone || *m != HtmlMode::Split).collect();
    let segments: Vec<Segment> = modes.iter().map(|m| match m {
        HtmlMode::Preview => PREVIEW,
        HtmlMode::Split => SPLIT,
        HtmlMode::Source => SOURCE,
    }).collect();
    let shown = mode.on_phone(shell.phone);
    let active = modes.iter().position(|m| *m == shown).unwrap_or(0);
    let picked = path.to_owned();
    let switch = icon_switch(t, path, &segments, active, move |s: &mut S, i| {
        if let Some(mode) = modes.get(i) {
            lens(s).set_html_mode(&picked, *mode);
        }
    });
    bar(t, lens, path, switch, shell, Vec::new(), None)
}

/// The toolbar of a source file: Source is its only view mode, so the switch
/// is inert; the phone shell's Save button is the same (`EditorToolbar`).
pub(super) fn source_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, shell: Shell) -> El {
    let switch = icon_switch(t, path, &[SOURCE], 0, |_: &mut S, _| {});
    bar(t, lens, path, switch, shell, Vec::new(), None)
}

/// The toolbar row: the file's folder and name, its word count, then `switch`, the page's
/// `tools` behind a divider, and the shell actions.
fn bar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, switch: El, shell: Shell, tools: Vec<El>, stats: Option<String>) -> El {
    let c = &t.colors;
    let mut parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let name = parts.pop().unwrap_or(path).to_owned();
    // The path gives way first, so a phone's Save stays on the screen.
    let mut crumbs = row().gap(6.0).items_center().min_w(0.0).shrink();
    if let Some(folder) = parts.pop() {
        crumbs = crumbs
            .child(text(folder.to_owned()).font(TEXT_XS).color(c.muted_foreground.alpha(0.7)).truncate().min_w(0.0).shrink())
            .child(rune::icon(&theme::icons::CHEVRON_RIGHT, 12.0).color(c.muted_foreground.alpha(0.7)));
    }
    crumbs = crumbs.child(text(name).font(TEXT_XS_MEDIUM).color(c.muted_foreground).truncate().min_w(0.0).shrink());
    if let Some(stats) = stats {
        crumbs = crumbs
            .child(el().key(format!("editor-doc-stats-dot-{path}")).w(3.0).h(3.0).radius(1.5).fill(c.muted_foreground.alpha(0.4)).a11y_hidden())
            .child(
                text(stats)
                    .key(format!("editor-doc-stats-{path}"))
                    // `tabular-nums`: React's stats label sets `'tnum' 1`.
                    .font(tabular(TEXT_XS))
                    .color(c.muted_foreground.alpha(0.7)),
            );
    }
    row()
        .key(format!("editor-toolbar-{path}"))
        .w_full()
        .h(40.0)
        .pl(16.0)
        .pr(6.0)
        .items_center()
        .justify_between()
        .gap(8.0)
        .fill(c.background)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(crumbs)
        .child({
            let mut actions = row().items_center().gap(6.0).child(switch);
            if !tools.is_empty() && !shell.phone {
                actions = actions.child(el().w(1.0).h(16.0).fill(c.border).a11y_hidden());
            }
            actions.children(tools).child(save_button(t, lens, path, shell))
        })
}

/// The mobile shell's explicit Save (`EditorToolbar`): 44 px touch target, disabled until
/// the buffer is dirty, while its write is in flight, and while the buffer is read-only.
fn save_button<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, shell: Shell) -> El {
    if !shell.phone {
        return el();
    }
    let c = &t.colors;
    let enabled = shell.dirty && !shell.saving && !shell.read_only;
    let ink = if enabled { c.foreground } else { c.muted_foreground };
    let label = format!("Save {}", path.rsplit(['/', '\\']).next().unwrap_or(path));
    let saved = path.to_owned();
    let mut button = row()
        .disabled(!enabled)
        .key(format!("editor-save-{path}"))
        .role("button")
        .label(label)
        .min_w(44.0)
        .h(44.0)
        .px(12.0)
        .center()
        .gap(4.0)
        .radius(8.0)
        .help(if shell.read_only {
            "Read-only".to_owned()
        } else if shell.dirty {
            "Save file".to_owned()
        } else {
            "No unsaved changes".to_owned()
        })
        .child(rune::icon(&theme::icons::SAVE, 12.0).color(ink).a11y_hidden())
        .child(text("Save").font(TEXT_TOUCH).color(ink));
    if enabled {
        // The ghost button's wash (`secondary` is the card's own fill in dark themes), and a
        // press on top, since a finger has no hover. Not `ui::Button`: its touch label is 14/500,
        // where this phone label keeps the touch ramp (TEXT_TOUCH).
        button = button
            .hover(c.foreground.alpha(crate::base::button::GHOST_HOVER))
            .press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .on_press(move |s: &mut S| lens(s).save(&saved));
    } else {
        // The ghost's disabled opacity.
        button = button.opacity(0.5).focusable(false);
    }
    button
}

impl Editors {
    /// Shows `path` as a document (true) or as source.
    pub fn set_preview(&mut self, path: &str, preview: bool) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.preview = preview && (pane.markdown || pane.svg);
        }
    }

    /// Shows the HTML file `path` as its preview, split, or source.
    pub fn set_html_mode(&mut self, path: &str, mode: HtmlMode) {
        if let Some(pane) = self.panes.get_mut(path)
            && pane.html
        {
            pane.html_mode = mode;
        }
    }

    /// The HTML file `path`'s view, or None for any other file.
    #[must_use]
    pub fn html_mode(&self, path: &str) -> Option<HtmlMode> {
        self.panes.get(path).filter(|p| p.html).map(|p| p.html_mode)
    }

    /// Whether `path` shows as a document.
    #[must_use]
    pub fn previewing(&self, path: &str) -> bool {
        self.panes.get(path).is_some_and(|p| p.preview)
    }

    /// Puts the caret at the start of `path`'s Markdown block `index` (a press on it).
    pub fn edit_block(&mut self, path: &str, index: usize) {
        let Some(doc) = self.docs.docs.get(path) else { return };
        let blocks = md::blocks(doc.editor.rope());
        if let Some(block) = blocks.get(index) {
            let at = doc.editor.rope().line_to_char(block.lines.start);
            self.focused = Some(path.to_owned());
            self.apply(path, Command::Select(Selection::caret(at)));
        }
    }
}

/// Whether `path` opens in the Markdown editor (`textPreviewForPath`).
#[must_use]
pub fn is_markdown(path: &str) -> bool {
    extension_is(path, "md")
}

/// Whether `path` opens as an SVG preview (`textPreviewForPath` kind `svg`).
#[must_use]
pub fn is_svg(path: &str) -> bool {
    extension_is(path, "svg")
}

fn extension_is(path: &str, want: &str) -> bool {
    path.rsplit(['/', '\\']).next().and_then(|n| n.rsplit_once('.')).is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case(want))
}

/// The SVG file's preview: the drawing centered, as an `<img>` of the buffer (`SvgPreview`).
/// Scripts in the file do not run. `image` is the raster the app made from `text`.
/// The SVG's own width and height, in points. An `<img>` shows the file at this size.
pub fn svg_points(text: &str) -> (f32, f32) {
    let tag = svg_root_tag(text).unwrap_or("");
    let w = svg_length(tag, "width");
    let h = svg_length(tag, "height");
    if let (Some(w), Some(h)) = (w, h) {
        return (w, h);
    }
    if let Some(box_size) = svg_view_box(tag) {
        return box_size;
    }
    (w.unwrap_or(300.0), h.unwrap_or(150.0))
}

/// The root `<svg ...>` start tag, without its closing `>`. Nested tags are not included.
fn svg_root_tag(text: &str) -> Option<&str> {
    let start = text.find("<svg")?;
    let after = start + 4;
    let next = text[after..].chars().next();
    if next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let mut quote = None;
    for (i, c) in text[after..].char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(&text[start..after + i]),
            _ => {}
        }
    }
    None
}

/// A length attribute of `tag`. `stroke-width` does not match `width`. `100%` and other units are skipped.
fn svg_length(tag: &str, name: &str) -> Option<f32> {
    attr_value(tag, name).and_then(length_px)
}

/// The quoted value of attribute `name` in `tag`. The name must start after whitespace.
fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    let mut seen = 0;
    while let Some(rel) = rest.find(name) {
        let i = seen + rel;
        let before = tag[..i].chars().next_back().is_none_or(|c| c.is_ascii_whitespace());
        let after = i + name.len();
        let boundary = tag[after..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        if before && boundary {
            let tail = tag[after..].trim_start();
            if let Some(tail) = tail.strip_prefix('=') {
                if let Some(value) = quoted(tail.trim_start()) {
                    return Some(value);
                }
            }
        }
        let next = rel + name.len();
        seen += next;
        rest = &rest[next..];
    }
    None
}

fn quoted(text: &str) -> Option<&str> {
    let quote = text.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &text[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(&rest[..end])
}

/// A bare number or a `px` length, at most 4096. Percentages and other units are not a pixel size.
fn length_px(value: &str) -> Option<f32> {
    let value = strip_px(value.trim());
    if value.is_empty() || value.chars().any(|c| !(c.is_ascii_digit() || c == '.')) {
        return None;
    }
    let n: f32 = value.parse().ok()?;
    (n > 0.0 && n <= 4096.0).then_some(n)
}

/// Drops a trailing `px` by characters, so a value like `10€` cannot split a byte.
fn strip_px(value: &str) -> &str {
    let mut chars = value.char_indices().rev();
    let Some((_, c2)) = chars.next() else { return value };
    let Some((i1, c1)) = chars.next() else { return value };
    if c1.eq_ignore_ascii_case(&'p') && c2.eq_ignore_ascii_case(&'x') { &value[..i1] } else { value }
}

fn svg_view_box(tag: &str) -> Option<(f32, f32)> {
    let value = attr_value(tag, "viewBox")?;
    let nums: Vec<f32> = value.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 && nums[2] <= 4096.0 && nums[3] <= 4096.0 {
        Some((nums[2], nums[3]))
    } else {
        None
    }
}

pub(super) fn svg_preview(t: &'static Tokens, name: &str, image: Option<&rune::Image>, width: f32, height: f32) -> El {
    let mut picture = el().key("svg-preview").role("img").label(name.to_owned()).absolute(0.0, 0.0).size(width, height);
    if let Some(image) = image
        && image.size().is_some()
    {
        picture = picture.pixels(image.pixels());
    }
    let drawn = el().size(width, height).child(checkerboard(t, width, height)).child(picture);
    col()
        .key("svg-preview-frame")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.colors.background)
        .padding(16.0)
        .center()
        .child(drawn)
}

/// The img's checkerboard (`CHECKERBOARD_CLASS`): 8 px squares of `muted` on `background`.
/// A large drawing uses larger squares, at most 16 along each side, so the frame stays small.
fn checkerboard(t: &'static Tokens, width: f32, height: f32) -> El {
    const CELL: f32 = 8.0;
    const MAX: i32 = 16;
    let cols = ((width / CELL).ceil() as i32).clamp(1, MAX);
    let rows = ((height / CELL).ceil() as i32).clamp(1, MAX);
    let cw = width / cols as f32;
    let rh = height / rows as f32;
    let mut board = el().key("svg-checker").size(width, height).fill(t.colors.background).a11y_hidden();
    for y in 0..rows {
        for x in 0..cols {
            if (x + y) % 2 == 0 {
                board = board.child(el().absolute(x as f32 * cw, y as f32 * rh).size(cw, rh).fill(t.colors.muted));
            }
        }
    }
    board
}

/// Preview / Source for an SVG, without the Markdown outline (`VIEW_MODES` `preview`, `code`).
pub(super) fn svg_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, preview: bool, shell: Shell) -> El {
    let picked = path.to_owned();
    let switch = icon_switch(t, path, &[PREVIEW, SOURCE], usize::from(!preview), move |s: &mut S, i| lens(s).set_preview(&picked, i == 0));
    bar(t, lens, path, switch, shell, Vec::new(), None)
}

/// One view mode of `EditorToolbar`'s `VIEW_MODE_SEGMENTS`: its word, its tooltip and its icon.
#[derive(Clone, Copy)]
struct Segment {
    label: &'static str,
    title: &'static str,
    icon: &'static rune::Icon,
}

const PREVIEW: Segment = Segment { label: "Preview", title: "Switch to preview mode", icon: &theme::icons::EYE };
const SPLIT: Segment = Segment { label: "Split", title: "Show source and preview side by side", icon: &theme::icons::COLUMNS2 };
const SOURCE: Segment = Segment { label: "Source", title: "Switch to source mode", icon: &theme::icons::CODE2 };

/// The view-mode track: each mode's icon, word and tooltip (`EditorToolbar`).
fn icon_switch<S: 'static>(t: &'static Tokens, path: &str, items: &[Segment], active: usize, on_pick: impl Fn(&mut S, usize) + Clone + 'static) -> El {
    let c = &t.colors;
    let mut track = row().role("tablist").label("View mode").gap(2.0).padding(3.0).radius(8.0).fill(c.card).border(1.0, c.border);
    for (i, Segment { label: name, title, icon: glyph }) in items.iter().enumerate() {
        let on = i == active;
        let ink = if on { c.foreground } else { c.muted_foreground };
        let mut seg = row()
            .key(crate::Segmented::segment_key(&format!("editor-view-mode-{path}"), i))
            .role("tab")
            .label((*name).to_owned())
            .help(*title)
            .checked(on)
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .center()
            .radius(6.0)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(rune::icon(glyph, 12.0).color(ink).a11y_hidden())
            .child(text((*name).to_owned()).font(TEXT_XS_MEDIUM).color(ink));
        let pick = on_pick.clone();
        seg = seg.on_press(move |s: &mut S| pick(s, i));
        if on {
            seg = crate::paint::shadows(seg.fill(c.keycap_fill), &t.shadows.keycap_shadow);
        }
        track = track.child(seg);
    }
    track
}
