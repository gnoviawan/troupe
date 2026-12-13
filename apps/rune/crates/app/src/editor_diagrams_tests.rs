//! The editor's Mermaid views: a moved view is kept under its diagram's key and let go once
//! it is back at rest.

use model::diagram_view::Action;

use crate::State;

const KEY: &str = "editor-diagram-/p/docs/flow.md-0";

#[test]
fn a_moved_document_diagram_view_is_kept_until_it_is_back_at_rest() {
    let mut s = State::default();
    s.editor_diagram_act(KEY, Action::ZoomIn);
    assert_eq!(s.session.editors.diagram_views.get(KEY).map(|v| v.zoom), Some(1.1));
    let view = (crate::editor_diagrams::hooks(&s).view)(KEY);
    assert_eq!(view.zoom, 1.1, "the stage reads the kept view");
    s.editor_diagram_act(KEY, Action::Reset);
    assert!(s.session.editors.diagram_views.is_empty(), "Reset lets it go");
    s.editor_diagram_act(KEY, Action::Grab);
    s.editor_diagram_act(KEY, Action::Release);
    // As in Streamdown, a press counts as a touch even when the hand never moves.
    assert!(s.session.editors.diagram_views.get(KEY).is_some(), "a press keeps the view");
}

#[test]
fn each_diagram_keeps_its_own_view() {
    let mut s = State::default();
    let other = "editor-diagram-/p/docs/flow.md-6";
    s.editor_diagram_act(KEY, Action::ZoomIn);
    s.editor_diagram_act(other, Action::ZoomOut);
    assert_eq!(s.session.editors.diagram_views.get(KEY).map(|v| v.zoom), Some(1.1));
    assert_eq!(s.session.editors.diagram_views.get(other).map(|v| v.zoom), Some(0.9));
}
