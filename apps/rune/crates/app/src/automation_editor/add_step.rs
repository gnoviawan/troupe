//! Adding a step (`AutomationEditor.tsx` `requestAdd` and `add`, `AutomationFlow.tsx`
//! `addAtCentre` and `addFrom`, `PortEdgeView.tsx` `insertOn`): each "+" asks for a step at a
//! place, the add menu (`AddNodeMenu.tsx`) picks its kind, and the pick applies one
//! `add_gesture` there, chained after a port or split into an edge.

use model::automations::gestures::{AddPlacement, add_gesture, free_spot};
use model::automations::kinds::{Group, chain_port, groups_matching, new_node, no_chain};
use model::automations::layout::{CARD_HEIGHT, CARD_WIDTH, INPUT_PORT_Y, place_nodes};
use model::automations::{NodeKind, NodePosition, Port};
use troupe_flow::canvas::Selection;

use crate::State;

/// Gap between a step and the one chained after it (`CHAIN_GAP`).
const CHAIN_GAP: f64 = 80.0;
/// What the floating inspector covers at the canvas's right edge, its gap included.
const INSPECTOR_INSET: f32 = 332.0;
/// `FocusCard` zooms in to at least this.
const FOCUS_ZOOM: f32 = 0.9;

/// A step to pick (`AddRequest`): where it goes, and where its menu opens.
#[derive(Clone, Debug, PartialEq)]
pub struct AddRequest {
    pub placement: AddPlacement,
    /// The view point (canvas element's own) the menu opens at; none above the toolbar's "+".
    pub anchor: Option<[f32; 2]>,
    /// The phone shows the menu as a bottom sheet and leaves the new step uninspected.
    pub phone: bool,
}

impl State {
    fn automation_request_add(&mut self, placement: AddPlacement, anchor: Option<[f32; 2]>) {
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        // `autoFocus`: the menu opens on purpose, so typing filters at once.
        editor.add_query = rune::TextEdit::default();
        editor.add_query.focused = true;
        editor.adding = Some(AddRequest {
            placement,
            anchor,
            phone: false,
        });
    }

    /// The menu is the phone's bottom sheet.
    pub fn automation_add_on_phone(&mut self, phone: bool) {
        if let Some(request) = self
            .session.automations
            .editor
            .as_mut()
            .and_then(|e| e.adding.as_mut())
        {
            request.phone = phone;
            // The phone's sheet leaves the keyboard down until its search is tapped.
            if let Some(editor) = self.session.automations.editor.as_mut() {
                editor.add_query.focused = !phone;
            }
        }
    }

    /// The toolbar's "+" (`addAtCentre`): a free spot under the canvas's middle, hanging off
    /// nothing.
    pub fn automation_request_add_at_centre(&mut self) {
        let Some(editor) = self.session.automations.editor.as_ref() else {
            return;
        };
        let [w, h] = editor.flow.size;
        let centre = editor.flow.camera.to_canvas([w / 2.0, h / 2.0]);
        let drawn = place_nodes(&editor.draft.doc.graph, &editor.draft.layout);
        let at = free_spot(
            NodePosition {
                x: (f64::from(centre[0]) - CARD_WIDTH / 2.0).round(),
                y: (f64::from(centre[1]) - CARD_HEIGHT / 2.0).round(),
            },
            &drawn,
        );
        self.automation_request_add(
            AddPlacement {
                at,
                from: None,
                split: None,
            },
            None,
        );
    }

    /// The "+" on an open output (`addFrom`): right of its card, chained after `port`.
    pub fn automation_request_add_after(&mut self, from: &str, port: Port, anchor: [f32; 2]) {
        let Some(editor) = self.session.automations.editor.as_ref() else {
            return;
        };
        let drawn = place_nodes(&editor.draft.doc.graph, &editor.draft.layout);
        let Some(source) = drawn.get(from).copied() else {
            return;
        };
        let at = free_spot(
            NodePosition {
                x: source.x + CARD_WIDTH + CHAIN_GAP,
                y: source.y,
            },
            &drawn,
        );
        self.automation_request_add(
            AddPlacement {
                at,
                from: Some((from.to_owned(), port)),
                split: None,
            },
            Some(anchor),
        );
    }

    /// The "+" on an edge (`insertOn`): the new step's input port on the edge's middle `mid`
    /// (canvas points), split into the edge.
    pub fn automation_request_insert(&mut self, edge: &str, mid: [f32; 2], anchor: [f32; 2]) {
        let Some(split) = self.session.automations.editor.as_ref().and_then(|e| {
            e.draft
                .doc
                .graph
                .edges
                .iter()
                .find(|x| x.key() == edge)
                .cloned()
        }) else {
            return;
        };
        let at = NodePosition {
            x: (f64::from(mid[0]) - CARD_WIDTH / 2.0).round(),
            y: (f64::from(mid[1]) - INPUT_PORT_Y).round(),
        };
        self.automation_request_add(
            AddPlacement {
                at,
                from: None,
                split: Some(split),
            },
            Some(anchor),
        );
    }

    pub fn automation_close_add(&mut self) {
        if let Some(editor) = self.session.automations.editor.as_mut() {
            editor.adding = None;
            editor.add_query = rune::TextEdit::default();
        }
    }

    /// The menu's rows for its search; a split leaves out the kinds that end a run.
    pub fn automation_add_groups(&self) -> Vec<(Group, Vec<NodeKind>)> {
        let Some(editor) = self.session.automations.editor.as_ref() else {
            return Vec::new();
        };
        let split = editor
            .adding
            .as_ref()
            .is_some_and(|r| r.placement.split.is_some());
        let exclude = if split { no_chain() } else { Vec::new() };
        groups_matching(&editor.add_query.text, &exclude)
    }

    /// Enter in the search takes the top match.
    pub fn automation_add_top(&mut self) {
        let top = self
            .automation_add_groups()
            .first()
            .and_then(|(_, kinds)| kinds.first().copied());
        if let Some(kind) = top {
            self.automation_add(kind);
        }
    }

    /// Picks `kind` for the open request, or for a toolbar one when none is open (`add`).
    pub fn automation_add(&mut self, kind: NodeKind) {
        if self
            .session.automations
            .editor
            .as_ref()
            .is_some_and(|e| e.adding.is_none())
        {
            self.automation_request_add_at_centre();
        }
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return;
        };
        let Some(request) = editor.adding.take() else {
            return;
        };
        editor.add_query = rune::TextEdit::default();
        let (graph, layout) = (editor.draft.doc.graph.clone(), editor.draft.layout.clone());
        let node = new_node(kind, &graph);
        let id = node.id.clone();
        let (ops, patch) =
            add_gesture(&graph, &layout, &node, chain_port(kind), &request.placement);
        if !self.edit_apply(ops, patch) {
            return;
        }
        log::info!("[automations] added a {} step", kind.as_str());
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return;
        };
        editor.flow.selection = Some(Selection::Card(id.clone()));
        // `FocusCard`: centre the new card in the canvas the inspector leaves free.
        let at = request.placement.at;
        let inset = if request.phone { 0.0 } else { INSPECTOR_INSET };
        let zoom = editor.flow.camera.zoom.get().max(FOCUS_ZOOM);
        editor.flow.camera.centre_on(
            [
                at.x as f32,
                at.y as f32,
                CARD_WIDTH as f32,
                CARD_HEIGHT as f32,
            ],
            zoom,
            editor.flow.size,
            inset,
        );
        // On the phone the sheet would cover the canvas just as the user goes to connect the
        // new step: it stays selected, and a tap on it opens the sheet.
        self.automation_inspect((!request.phone).then_some(id));
    }
}

#[cfg(test)]
#[path = "add_step_tests.rs"]
mod tests;
