//! `Sheet` (`components/ui/sheet.tsx`): a slide-over pinned to one window edge over an 80 %
//! scrim, `bg-background`, 24 px in, a ✕ in the top corner. Left and right sheets are three
//! quarters of the window wide up to 384 px; top and bottom sheets span the window, and a
//! bottom sheet rounds its top corners. The phone's drag-to-close sheet is
//! `MobileSheet`; this is the shell it is built on. It slides in from its edge by its own size
//! (`OverlayMotion::Sheet`) while the scrim fades.

use rune::{Edge, El, col, el, row, text};
use theme::Tokens;

use super::{Close, OverlayMotion, animate, scrim_animated};
use crate::ThinBar as _;
use crate::paint::shadows;
use crate::shell::TOP_ROW;
use crate::type_::{TEXT_SM, TEXT_XS_MEDIUM, TITLE_LG, sans};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetSide {
    Top,
    #[default]
    Right,
    Bottom,
    Left,
}

impl SheetSide {
    pub const ALL: [SheetSide; 4] = [SheetSide::Top, SheetSide::Right, SheetSide::Bottom, SheetSide::Left];

    /// The window edge it slides in from.
    pub fn edge(self) -> Edge {
        match self {
            SheetSide::Top => Edge::Top,
            SheetSide::Right => Edge::Trailing,
            SheetSide::Bottom => Edge::Bottom,
            SheetSide::Left => Edge::Leading,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SheetSide::Top => "top",
            SheetSide::Right => "right",
            SheetSide::Bottom => "bottom",
            SheetSide::Left => "left",
        }
    }
}

/// `Sheet::new("details", "Session details").side(SheetSide::Right).child(body).footer(button)
/// .open(..).on_close(..).build(t, &mut layer)`. The panel is keyed `{key}-dialog`.
pub struct Sheet {
    key: String,
    side: SheetSide,
    title: String,
    description: Option<String>,
    over: Option<El>,
    body: Vec<El>,
    wire_body: Option<Box<dyn FnOnce(El) -> El>>,
    footer: Vec<El>,
    open: bool,
    close: Option<Close>,
    pane: Option<f32>,
    page: Option<(f32, f32)>,
    touch: bool,
}

impl Sheet {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Sheet {
        Sheet {
            key: key.into(),
            side: SheetSide::Right,
            title: title.into(),
            description: None,
            over: None,
            body: Vec::new(),
            wire_body: None,
            footer: Vec::new(),
            open: false,
            close: None,
            pane: None,
            page: None,
            touch: false,
        }
    }
    pub fn side(mut self, s: SheetSide) -> Self {
        self.side = s;
        self
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }
    pub fn footer(mut self, e: El) -> Self {
        self.footer.push(e);
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    /// A side pane up to `width` px wide: a 44 px title bar like the page's own, then parts that
    /// draw their own padding, 20 px at the sides like the bar and the foot. A line stands over
    /// every part but the first. The page behind stays half visible.
    pub fn pane(mut self, width: f32) -> Self {
        self.pane = Some(width);
        self
    }

    /// Stands between the title bar and the sections of a [`Sheet::pane`], and does not scroll.
    pub fn over(mut self, e: El) -> Self {
        self.over = Some(e);
        self
    }

    /// What the scrolling part of a [`Sheet::pane`] does besides, such as asking for more at its end.
    pub fn wire_body(mut self, wire: impl FnOnce(El) -> El + 'static) -> Self {
        self.wire_body = Some(Box::new(wire));
        self
    }

    /// Where the page's content starts, from the window's left and top edges. A [`Sheet::pane`]
    /// then dims only that, at half, and leaves the rail and the page's title bar as they are.
    pub fn page(mut self, left: f32, top: f32) -> Self {
        self.page = Some((left, top));
        self
    }

    /// A [`Sheet::pane`] over the whole of a phone's window: its bar is as tall as a phone page's,
    /// with a page's title that starts where the sections' words do, and it has no line at its left.
    pub fn touch(mut self, on: bool) -> Self {
        self.touch = on;
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) {
        let (Some(close), true) = (self.close, self.open) else { return };
        let c = &t.colors;
        // Where the window's caption buttons lie over the view, a sheet at the right edge starts
        // under them: a pane's title bar ends before them, another sheet's words begin below. Its ✕ is
        // pressed from 6 points above what is drawn (8 with a finger), and that part is below too.
        let caption = crate::shell::caption_width();
        if let Some(width) = self.pane {
            let (high, font, line) = if self.touch {
                (crate::mobile::HEADER, sans(16.0, 500.0, 24.0), 0.0)
            } else {
                (TOP_ROW, TEXT_XS_MEDIUM, 1.0)
            };
            let drag = || el().h(high).window_drag();
            let bar = row()
                .key("header")
                .w_full()
                .h(high)
                .pl(20.0)
                // The cross itself, not its button, ends where the parts do.
                .pr(if caption > 0.0 { 0.0 } else { 11.0 })
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(text(self.title.clone()).key("title").font(font).color(c.foreground).single_line().truncate().min_w(0.0))
                .child(drag().grow(1.0))
                .child(close.press(super::close_button(t, "Close", 28.0)).shrink_by(0.0))
                .children((caption > 0.0).then(|| drag().ml(8.0).w(caption).min_w(caption)));
            let body = col()
                .key("body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .children(self.body.into_iter().enumerate().flat_map(|(n, part)| {
                    let line = || el().key(format!("rule-{n}")).h(0.5).w_full().shrink_by(0.0).fill(c.border).a11y_hidden();
                    (n > 0).then(line).into_iter().chain([part])
                }));
            // Before the bar, whose box is another element.
            let body = match self.wire_body {
                Some(wire) => wire(body),
                None => body,
            };
            let mut panel = col()
                .key(format!("{}-dialog", self.key))
                .role("dialog")
                .label(self.title)
                // Pinned like the sheets below, so it slides out by its own size too.
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w_full()
                .max_w(width)
                .fill(c.background)
                .border_sides([0.0, 0.0, 0.0, line], c.border)
                .child(bar)
                .children(self.over)
                .child(body.thin_bar(t));
            if !self.footer.is_empty() {
                panel = panel.child(
                    row()
                        .key("footer")
                        .w_full()
                        .px(20.0)
                        .py(12.0)
                        .gap(8.0)
                        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                        .children(self.footer),
                );
            }
            let slide = OverlayMotion::Sheet { edge: Edge::Trailing };
            let panel = close.surface(animate(shadows(panel, &t.shadows.elevation_lg), slide, t));
            let key = format!("{}-scrim", self.key);
            layer.push(match self.page {
                Some((left, top)) => {
                    let dim = el().key(key).pin(Some(left), Some(top), Some(0.0), Some(0.0));
                    animate(dim.fill(c.background.alpha(0.5)).a11y_hidden(), OverlayMotion::Scrim, t)
                }
                None => scrim_animated(t, key, c.overlay.alpha(0.5)),
            });
            layer.push(panel);
            return;
        }
        let mut header = col()
            .key("header")
            .w_full()
            .gap(8.0)
            .child(text(self.title.clone()).key("title").font(TITLE_LG).color(c.foreground).wrap());
        if let Some(d) = &self.description {
            header = header.child(text(d.clone()).key("description").font(TEXT_SM).color(c.muted_foreground).wrap());
        }
        // The edge it opens from has the border; 24 px in, plus the border's pixel on that side.
        let (border, pad) = match self.side {
            SheetSide::Top => ([0.0, 0.0, 1.0, 0.0], [24.0, 24.0, 25.0, 24.0]),
            SheetSide::Right => ([0.0, 0.0, 0.0, 1.0], [24.0, 24.0, 24.0, 25.0]),
            SheetSide::Bottom => ([1.0, 0.0, 0.0, 0.0], [25.0, 24.0, 24.0, 24.0]),
            SheetSide::Left => ([0.0, 1.0, 0.0, 0.0], [24.0, 25.0, 24.0, 24.0]),
        };
        let under = caption > 0.0 && matches!(self.side, SheetSide::Top | SheetSide::Right);
        let drop = if under { TOP_ROW - 2.0 } else { 0.0 };
        let pad = [pad[0] + drop, pad[1], pad[2], pad[3]];
        let mut panel = crate::paint::pad(col(), pad)
            .key(format!("{}-dialog", self.key))
            .role("dialog")
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .gap(16.0)
            .fill(c.background)
            .border_sides(border, c.border)
            .child(header)
            .children(self.body);
        if !self.footer.is_empty() {
            panel = panel.child(row().key("footer").w_full().justify_end().gap(8.0).children(self.footer));
        }
        let button = close.press(super::close_button(t, "Close", 28.0));
        panel = panel.child(row().key("corner").absolute(0.0, 10.0 + drop).w_full().pr(10.0).justify_end().child(button));
        if let Some(band) = crate::shell::caption_band().filter(|_| under) {
            panel = panel.child(band.pin(Some(0.0), Some(0.0), Some(0.0), None));
        }
        // Pinned to its edge with no wrapper around it, so it slides out by its own size too.
        let panel = match self.side {
            SheetSide::Left => panel.pin(Some(0.0), Some(0.0), None, Some(0.0)).w_frac(0.75).max_w(384.0),
            SheetSide::Right => panel.pin(None, Some(0.0), Some(0.0), Some(0.0)).w_frac(0.75).max_w(384.0),
            SheetSide::Top => panel.pin(Some(0.0), Some(0.0), Some(0.0), None),
            SheetSide::Bottom => panel.pin(Some(0.0), None, Some(0.0), Some(0.0)).corners([12.0, 12.0, 0.0, 0.0]),
        };
        let slide = OverlayMotion::Sheet { edge: self.side.edge() };
        let panel = close.surface(animate(shadows(panel, &t.shadows.elevation_lg), slide, t));
        layer.push(scrim_animated(t, format!("{}-scrim", self.key), c.overlay.alpha(0.8)));
        layer.push(panel);
    }
}
