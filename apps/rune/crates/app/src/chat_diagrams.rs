//! Mermaid diagrams in chat replies: each diagram's pan and zoom (`PanZoom`), and the
//! full-window view View fullscreen opens (`mermaid-fullscreen`), which closes on Escape, on
//! Exit fullscreen, and when its chat is no longer the one shown.

use std::rc::Rc;

use model::diagram_view::{Action, PanZoom};
use rune::El;
use theme::Tokens;
use ui::markdown::{DIAGRAM_ZOOM, DiagramHooks, Hooks, ZoomedDiagram};

use crate::State;

/// The transcript's diagram hooks; `session` is the chat a full-window view belongs to, and
/// `pane` the pane the view is drawn in (View fullscreen makes it the active one, so the next
/// tick does not close the view as another pane's chat).
pub(crate) fn hooks(s: &State, session: Option<&str>, pane: Option<&str>) -> DiagramHooks<State> {
    // Only diagrams the reader moved keep a view, so this copy stays small.
    let views = s.session.chat.diagram_views.clone();
    let session = session.map(str::to_owned);
    let pane = pane.map(str::to_owned);
    DiagramHooks {
        view: Rc::new(move |key: &str| views.get(key).copied().unwrap_or_default()),
        act: Rc::new(|s: &mut State, key: &str, action: Action, _tx: &mut rune::Tx| s.diagram_act(key, action)),
        open: Rc::new(move |s: &mut State, zoomed: ZoomedDiagram| {
            s.session.chat.zoomed_diagram = Some(zoomed);
            s.session.chat.diagram_session = session.clone();
            s.overlays.open(DIAGRAM_ZOOM);
            if let Some(session) = session.as_deref() {
                s.focus_chat_pane_in(pane.as_deref(), session);
            }
        }),
        viewport: Rc::new(|s: &mut State, size: [f32; 2]| s.diagram_viewport(size)),
    }
}

/// A diagram's Download pick (Streamdown's `DownloadMenu`, less PNG).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiagramFormat {
    Svg,
    Mmd,
}

/// The file a Download pick saves: `diagram.svg` re-rendered, or `diagram.mmd` the source as
/// written. None when the source no longer renders.
pub(crate) fn diagram_download(t: &Tokens, source: &str, format: DiagramFormat) -> Option<ui::markdown::Download> {
    let (filename, contents, mime) = match format {
        DiagramFormat::Svg => ("diagram.svg", ui::markdown::diagram_svg(t, source)?, "image/svg+xml"),
        DiagramFormat::Mmd => ("diagram.mmd", source.to_owned(), "text/plain"),
    };
    Some(ui::markdown::Download {
        filename: filename.to_owned(),
        contents,
        mime: mime.to_owned(),
        title: "Save diagram".to_owned(),
        error: "Failed to download diagram".to_owned(),
    })
}

/// The full-window diagram, when one is open.
pub fn layer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(zoomed) = s.session.chat.zoomed_diagram.as_ref().filter(|_| s.overlays.is_open(DIAGRAM_ZOOM)) else { return };
    let session = s.session.chat.diagram_session.clone();
    let hooks = Hooks::<State> {
        diagrams: Some(hooks(s, s.session.chat.diagram_session.as_deref(), None)),
        on_download: Some(Rc::new(State::download_markdown_text)),
        on_mermaid_download_menu: Some(Rc::new(move |s: &mut State, menu| {
            if s.session.chat.mermaid_download.as_ref().is_some_and(|open| open.diagram.key == menu.key) {
                s.session.chat.mermaid_download = None;
            } else {
                s.session.chat.mermaid_download = Some(crate::chat::MermaidDownloadMenu { diagram: menu, session: session.clone() });
                if let Some(session) = session.as_deref() {
                    s.focus_chat_pane(session);
                }
            }
        })),
        ..Hooks::default()
    };
    ui::markdown::diagram_zoom(t, zoomed, &hooks, State::close_diagram_zoom, layer);
}

impl State {
    /// One reader action on the diagram keyed `key`, or on the full-window one.
    pub(crate) fn diagram_act(&mut self, key: &str, action: Action) {
        if key == DIAGRAM_ZOOM {
            if let Some(zoomed) = self.session.chat.zoomed_diagram.as_mut() {
                zoomed.view.apply(action);
            }
            return;
        }
        let view = self.session.chat.diagram_views.entry(key.to_owned()).or_default();
        view.apply(action);
        // A view back at rest (Reset, or a press that never moved) holds nothing to keep.
        if *view == PanZoom::default() {
            self.session.chat.diagram_views.remove(key);
        }
    }

    /// The full-window stage measured its room: the diagram draws for it and, until the reader
    /// moves it, fits it.
    pub(crate) fn diagram_viewport(&mut self, size: [f32; 2]) {
        let t = self.tokens();
        let Some(zoomed) = self.session.chat.zoomed_diagram.as_mut() else { return };
        if zoomed.viewport.is_some_and(|[w, h]| (w - size[0]).abs() < 0.5 && (h - size[1]).abs() < 0.5) {
            return;
        }
        zoomed.viewport = Some(size);
        zoomed.view.set_fit(ui::markdown::fullscreen_fit(t, &zoomed.source, size));
    }

    /// Closes the full-window diagram and lets it go.
    pub(crate) fn close_diagram_zoom(&mut self) {
        self.close(DIAGRAM_ZOOM);
        self.diagram_zoom_closed();
    }

    /// The full-window diagram's overlay is gone (closed, popped by Back or the stack).
    pub(crate) fn diagram_zoom_closed(&mut self) {
        self.session.chat.zoomed_diagram = None;
        self.session.chat.diagram_session = None;
        if self.session.chat.mermaid_download.as_ref().is_some_and(|menu| menu.diagram.key == "diagram-zoom-download") {
            self.session.chat.mermaid_download = None;
        }
    }

    /// Each frame: the full-window diagram belongs to its chat's message, as the table does,
    /// so it closes when that chat is no longer the one shown, and one whose overlay went some
    /// other way is let go. Returns whether it closed one.
    pub(crate) fn diagram_zoom_tick(&mut self) -> bool {
        if !self.overlays.is_open(DIAGRAM_ZOOM) {
            let held = self.session.chat.zoomed_diagram.is_some() || self.session.chat.diagram_session.is_some();
            if held {
                self.diagram_zoom_closed();
            }
            return held;
        }
        let shown = self.shown_chat_session();
        if self.session.chat.diagram_session.as_ref().is_some_and(|z| self.words_are_gone(Some(z), shown.as_ref())) {
            log::info!("[chat] full-window diagram closed: its chat is no longer shown");
            self.close_diagram_zoom();
            return true;
        }
        false
    }
}

#[cfg(test)]
#[path = "chat_diagrams_tests.rs"]
mod tests;
