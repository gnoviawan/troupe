//! Streamdown's Mermaid block with the controls `chat-agent-prose.tsx` turns on
//! (`controls.mermaid: { copy, download, fullscreen, panZoom }`): the diagram sits in a pan
//! and zoom stage (a drag pans, a wheel turn zooms, Zoom in, Zoom out and Reset zoom and pan
//! in a box at its bottom left), and View fullscreen opens it full-window
//! (`data-streamdown="mermaid-fullscreen"`) with Download, Copy and Exit fullscreen at the top
//! right, where Escape closes it. The view lives in the app; see [`DiagramHooks`].

use std::rc::Rc;

use model::diagram_view::{Action, PanZoom};
use rune::{Cursor, Drag, El, Icon, Phase, col, icon, row};
use theme::Tokens;
use theme::icons as i;

use super::{Hooks, MermaidDownload, code_download, copies, markdown_style};
use crate::overlay::Close;
use crate::{IconActionButton, IconActionSize, icon_action_group};

/// The overlay key of the full-window diagram, and the view key its stage acts on.
pub const DIAGRAM_ZOOM: &str = "diagram-zoom";

/// The view of the diagram keyed `key`: its zoom and pan.
pub type DiagramView = Rc<dyn Fn(&str) -> PanZoom>;
/// The reader acted on the diagram keyed `key` ([`DIAGRAM_ZOOM`] for the full-window one).
pub type OnDiagram<S> = Rc<dyn Fn(&mut S, &str, Action, &mut rune::Tx)>;
/// View fullscreen: the diagram to open.
pub type OnDiagramZoom<S> = Rc<dyn Fn(&mut S, ZoomedDiagram)>;
/// The full-window stage measured its room `[w, h]`.
pub type OnDiagramViewport<S> = Rc<dyn Fn(&mut S, [f32; 2])>;

/// What a reply's diagrams read and ask of the app. Without it a diagram is a still card.
pub struct DiagramHooks<S> {
    pub view: DiagramView,
    pub act: OnDiagram<S>,
    pub open: OnDiagramZoom<S>,
    pub viewport: OnDiagramViewport<S>,
}

impl<S> Clone for DiagramHooks<S> {
    fn clone(&self) -> Self {
        DiagramHooks { view: self.view.clone(), act: self.act.clone(), open: self.open.clone(), viewport: self.viewport.clone() }
    }
}

/// The diagram the full-window view shows: its source, its own view, and the room its stage
/// measured (until then it draws nothing).
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomedDiagram {
    pub source: String,
    pub view: PanZoom,
    pub viewport: Option<[f32; 2]>,
}

impl ZoomedDiagram {
    #[must_use]
    pub fn new(source: String) -> ZoomedDiagram {
        ZoomedDiagram { source, view: PanZoom::default(), viewport: None }
    }
}

/// The fit of `source` drawn for a stage `viewport` wide and tall (`min(w / W, h / H, 1)`), as
/// the full-window stage lays it out: the drawing takes the stage's width, so it reads as it
/// best can before it shrinks to fit the height.
#[must_use]
pub fn fullscreen_fit(t: &Tokens, source: &str, viewport: [f32; 2]) -> f32 {
    let Some(d) = rune_kit::mermaid::drawing(source, &markdown_style(t), viewport[0].max(1.0)) else { return 1.0 };
    let [w, h] = d.size;
    if w <= 0.0 || h <= 0.0 {
        return 1.0;
    }
    (viewport[0] / w).min(viewport[1] / h).min(1.0)
}


/// `source` as a static, self-contained SVG document in the chat's diagram style
/// (`downloadSVG`'s re-render), or None when it is outside the supported subset.
pub fn diagram_svg(t: &Tokens, source: &str) -> Option<String> {
    // React downloads mermaid's own render of the chart, without the card it sits in.
    rune_kit::mermaid::svg_bare(source, &markdown_style(t))
}

/// The width and height an SVG document's root element declares, in px.
fn svg_size(svg: &str) -> Option<[f32; 2]> {
    let open = svg.find("<svg")?;
    let tag = &svg[open..svg[open..].find('>')? + open];
    let attr = |name: &str| -> Option<f32> {
        let key = format!("{name}=\"");
        let at = tag.find(&key)? + key.len();
        let rest = &tag[at..];
        let end = rest.find('\"')?;
        rest[..end].trim_end_matches("px").parse().ok()
    };
    Some([attr("width")?, attr("height")?])
}

/// `source` rasterized as a PNG at five times its drawing size (`downloadPNG`'s scale of 5),
/// capped at the rasterizer's 4096-point side. Errors explain nothing user-readable; the
/// caller toasts the download's failure.
pub fn diagram_png(t: &Tokens, source: &str) -> Result<Vec<u8>, ()> {
    let svg = diagram_svg(t, source).ok_or(())?;
    let [w, h] = svg_size(&svg).ok_or(())?;
    let px = (w.max(h) * 5.0).ceil().clamp(1.0, 4096.0) as u32;
    let (w, h, rgba) = rune::image::svg_rgba(svg.as_bytes(), px).map_err(|_| ())?;
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = enc.write_header().map_err(|_| ())?;
    writer.write_image_data(&rgba).map_err(|_| ())?;
    writer.finish().map_err(|_| ())?;
    Ok(out)
}

/// An inline diagram's stage around rune-kit's `card` and its View fullscreen button, or the
/// bare card and no button when the app keeps no diagram views. `key` names this diagram in the
/// transcript; `open` while its fence still arrives (View fullscreen waits, `isAnimating`).
pub(super) fn inline<S: 'static>(t: &'static Tokens, card: El, key: &str, source: &str, open: bool, hooks: &Hooks<S>) -> (El, Option<El>) {
    let Some(d) = hooks.diagrams.clone() else { return (card, None) };
    let view = (d.view)(key);
    let content = col().w_full().items_center().child(card);
    let stage = stage(t, key, content, view, d.act.clone(), false).key(format!("diagram-stage-{key}")).min_h(112.0);
    let full = IconActionButton::new(&i::MAXIMIZE2, "View fullscreen").size(IconActionSize::Sm).disabled(open).build(t).key(format!("diagram-fullscreen-{key}"));
    let full = if open {
        full
    } else {
        let (open_zoom, source) = (d.open.clone(), source.to_owned());
        full.on_press(move |s: &mut S| {
            log::info!("[chat] diagram opened full-window");
            open_zoom(s, ZoomedDiagram::new(source.clone()));
        })
    };
    (stage, Some(full))
}

/// `PanZoom`: `content` scaled and moved by `view` inside a clipped stage that a drag pans and
/// a wheel turn zooms, with the controls at its bottom left (8 points in, 16 full-window).
fn stage<S: 'static>(t: &'static Tokens, key: &str, content: El, view: PanZoom, act: OnDiagram<S>, fullscreen: bool) -> El {
    let cursor = if view.panning() { Cursor::Grabbing } else { Cursor::Grab };
    let moved = content.scale(view.zoom).offset(view.pan[0], view.pan[1]);
    let (drag_act, drag_key) = (act.clone(), key.to_owned());
    let mut area = col().key("diagram-pan").role("application").label("Mermaid chart").w_full().center().cursor(cursor).child(moved);
    area = area.on_drag(move |s: &mut S, d: &mut Drag, tx: &mut rune::Tx| {
        let action = match d.phase {
            Phase::Down => Action::Grab,
            Phase::Move => Action::Drag { dx: d.dx, dy: d.dy },
            Phase::Up => Action::Release,
        };
        drag_act(s, &drag_key, action, tx);
        // The hand moves it at once; the buttons and the wheel ease (`duration-150 ease-out`).
        tx.instant();
    });
    if fullscreen {
        area = area.grow(1.0).h_full();
    }
    let (wheel_act, wheel_key) = (act.clone(), key.to_owned());
    let inset = if fullscreen { 16.0 } else { 8.0 };
    col()
        .w_full()
        .clip_rounded(if fullscreen { 0.0 } else { 6.0 })
        .on_wheel(move |s: &mut S, e: rune::WheelEvent, tx: &mut rune::Tx| {
            wheel_act(s, &wheel_key, Action::Wheel { dy: e.dy }, tx);
            true
        })
        .child(area)
        .child(controls(t, key, view, act, inset))
}

/// The zoom box: `rounded-md border bg-background/80 p-1 gap-1`, three 28-point buttons.
fn controls<S: 'static>(t: &'static Tokens, key: &str, view: PanZoom, act: OnDiagram<S>, inset: f32) -> El {
    let c = &t.colors;
    let button = |glyph: &'static Icon, label: &str, id: &str, disabled: bool, action: Action| {
        let (act, key) = (act.clone(), key.to_owned());
        control(t, glyph, label, disabled).key(format!("diagram-{id}-{key}")).on_press(move |s: &mut S, tx: &mut rune::Tx| {
            if !disabled {
                act(s, &key, action, tx);
            }
        })
    };
    col()
        .key("diagram-controls")
        .role("group")
        .gap(4.0)
        .padding(4.0)
        .radius(6.0)
        .border(1.0, c.border)
        .fill(c.background.alpha(0.8))
        .pin(Some(inset), None, None, Some(inset))
        .child(button(&i::ZOOM_IN, "Zoom in", "zoom-in", !view.can_zoom_in(), Action::ZoomIn))
        .child(button(&i::ZOOM_OUT, "Zoom out", "zoom-out", !view.can_zoom_out(), Action::ZoomOut))
        .child(button(&i::ROTATE_CCW, "Reset zoom and pan", "reset", false, Action::Reset))
}

/// One zoom control: `rounded p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground`
/// with a 16-point glyph; disabled at half opacity.
fn control(t: &Tokens, glyph: &'static Icon, label: &str, disabled: bool) -> El {
    let c = &t.colors;
    let e = row()
        .role("button")
        .label(label)
        .w(28.0)
        .h(28.0)
        .center()
        .radius(4.0)
        .focusable(!disabled)
        .disabled(disabled)
        .focus_ring(2.0, 0.0, c.focus_ring);
    if disabled {
        e.opacity(0.5).child(icon(glyph, 16.0).color(c.muted_foreground))
    } else {
        e.hover_group().hover(c.muted).help(label).child(icon(glyph, 16.0).color(c.muted_foreground).group_color(c.foreground))
    }
}

/// The full-window diagram (`mermaid-fullscreen`) for `zoomed`, pushed into `layer`: on
/// `background/95`, the diagram's stage fills the window inside 16 points, with Download, Copy
/// and Exit fullscreen at the top right. `close` runs on Escape and on Exit fullscreen.
pub fn diagram_zoom<S: 'static>(
    t: &'static Tokens,
    zoomed: &ZoomedDiagram,
    hooks: &Hooks<S>,
    close: impl Fn(&mut S) + Clone + 'static,
    layer: &mut Vec<El>,
) {
    let Some(d) = hooks.diagrams.clone() else { return };
    let c = &t.colors;
    let shut = Close::new(close);
    let download = IconActionButton::new(&i::DOWNLOAD, "Download diagram").build(t).key("diagram-zoom-download");
    let download = if let Some(open_menu) = hooks.on_mermaid_download_menu.clone() {
        let menu = MermaidDownload { key: "diagram-zoom-download".to_owned(), source: zoomed.source.clone() };
        download.on_press(move |s: &mut S| open_menu(s, menu.clone()))
    } else {
        match hooks.on_download.clone() {
            Some(save) => {
                let file = code_download("mermaid", zoomed.source.clone());
                download.on_press(move |s: &mut S, tx: &mut rune::Tx| save(s, file.clone(), tx))
            }
            None => download,
        }
    };
    let buttons = vec![
        download,
        IconActionButton::new(&i::COPY, "Copy Code").build(t).key("diagram-zoom-copy").on_press(copies::<S>(zoomed.source.clone())),
        shut.press(IconActionButton::new(&i::X, "Exit fullscreen").build(t).key("diagram-zoom-exit")),
    ];
    let viewport = d.viewport.clone();
    let room = col().key("diagram-zoom-room").w_full().grow(1.0).min_h(0.0).on_layout(move |s: &mut S, [_, _, w, h]: [f32; 4]| viewport(s, [w, h]));
    let room = match zoomed.viewport.and_then(|[w, _]| rune_kit::mermaid::drawing(&zoomed.source, &markdown_style(t), w.max(1.0))) {
        Some(drawing) => {
            let content = col().w_full().h_full().center().child(drawing.el);
            room.child(stage(t, DIAGRAM_ZOOM, content, zoomed.view, d.act.clone(), true).h_full())
        }
        None => room,
    };
    let body = col()
        .key(format!("{DIAGRAM_ZOOM}-dialog"))
        .role("dialog")
        .label("View fullscreen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(16.0)
        .fill(c.background.alpha(0.95))
        .child(room)
        .child(row().pin(None, Some(16.0), Some(16.0), None).child(icon_action_group(t, false, buttons)));
    layer.push(shut.surface(body));
}
