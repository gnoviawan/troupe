//! Mermaid diagrams in the Markdown editor's document view: each diagram's pan and zoom, as
//! chat replies have (`chat_diagrams`). React's editor preview (`MermaidBlock`) has the same
//! Zoom in, Zoom out and Reset view controls and no full-window view.

use std::rc::Rc;

use model::diagram_view::{Action, PanZoom};
use ui::markdown::DiagramHooks;

use crate::State;

/// The document view's diagram hooks. The views live on [`ui::editor::Editors`], so a
/// diagram's zoom survives the frames while its file stays open.
pub(crate) fn hooks(s: &State) -> DiagramHooks<State> {
    let views = s.session.editors.diagram_views.clone();
    DiagramHooks {
        view: Rc::new(move |key: &str| views.get(key).copied().unwrap_or_default()),
        act: Rc::new(|s: &mut State, key: &str, action: Action, _tx: &mut rune::Tx| s.editor_diagram_act(key, action)),
        // The document view has no View fullscreen button (React's editor preview has none).
        open: Rc::new(|_: &mut State, _: ui::markdown::ZoomedDiagram| {}),
        viewport: Rc::new(|_: &mut State, _: [f32; 2]| {}),
    }
}

impl State {
    /// One reader action on the document view's diagram keyed `key`.
    pub(crate) fn editor_diagram_act(&mut self, key: &str, action: Action) {
        let view = self.session.editors.diagram_views.entry(key.to_owned()).or_default();
        view.apply(action);
        // A view back at rest (Reset, or a press that never moved) holds nothing to keep.
        let at_rest = *view == PanZoom::default();
        if at_rest && self.session.editors.diagram_views.remove(key).is_some() {
            log::info!("[editor] diagram view reset");
        }
    }
}

#[cfg(test)]
#[path = "editor_diagrams_tests.rs"]
mod tests;
