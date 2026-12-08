//! The Markdown editor (`MarkdownEditor.tsx`, which is BlockNote on the web): the file drawn
//! as a document, one top-level block at a time (`model::editor::markdown`). Every block is
//! rendered, mermaid fences as diagrams, except the block under the caret, which shows its
//! source lines in the code editor's rows and takes the keys. The buffer is the file's text,
//! so an edit changes only what was typed and an unedited file saves byte for byte.

use rune::{Drag, El, Phase, ScrollSpec, Tx, col, el, row, text};
use theme::Tokens;
use troupe_editor::{Command, Selection};

use super::{Editors, HtmlMode};
use super::view::{Get, Lens, Lines, line_row};
use crate::type_::{mono, sans};
use model::editor::markdown::{self as md, Block, Kind};

/// The document column's widest measure and its side padding.
pub(super) const MEASURE: f32 = 760.0;
pub(super) const PAD_X: f32 = 48.0;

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
        out.push(if active == Some(i) { Piece::Source(block.lines.clone()) } else { Piece::Rendered(i) });
    }
    if !blank_shown {
        out.push(Piece::Source(caret_line..caret_line + 1));
    }
    out
}

/// The document view of `path`, below the toolbar.
pub(super) fn preview<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, path: &str) -> El {
    let editors = get(s);
    let (Some(doc), Some(pane)) = (editors.docs.docs.get(path), editors.panes.get(path)) else {
        return el();
    };
    let c = &t.colors;
    let rope = doc.editor.rope();
    let blocks = pane.blocks(doc);
    let caret_line = rope.char_to_line(doc.editor.selection().head);
    let editing = editors.focused.as_deref() == Some(path);
    let mut page = col().key(format!("markdown-page-{path}")).w_full().max_w(MEASURE).px(PAD_X).py(24.0);
    for (n, piece) in pieces(&blocks, caret_line, editing).into_iter().enumerate() {
        page = page.child(match piece {
            Piece::Source(lines) => source(editors, lens, t, path, lines, n),
            Piece::Rendered(i) => rendered(t, lens, path, rope, &blocks[i], i, editors.images.as_ref()),
        });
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
        .child(row().w_full().justify_center().child(page))
        .child(tail);
    col().w_full().grow(1.0).min_h(0.0).fill(c.background).child(viewport)
}

/// Lines in source, as the code editor draws them without its gutter.
fn source<S: 'static>(editors: &Editors, lens: Lens<S>, t: &'static Tokens, path: &str, lines: std::ops::Range<usize>, n: usize) -> El {
    let Some(read) = Lines::read(editors, path, lines.clone()) else {
        return el();
    };
    let mut out = col().key(format!("markdown-source-{n}")).w_full().my(4.0).radius(6.0).fill(t.colors.foreground.alpha(0.03));
    for line in lines {
        out = out.child(line_row(&read, lens, t, path, line, None));
    }
    out
}

/// A block drawn as the reader sees it; a press puts the caret at its start.
fn rendered<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, rope: &troupe_editor::Rope, block: &Block, i: usize, images: Option<&super::Images>) -> El {
    let src = md::source(rope, block);
    let start = rope.line_to_char(block.lines.start);
    let body = match block.kind {
        Kind::Frontmatter => properties(t, &src),
        _ => crate::markdown::markdown::<S>(t, src, false, &hooks(path, images)).render(&crate::markdown::markdown_style(t)),
    };
    let pressed = path.to_owned();
    col()
        .key(format!("markdown-block-{i}-{}", block.lines.start))
        .w_full()
        .min_w(0.0)
        .child(body)
        .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                lens(s).press(&pressed, start, false);
                tx.focus(super::surface_key(&pressed), false);
            }
        })
}

/// The preview's Markdown hooks: images resolve against `path` through the app's store.
fn hooks<S>(path: &str, images: Option<&super::Images>) -> crate::markdown::Hooks<S> {
    let mut hooks = crate::markdown::Hooks::default();
    if let Some(images) = images.cloned() {
        let file = path.to_owned();
        hooks.images = std::rc::Rc::new(move |src: &str| images(&file, src));
    }
    hooks
}

/// Front matter as `FrontmatterProperties` lists it: each key beside its value.
fn properties(t: &'static Tokens, src: &str) -> El {
    let c = &t.colors;
    let mut list = col().w_full().gap(4.0).py(8.0).mb(12.0).border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    for (key, value) in md::properties(src) {
        list = list.child(
            row()
                .gap(12.0)
                .child(text(key).font(sans(13.0, 500.0, 20.0)).color(c.muted_foreground).w(140.0))
                .child(text(value).font(mono(13.0, 400.0, 20.0)).color(c.foreground).grow(1.0).min_w(0.0)),
        );
    }
    list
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
/// Preview / Source switch, the outline toggle, and the phone shell's Save button.
pub(super) fn toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, preview: bool, shell: Shell, toc_open: bool) -> El {
    let picked = path.to_owned();
    let switch = crate::Segmented::new("View mode", &["Preview", "Source"], usize::from(!preview)).build(
        t,
        &format!("editor-view-mode-{path}"),
        false,
        move |s: &mut S, i| lens(s).set_preview(&picked, i == 0),
    );
    bar(t, lens, path, switch, shell, Some(toc_open))
}

/// The toolbar of an HTML file: Preview / Split / Source, without Split on a phone, where
/// a split file shows its preview (`EditorToolbar`'s mobile shell).
pub(super) fn html_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, mode: HtmlMode, shell: Shell) -> El {
    let modes: Vec<HtmlMode> = HtmlMode::ALL.into_iter().filter(|m| !shell.phone || *m != HtmlMode::Split).collect();
    let labels: Vec<&str> = modes.iter().map(|m| m.label()).collect();
    let shown = mode.on_phone(shell.phone);
    let active = modes.iter().position(|m| *m == shown).unwrap_or(0);
    let picked = path.to_owned();
    let switch = crate::Segmented::new("View mode", &labels, active).build(t, &format!("editor-view-mode-{path}"), false, move |s: &mut S, i| {
        if let Some(mode) = modes.get(i) {
            lens(s).set_html_mode(&picked, *mode);
        }
    });
    bar(t, lens, path, switch, shell, None)
}

/// The toolbar of a source file: Source is its only view mode, so the switch
/// is inert; the phone shell's Save button is the same (`EditorToolbar`).
pub(super) fn source_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, shell: Shell) -> El {
    let switch = crate::Segmented::new("View mode", &["Source"], 0).build(t, &format!("editor-view-mode-{path}"), false, |_: &mut S, _| {});
    bar(t, lens, path, switch, shell, None)
}

/// The toolbar row: the file's folder and name, then `switch` and the shell actions.
fn bar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, switch: El, shell: Shell, toc_open: Option<bool>) -> El {
    let c = &t.colors;
    let mut parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let name = parts.pop().unwrap_or(path).to_owned();
    let mut crumbs = row().gap(6.0).items_center().min_w(0.0);
    if let Some(folder) = parts.pop() {
        crumbs = crumbs
            .child(text(folder.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground.alpha(0.7)))
            .child(rune::icon(&theme::icons::CHEVRON_RIGHT, 12.0).color(c.muted_foreground.alpha(0.7)));
    }
    crumbs = crumbs.child(text(name).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground));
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
            if let Some(open) = toc_open {
                if !shell.phone {
                    actions = actions.child(el().w(1.0).h(16.0).fill(c.border).a11y_hidden());
                }
                actions = actions.child(super::outline::toggle(t, lens, path, shell.phone, open));
            }
            actions.child(save_button(t, lens, path, shell))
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
        .child(text("Save").font(sans(15.0, 400.0, 20.0)).color(ink));
    if enabled {
        button = button
            .hover(c.secondary)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .on_press(move |s: &mut S| lens(s).save(&saved));
    } else {
        button = button.opacity(0.6).focusable(false);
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
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let starts = i == 0 || (bytes[i - 1] as char).is_ascii_whitespace();
        if starts && tag[i..].starts_with(name) {
            let after_name = i + name.len();
            let boundary = after_name >= bytes.len()
                || {
                    let c = bytes[after_name] as char;
                    !(c.is_ascii_alphanumeric() || c == '-' || c == '_')
                };
            if boundary {
                let rest = tag[after_name..].trim_start();
                if let Some(rest) = rest.strip_prefix('=') {
                    if let Some(value) = quoted(rest.trim_start()) {
                        if let Some(n) = length_px(value) {
                            return Some(n);
                        }
                    }
                }
            }
        }
        i += 1;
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

/// A bare number or a `px` length. Percentages and other units are not a pixel size.
fn length_px(value: &str) -> Option<f32> {
    let value = value.trim();
    let value = if value.len() >= 2 && value[value.len() - 2..].eq_ignore_ascii_case("px") {
        &value[..value.len() - 2]
    } else {
        value
    };
    if value.is_empty() || value.chars().any(|c| !(c.is_ascii_digit() || c == '.')) {
        return None;
    }
    let n: f32 = value.parse().ok()?;
    (n > 0.0 && n <= 4096.0).then_some(n)
}

fn svg_view_box(tag: &str) -> Option<(f32, f32)> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let starts = i == 0 || (bytes[i - 1] as char).is_ascii_whitespace();
        if starts && tag[i..].starts_with("viewBox") {
            let after = i + "viewBox".len();
            let boundary = after >= bytes.len() || {
                let c = bytes[after] as char;
                !(c.is_ascii_alphanumeric() || c == '-' || c == '_')
            };
            if boundary {
                let rest = tag[after..].trim_start();
                if let Some(rest) = rest.strip_prefix('=') {
                    if let Some(value) = quoted(rest.trim_start()) {
                        let nums: Vec<f32> = value.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                            return Some((nums[2], nums[3]));
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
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
fn checkerboard(t: &'static Tokens, width: f32, height: f32) -> El {
    const CELL: f32 = 8.0;
    let cols = ((width / CELL).ceil() as i32).max(1);
    let rows = ((height / CELL).ceil() as i32).max(1);
    let mut board = el().key("svg-checker").size(width, height).fill(t.colors.background).a11y_hidden();
    for y in 0..rows {
        for x in 0..cols {
            if (x + y) % 2 == 0 {
                board = board.child(el().absolute(x as f32 * CELL, y as f32 * CELL).size(CELL, CELL).fill(t.colors.muted));
            }
        }
    }
    board
}

/// Preview / Source for an SVG, without the Markdown outline (`VIEW_MODES` `preview`, `code`).
pub(super) fn svg_toolbar<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, preview: bool, shell: Shell) -> El {
    let picked = path.to_owned();
    let switch = icon_switch(t, path, preview, move |s: &mut S, i| lens(s).set_preview(&picked, i == 0));
    bar(t, lens, path, switch, shell, None)
}

/// Preview and Source with the Eye and Code2 icons, plus the words (`EditorToolbar`).
fn icon_switch<S: 'static>(t: &'static Tokens, path: &str, preview: bool, on_pick: impl Fn(&mut S, usize) + Clone + 'static) -> El {
    let c = &t.colors;
    let items: [(&str, &rune::Icon); 2] = [("Preview", &theme::icons::EYE), ("Source", &theme::icons::CODE2)];
    let active = usize::from(!preview);
    let mut track = row().role("tablist").label("View mode").gap(2.0).padding(3.0).radius(8.0).fill(c.card).border(1.0, c.border);
    for (i, (name, glyph)) in items.iter().enumerate() {
        let on = i == active;
        let ink = if on { c.foreground } else { c.muted_foreground };
        let mut seg = row()
            .key(crate::Segmented::segment_key(&format!("editor-view-mode-{path}"), i))
            .role("tab")
            .label((*name).to_owned())
            .checked(on)
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .center()
            .radius(6.0)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(rune::icon(glyph, 12.0).color(ink).a11y_hidden())
            .child(text((*name).to_owned()).font(sans(12.0, 500.0, 16.0)).color(ink));
        let pick = on_pick.clone();
        seg = seg.on_press(move |s: &mut S| pick(s, i));
        if on {
            seg = crate::paint::shadows(seg.fill(c.keycap_fill), &t.shadows.keycap_shadow);
        }
        track = track.child(seg);
    }
    track
}
