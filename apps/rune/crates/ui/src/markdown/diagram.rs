//! A reply's Mermaid diagram card with Streamdown's controls (`controls.mermaid` in
//! `chat-agent-prose.tsx`): Copy and Download (`diagram.mmd`), View fullscreen, and `PanZoom`:
//! Zoom in and Zoom out in steps of 0.1 between 0.5 and 3, Reset view, and a drag that pans.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{Download, Hooks, TABLE_ZOOM, TABLE_ZOOM_COPY, ZoomedTable};
use crate::overlay::Close;
use crate::type_::mono;
use crate::{IconActionButton, IconActionSize, icon_action_group};

/// `PanZoom`'s bounds and step.
pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 3.0;
pub const ZOOM_STEP: f32 = 0.1;

/// Where one diagram is zoomed and panned to, and the pan a drag in progress began from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagramView {
    pub zoom: f32,
    pub pan: (f32, f32),
    grab: (f32, f32),
}

impl Default for DiagramView {
    fn default() -> Self {
        DiagramView { zoom: 1.0, pan: (0.0, 0.0), grab: (0.0, 0.0) }
    }
}

impl DiagramView {
    /// `zoom + delta`, clamped to the bounds and kept to one decimal, as the buttons step.
    pub fn zoomed(self, delta: f32) -> DiagramView {
        let zoom = ((self.zoom + delta) * 10.0).round() / 10.0;
        DiagramView { zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM), ..self }
    }

    /// At zoom 1 with no pan: Reset view has nothing to do.
    pub fn is_reset(self) -> bool {
        self.zoom == 1.0 && self.pan == (0.0, 0.0)
    }
}

/// Each diagram's view by card key, kept by the host across frames. Markdown without it draws
/// diagrams without pan and zoom.
pub type DiagramViews = Rc<RefCell<BTreeMap<String, DiagramView>>>;

/// The overlay key of the full-window diagram's view.
pub const DIAGRAM_ZOOM_VIEW: &str = "diagram-zoom";

/// The diagram, panned and zoomed, in a clipped viewport a drag pans. `key` names its view.
pub(super) fn viewport<S: 'static>(diagram: El, key: &str, views: Option<&DiagramViews>, grow: bool) -> El {
    let mut frame = col().key(format!("diagram-viewport-{key}")).w_full().items_center().clip_rounded(6.0);
    if grow {
        frame = frame.grow(1.0).min_h(0.0).justify_center();
    }
    let Some(views) = views else { return frame.child(diagram) };
    let view = views.borrow().get(key).copied().unwrap_or_default();
    let shown = diagram.scale(view.zoom).offset(view.pan.0, view.pan.1);
    let (views, key) = (views.clone(), key.to_owned());
    frame.child(shown).on_drag(move |_: &mut S, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
        let mut views = views.borrow_mut();
        let entry = views.entry(key.clone()).or_default();
        match drag.phase {
            rune::Phase::Down => entry.grab = entry.pan,
            _ if drag.cancelled() => entry.pan = entry.grab,
            _ => entry.pan = (entry.grab.0 + drag.dx, entry.grab.1 + drag.dy),
        }
    })
}

/// Zoom out, Zoom in and Reset view for the diagram `key`.
pub(super) fn zoom_buttons<S: 'static>(t: &'static Tokens, key: &str, views: &DiagramViews, size: IconActionSize) -> Vec<El> {
    let view = views.borrow().get(key).copied().unwrap_or_default();
    let step = |glyph: &'static rune::Icon, label: &'static str, delta: f32, name: &str| {
        let (views, key) = (views.clone(), key.to_owned());
        let limit = if delta > 0.0 { view.zoom >= MAX_ZOOM } else { view.zoom <= MIN_ZOOM };
        IconActionButton::new(glyph, label)
            .size(size)
            .disabled(limit)
            .build(t)
            .key(format!("diagram-{name}-{key}"))
            .on_press(move |_: &mut S| {
                let mut views = views.borrow_mut();
                let entry = views.entry(key.clone()).or_default();
                *entry = entry.zoomed(delta);
            })
    };
    let reset = {
        let (views, key) = (views.clone(), key.to_owned());
        IconActionButton::new(&i::ROTATE_CCW, "Reset view")
            .size(size)
            .disabled(view.is_reset())
            .build(t)
            .key(format!("diagram-reset-{key}"))
            .on_press(move |_: &mut S| {
                views.borrow_mut().remove(&key);
            })
    };
    vec![step(&i::ZOOM_OUT, "Zoom out", -ZOOM_STEP, "zoom-out"), step(&i::ZOOM_IN, "Zoom in", ZOOM_STEP, "zoom-in"), reset]
}

/// The diagram's Download: its Mermaid source as `diagram.mmd`.
pub(super) fn download<S: 'static>(t: &'static Tokens, source: &str, hooks: &Hooks<S>, key: &str, size: IconActionSize, disabled: bool) -> El {
    let button = IconActionButton::new(&i::DOWNLOAD, "Download diagram").size(size).disabled(disabled).build(t).key(format!("diagram-download-{key}"));
    let (Some(save), false) = (hooks.on_download.clone(), disabled || source.is_empty()) else { return button };
    let file = Download {
        filename: "diagram.mmd".to_owned(),
        contents: source.to_owned(),
        mime: "text/plain;charset=utf-8".to_owned(),
        title: "Save diagram".to_owned(),
        error: "Failed to download diagram".to_owned(),
    };
    button.on_press_tx(move |s: &mut S, tx: &mut rune::Tx| save(s, file.clone(), tx))
}

/// The diagram's card in a reply: its toolbar, then the diagram in its viewport.
pub(super) fn card<S: 'static>(t: &'static Tokens, diagram: El, index: usize, source: String, open: bool, parent_key: &str, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let key = format!("{parent_key}-{index}");
    let mut buttons: Vec<El> = Vec::new();
    if let Some(views) = hooks.diagram_views.as_ref().filter(|_| !open) {
        buttons.extend(zoom_buttons::<S>(t, &key, views, IconActionSize::Sm));
    }
    buttons.push(download(t, &source, hooks, &key, IconActionSize::Sm, open));
    let copy = if open {
        IconActionButton::new(&i::COPY, "Copy").size(IconActionSize::Sm).disabled(true).build(t)
    } else {
        super::copy_button(t, IconActionSize::Sm, &format!("copy:{parent_key}:code:{index}"), source.clone(), hooks, false)
    };
    buttons.push(copy);
    let fullscreen = IconActionButton::new(&i::MAXIMIZE2, "View fullscreen").size(IconActionSize::Sm).disabled(open).build(t).key(format!("diagram-fullscreen-{key}"));
    let fullscreen = if open {
        fullscreen
    } else {
        let zoom = hooks.on_table_zoom.clone();
        let views = hooks.diagram_views.clone();
        let zoomed = ZoomedTable { drawn: format!("```mermaid\n{}\n```\n", source.trim_end()), src: source, diagram: true };
        fullscreen.on_press(move |s: &mut S| {
            // The full-window view opens at zoom 1, whatever the last one was left at.
            if let Some(views) = &views {
                views.borrow_mut().remove(DIAGRAM_ZOOM_VIEW);
            }
            zoom(s, zoomed.clone())
        })
    };
    buttons.push(fullscreen);
    col()
        .w_full()
        .my(16.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .padding(8.0)
        .child(
            row()
                .h(32.0)
                .pl(4.0)
                .items_center()
                .child(text("mermaid").font(mono(12.0, 400.0, 16.0)).color(c.muted_foreground).grow(1.0))
                .child(icon_action_group(t, false, buttons)),
        )
        .child(rune::el().h(8.0))
        .child(
            col()
                .key(super::code_key(index, "mermaid"))
                .w_full()
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.border)
                .clip_rounded(6.0)
                .child(viewport::<S>(diagram, &key, hooks.diagram_views.as_ref().filter(|_| !open), false)),
        )
}

/// The full-window diagram (Streamdown's `fullscreen` with `PanZoom`): its zoom buttons,
/// Download, Copy and Exit fullscreen over the diagram filling the window.
pub(super) fn zoomed<S: 'static>(t: &'static Tokens, zoomed: &ZoomedTable, hooks: &Hooks<S>, shut: &Close) -> El {
    let c = &t.colors;
    let mut buttons: Vec<El> = Vec::new();
    if let Some(views) = &hooks.diagram_views {
        buttons.extend(zoom_buttons::<S>(t, DIAGRAM_ZOOM_VIEW, views, IconActionSize::Default));
    }
    buttons.push(download(t, &zoomed.src, hooks, DIAGRAM_ZOOM_VIEW, IconActionSize::Default, false));
    buttons.push(super::copy_button(t, IconActionSize::Default, TABLE_ZOOM_COPY, zoomed.src.clone(), hooks, false));
    buttons.push(shut.press(IconActionButton::new(&i::X, "Exit fullscreen").build(t).key("table-zoom-exit")));
    let views = hooks.diagram_views.clone();
    let drawn = super::markdown(t, zoomed.drawn.clone(), false, hooks)
        .diagram_frame(move |card, _| viewport::<S>(card, DIAGRAM_ZOOM_VIEW, views.as_ref(), true))
        .render(&super::markdown_style(t));
    col()
        .key(format!("{TABLE_ZOOM}-dialog"))
        .role("dialog")
        .label("Diagram")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.background)
        .child(row().w_full().justify_end().padding(16.0).child(icon_action_group(t, false, buttons)))
        .child(col().key("diagram-zoom-body").w_full().grow(1.0).min_h(0.0).px(16.0).pb(16.0).child(drawn))
}
