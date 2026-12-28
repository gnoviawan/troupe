//! The Markdown outline beside the editor (`TableOfContents`, `TocPanel` and
//! `EditorTocLayout`): the "On this page" panel, its depth and collapse controls, and the
//! narrow-pane tick strip. The document's text is the source of truth; the panel keeps only
//! presentation state.

use model::editor::outline::{self, Heading, Row};
use rune::{Color, Cursor, Drag, El, Phase, ScrollSpec, col, el, icon, row, text};
use theme::Tokens;

use crate::ThinBar as _;
use super::Editors;
use super::outline_progress::{BAR_H, BAR_W};
use super::view::Lens;
use crate::type_::{LABEL_SECTION, TEXT_XS, TEXT_XS_MEDIUM};

pub(super) const MIN_WIDTH: f32 = 180.0;
pub(super) const MAX_WIDTH: f32 = 360.0;
pub(super) const DEFAULT_WIDTH: f32 = 240.0;
pub(super) const NARROW_PANE: f32 = 720.0;

pub(super) fn all_headings(doc: &model::editor::Doc) -> Vec<Heading> {
    outline::headings(doc.editor.rope())
}

impl Editors {
    /// `isLoading={!isReady}`: the source view's outline waits for the editor's first layout.
    /// The document view (React's BlockNote outline) never loads.
    pub(super) fn outline_loading(&self, path: &str) -> bool {
        self.panes.get(path).is_some_and(|pane| !pane.preview && pane.columns == 0)
    }
}

fn rows(doc: &model::editor::Doc, editors: &Editors, path: &str) -> (Vec<Row>, usize) {
    let all = all_headings(doc);
    let Some(pane) = editors.panes.get(path) else {
        return (Vec::new(), 0);
    };
    let rows = outline::rows(&all, editors.toc.depth, &pane.toc.collapsed);
    let hidden = all
        .len()
        .saturating_sub(all.iter().filter(|h| h.level <= editors.toc.depth).count());
    (rows, hidden)
}

fn active_key(doc: &model::editor::Doc, rows: &[Row]) -> Option<String> {
    let (line, _) = doc.editor.line_col();
    rows.iter().rfind(|r| r.heading.line < line)
        .map(|r| r.heading.key.clone())
        .or_else(|| rows.first().map(|r| r.heading.key.clone()))
}

fn jump<S: 'static>(lens: Lens<S>, path: String, line: usize) -> impl Fn(&mut S, &mut rune::Tx) + Clone + 'static {
    move |s: &mut S, tx: &mut rune::Tx| {
        let editors = lens(s);
        editors.focused = Some(path.clone());
        editors.reveal_line(&path, line + 1);
        if let Some(doc) = editors.docs.docs.get(&path) {
            let caret = doc.editor.rope().char_to_line(doc.editor.selection().head);
            tx.scroll_into_view(super::view::caret_key(&path, caret));
        }
    }
}

/// The toolbar's outline toggle (`PanelRight`, aria-pressed).
pub(super) fn toggle<S: 'static>(
    t: &'static Tokens,
    lens: Lens<S>,
    path: &str,
    phone: bool,
    open: bool,
) -> El {
    let p = path.to_owned();
    tool_toggle(t, &theme::icons::PANEL_RIGHT, "Outline", phone, open)
        .key(format!("editor-outline-toggle-{path}"))
        .help(if open { "Hide outline" } else { "Show outline" })
        .on_press(move |s: &mut S| lens(s).toggle_toc(&p))
}

/// The toolbar's full-width toggle. It stays in the bar, dimmed, over the source view, so the
/// Preview / Source switch beside it does not move under the pointer.
pub(super) fn width_toggle<S: 'static>(
    t: &'static Tokens,
    path: &str,
    full: bool,
    preview: bool,
    set: fn(&mut S, bool),
) -> El {
    let button = tool_toggle(t, &theme::icons::FULL_WIDTH, "Full width", false, full)
        .key(format!("editor-full-width-{path}"))
        .help(if full { "Use a boxed column" } else { "Use the full width" });
    if preview {
        button.on_press(move |s: &mut S| set(s, !full))
    } else {
        button.disabled(true).focusable(false).opacity(0.5)
    }
}

/// An icon toggle at the end of the toolbar.
fn tool_toggle(t: &'static Tokens, glyph: &'static rune::Icon, label: &'static str, phone: bool, on: bool) -> El {
    let c = &t.colors;
    let side = if phone { 44.0 } else { 28.0 };
    let size = if phone { 16.0 } else { 14.0 };
    row()
        .role("button")
        .label(label)
        .checked(on)
        .w(side)
        .h(side)
        .center()
        .radius(8.0)
        .fill(if on { c.row_hover } else { Color::TRANSPARENT })
        .hover(c.secondary)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph, size).color(if on { c.foreground } else { c.muted_foreground }).a11y_hidden())
}

/// `OutlineDepthMenu`'s trigger: the depth label and a chevron; it opens the menu
/// (`outline_menu::layer`) below its end.
fn depth_button<S: 'static>(t: &Tokens, lens: Lens<S>, path: &str, depth: u8, open: bool) -> El {
    let c = &t.colors;
    let label = outline::depth_label(depth);
    let p = path.to_owned();
    row()
        .key(depth_key(path))
        .role("button")
        .label(format!("Heading depth {label}"))
        .expanded(open)
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.03))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .help("Outline depth")
        .on_press(move |s: &mut S| lens(s).toggle_toc_menu(&p))
        .child(
            text(label)
                .font(TEXT_XS_MEDIUM)
                .color(if open { c.foreground } else { c.muted_foreground }),
        )
        .child(
            icon(&theme::icons::CHEVRON_DOWN, 12.0)
                .color(if open { c.foreground } else { c.muted_foreground })
                .a11y_hidden(),
        )
}

/// The depth menu's trigger key, which the menu anchors to.
pub(super) fn depth_key(path: &str) -> String {
    format!("toc-depth-{path}")
}

fn heading_row<S: 'static>(
    t: &'static Tokens,
    lens: Lens<S>,
    path: &str,
    item: Row,
    active: bool,
) -> El {
    let c = &t.colors;
    let key = item.heading.key.clone();
    let line = item.heading.line;
    let text_value = item.heading.text.clone();
    let depth = item.depth.saturating_sub(1) as f32;
    let ink = if active || item.depth == 1 {
        c.foreground
    } else {
        c.muted_foreground
    };
    let jump_path = path.to_owned();
    let toggle_path = path.to_owned();
    let toggle_key = key.clone();
    let chevron = if item.collapsed {
        &theme::icons::CHEVRON_RIGHT
    } else {
        &theme::icons::CHEVRON_DOWN
    };
    let mut disclosure = el().w(12.0).h(12.0).center();
    if item.parent {
        disclosure = disclosure
            .role("button")
            .label(if item.collapsed {
                "Expand heading"
            } else {
                "Collapse heading"
            })
            .on_press(move |s: &mut S| lens(s).toggle_toc_collapsed(&toggle_path, &toggle_key))
            .child(icon(chevron, 12.0).color(c.muted_foreground).a11y_hidden());
    }
    let key_path = path.to_owned();
    let key_heading = key.clone();
    let (parent, collapsed) = (item.parent, item.collapsed);
    let mut e = row()
        .key(format!("toc-row-{path}-{}", item.heading.key))
        .role("button")
        .label(text_value.clone())
        // `OutlineList`'s ArrowLeft collapses an open parent, ArrowRight opens a closed one;
        // other keys (and Left/Right on a leaf) bubble to the list's roving focus.
        .on_key(move |s: &mut S, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
            let toggles = match ev.key {
                rune::Key::Left => parent && !collapsed,
                rune::Key::Right => parent && collapsed,
                _ => false,
            };
            if toggles {
                lens(s).toggle_toc_collapsed(&key_path, &key_heading);
            }
            toggles
        })
        .h(28.0)
        .w_full()
        .pl(6.0 + depth * 12.0)
        .pr(8.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(if active {
            c.keycap_fill
        } else {
            Color::TRANSPARENT
        })
        .hover(c.foreground.alpha(0.03))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .help(text_value)
        .on_press(jump(lens, jump_path, line))
        .child(disclosure)
        .child(
            text(item.heading.text)
                .font(if item.depth == 1 { TEXT_XS_MEDIUM } else { TEXT_XS })
                .color(ink)
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        );
    if parent {
        // `aria-expanded` on the row: the disclosure state reaches the accessible tree.
        e = e.expanded(!collapsed);
    }
    // The roving tab stop sits on the active heading, as `OutlineList`'s `focusIndex`.
    e = e.focus_selected(active);
    if item.collapsed && item.hidden > 0 {
        e = e.child(
            text(item.hidden.to_string())
                .font(TEXT_XS)
                .color(c.muted_foreground.alpha(0.6)),
        );
    }
    if active {
        e = e.child(
            el().key("active")
                .absolute(0.0, 6.0)
                .size(3.0, 16.0)
                .radius(2.0)
                .fill(c.foreground),
        );
    }
    e
}

/// `OutlineSkeleton`: six dim bars at fixed widths and indents, so the list does not jump when
/// the headings parse. React pulses them; Rune draws them still.
fn skeleton(t: &Tokens, path: &str) -> El {
    const ROWS: [(f32, f32); 6] = [(0.0, 96.0), (12.0, 72.0), (24.0, 56.0), (24.0, 56.0), (12.0, 84.0), (24.0, 60.0)];
    let mut list = col()
        .key(format!("toc-loading-{path}"))
        .role("status")
        .label("Loading outline")
        .w_full()
        .px(8.0)
        .pb(8.0);
    for (indent, width) in ROWS {
        list = list.child(row().w_full().h(28.0).items_center().pl(22.0 + indent).child(el().w(width).h(6.0).radius(3.0).fill(t.colors.muted)));
    }
    list
}

fn empty(t: &Tokens, hidden: usize, depth: u8) -> El {
    let c = &t.colors;
    if hidden == 0 {
        col()
            .items_center()
            .gap(8.0)
            .px(16.0)
            .pt(24.0)
            .child(
                row()
                    .w(32.0)
                    .h(32.0)
                    .center()
                    .radius(8.0)
                    .border(1.0, c.border)
                    .child(
                        text("H")
                            .font(TEXT_XS_MEDIUM)
                            .color(c.muted_foreground),
                    ),
            )
            .child(
                text("No headings yet")
                    .font(TEXT_XS_MEDIUM)
                    .color(c.foreground),
            )
            .child(
                text("Start a line with # and it shows up here.")
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .align(rune::Align::Center),
            )
    } else {
        col()
            .items_center()
            .gap(8.0)
            .px(16.0)
            .pt(24.0)
            .child(
                row()
                    .w(32.0)
                    .h(32.0)
                    .center()
                    .radius(8.0)
                    .border(1.0, c.border)
                    .child(icon(&theme::icons::LIST, 14.0).color(c.muted_foreground)),
            )
            .child(
                text(if hidden == 1 {
                    "1 heading is hidden".to_owned()
                } else {
                    format!("{hidden} headings are hidden")
                })
                .font(TEXT_XS_MEDIUM)
                .color(c.foreground),
            )
            .child(
                text(format!("They are H{} and deeper.", depth + 1))
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            )
    }
}

fn resize_handle<S: 'static>(t: &Tokens, lens: Lens<S>, path: &str) -> El {
    let p = path.to_owned();
    el().key(format!("toc-resize-{path}"))
        .role("separator")
        .label("Resize outline")
        .w(5.0)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .focusable(true)
        .on_drag(move |s: &mut S, d: &mut Drag, _tx| {
            let editors = lens(s);
            let Some(pane) = editors.panes.get_mut(&p) else {
                return;
            };
            match d.phase {
                Phase::Down => pane.toc.resize_start = Some(editors.toc.width),
                Phase::Move => {
                    if let Some(start) = pane.toc.resize_start {
                        editors.toc.width = (start - d.dx).clamp(MIN_WIDTH, MAX_WIDTH);
                    }
                }
                Phase::Up => pane.toc.resize_start = None,
            }
        })
        .child(el().w(1.0).h_full().fill(t.colors.border))
}

/// The full side panel, at `width` with its resize handle on the left.
pub(super) fn panel<S: 'static>(
    editors: &Editors,
    doc: &model::editor::Doc,
    lens: Lens<S>,
    t: &'static Tokens,
    path: &str,
) -> El {
    let c = &t.colors;
    if !editors.panes.contains_key(path) {
        return el();
    }
    let (rows, hidden) = rows(doc, editors, path);
    let active = active_key(doc, &rows);
    let width = editors.toc.width.clamp(MIN_WIDTH, MAX_WIDTH);
    let menu_open = editors.toc_menu.as_deref() == Some(path);
    let depth = depth_button(t, lens, path, editors.toc.depth, menu_open);
    let header = row()
        .key(format!("toc-header-{path}"))
        .h(40.0)
        .w_full()
        .items_center()
        .justify_between()
        .pl(16.0)
        .pr(8.0)
        .child(
            text("On this page")
                .font(LABEL_SECTION)
                .color(c.foreground)
                .role("heading"),
        )
        .child(depth);
    let list_rows: Vec<El> = rows
        .into_iter()
        .map(|item| {
            heading_row(
                t,
                lens,
                path,
                item.clone(),
                active.as_ref() == Some(&item.heading.key),
            )
        })
        .collect();
    let has_rows = !list_rows.is_empty();
    let loading = editors.outline_loading(path);
    let body = if loading {
        col().key(format!("toc-skeleton-{path}")).w_full().grow(1.0).min_h(0.0).child(skeleton(t, path))
    } else if list_rows.is_empty() {
        col()
            .key(format!("toc-empty-{path}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(empty(t, hidden, editors.toc.depth))
    } else {
        col()
            .key(format!("toc-list-{path}"))
            .role("navigation")
            .label("On this page")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .px(8.0)
            .pb(8.0)
            .child(
                col()
                    .key(format!("toc-rows-{path}"))
                    .role("list")
                    .label("On this page")
                    .focus_group()
                    .w_full()
                    .border_sides([0.0, 0.0, 0.0, 1.0], c.border)
                    .children(list_rows),
            )
            .thin_bar(t)
    };
    // `TableOfContents` shows the footer once the outline has loaded, has headings, and the
    // document scrolls; its percent follows the viewport's scroll (`use-scroll-progress.ts`).
    let progress = &editors.panes[path].toc.progress;
    progress.paint(c.muted_foreground);
    let show_footer = !loading && has_rows && progress.shows();
    let footer = row()
        .key(format!("toc-footer-{path}"))
        .h(36.0)
        .w_full()
        .items_center()
        .justify_between()
        .pl(16.0)
        .pr(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(
                    el().key(format!("toc-bar-{path}"))
                        .w(BAR_W)
                        .h(BAR_H)
                        .radius(2.0)
                        .fill(c.border)
                        .live_shape(&progress.bar),
                )
                .child(
                    text(progress.label.get().to_string())
                        .live_text(&progress.label)
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                ),
        )
        .child(
            // `OutlineFooter`'s "Scroll to top" button: back to the first line.
            row()
                .key(format!("toc-top-{path}"))
                .role("button")
                .label("Scroll to top")
                .h(24.0)
                .px(6.0)
                .gap(4.0)
                .items_center()
                .radius(6.0)
                .hover(c.secondary)
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .on_press(jump(lens, path.to_owned(), 0))
                .child(icon(&theme::icons::ARROW_UP, 12.0).color(c.muted_foreground).a11y_hidden())
                .child(
                    text("Top")
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                ),
        );
    row()
        .key(format!("toc-panel-wrap-{path}"))
        .h_full()
        .child(resize_handle(t, lens, path))
        .child(
            col()
                .key(format!("toc-panel-{path}"))
                .role("complementary")
                .label("On this page")
                .w(width)
                .h_full()
                .fill(c.background)
                .border_sides([0.0, 0.0, 0.0, 1.0], c.border)
                .child(header)
                .child(body)
                .children(show_footer.then_some(footer)),
        )
}

/// The narrow-pane/mobile variant: one tick per heading at the right edge. Pressing the strip
/// opens the same list in a small popover.
pub(super) fn strip<S: 'static>(
    editors: &Editors,
    doc: &model::editor::Doc,
    lens: Lens<S>,
    t: &'static Tokens,
    path: &str,
) -> El {
    let c = &t.colors;
    let Some(pane) = editors.panes.get(path) else {
        return el();
    };
    let (rows, _) = rows(doc, editors, path);
    if rows.is_empty() {
        return el();
    }
    let active = active_key(doc, &rows);
    let mut ticks = col().gap(6.0).items_end().pt(16.0);
    for item in &rows {
        let width = match item.depth {
            1 => 14.0,
            2 => 10.0,
            _ => 6.0,
        };
        let is_active = active.as_ref() == Some(&item.heading.key);
        let p = path.to_owned();
        let line = item.heading.line;
        ticks = ticks.child(
            row()
                .key(format!("toc-tick-{path}-{}", item.heading.key))
                .role("button")
                .label(item.heading.text.clone())
                .w(16.0)
                .h(8.0)
                .justify_end()
                .center()
                .focusable(true)
                .on_press(jump(lens, p, line))
                .child(el().w(width).h(2.0).radius(1.0).fill(if is_active {
                    c.foreground
                } else {
                    c.muted_foreground.alpha(0.5)
                })),
        );
    }
    let p = path.to_owned();
    let open = pane.toc.strip_open;
    let mut strip = col()
        .key(format!("toc-strip-{path}"))
        .w(28.0)
        .h_full()
        .items_end()
        .pr(8.0)
        .child(ticks)
        .on_press(move |s: &mut S| lens(s).toggle_toc_strip(&p));
    if open {
        let list_rows: Vec<El> = rows
            .into_iter()
            .map(|item| {
                heading_row(
                    t,
                    lens,
                    path,
                    item.clone(),
                    active.as_ref() == Some(&item.heading.key),
                )
            })
            .collect();
        strip = strip.child(
            col()
                .key(format!("toc-strip-popover-{path}"))
                .absolute(-224.0, 8.0)
                .w(224.0)
                .max_h(420.0)
                .radius(12.0)
                .fill(c.popover)
                .border(1.0, c.border)
                .padding(4.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .key(format!("toc-strip-rows-{path}"))
                        .role("list")
                        .label("On this page")
                        .focus_group()
                        .w_full()
                        .children(list_rows),
                )
                .thin_bar(t),
        );
    }
    strip
}
